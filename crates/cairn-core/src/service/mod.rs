//! Application services shared by the desktop shell and the future Web UI.
//!
//! Transport layers should stay thin: Tauri commands (and later HTTP handlers)
//! only validate argument shape, call these methods, and forward events.

mod chat;
mod conversations;
mod providers;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio_util::sync::CancellationToken;

use crate::error::{AppError, AppResult};
use crate::models::{now_iso, AppInfo, AppSettings, BootstrapPayload, Diagnostics};
use crate::paths::AppPaths;
use crate::providers::builtin::builtin_providers;
use crate::providers::ProviderHub;
use crate::secrets::SecretStore;
use crate::store::Database;

const APP_NAME: &str = "Cairn";
const APP_TAGLINE: &str = "A quieter way to think with AI.";
const MAX_SYSTEM_PROMPT_CHARS: usize = 12_000;

#[derive(Clone)]
struct ActiveGeneration {
    conversation_id: String,
    token: CancellationToken,
}

pub struct AppService {
    db: Database,
    paths: AppPaths,
    secrets: Arc<dyn SecretStore>,
    hub: Arc<ProviderHub>,
    previews: Arc<Mutex<HashMap<String, CancellationToken>>>,
    active: Arc<Mutex<HashMap<String, ActiveGeneration>>>,
}

impl AppService {
    /// Open storage, seed missing built-ins, and recover interrupted messages.
    pub async fn new(paths: AppPaths, secrets: Arc<dyn SecretStore>) -> AppResult<Self> {
        paths.ensure_dirs().map_err(|e| {
            AppError::Storage(format!("cannot create application directories: {e}"))
        })?;
        let db = Database::open(&paths.db_path).await?;
        Self::assemble(db, paths, secrets).await
    }

    #[cfg(test)]
    pub(crate) async fn new_in_memory(secrets: Arc<dyn SecretStore>) -> AppResult<Self> {
        let db = Database::open_in_memory().await?;
        let paths = AppPaths::from_data_dir(std::path::PathBuf::from(":memory:"));
        Self::assemble(db, paths, secrets).await
    }

    async fn assemble(
        db: Database,
        paths: AppPaths,
        secrets: Arc<dyn SecretStore>,
    ) -> AppResult<Self> {
        let hub = Arc::new(ProviderHub::new()?);
        for (index, provider) in builtin_providers().into_iter().enumerate() {
            let sort_order = ((index + 1) * 10) as i64;
            db.insert_provider_if_missing(provider, sort_order).await?;
        }
        let recovered = db.recover_interrupted_messages(now_iso()).await?;
        if recovered > 0 {
            tracing::info!(recovered, "marked interrupted streaming messages");
        }

        let service = Self {
            db,
            paths,
            secrets,
            hub,
            previews: Arc::default(),
            active: Arc::new(Mutex::new(HashMap::new())),
        };
        let providers = service.db.list_providers().await?;
        tracing::info!(
            providers = providers.len(),
            db = %service.paths.db_path.display(),
            "Cairn core services initialised"
        );
        Ok(service)
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    pub fn app_info(&self) -> AppInfo {
        AppInfo {
            name: APP_NAME.to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            tagline: APP_TAGLINE.to_string(),
        }
    }

    /// One-shot payload for the UI's initial render.
    pub async fn bootstrap(&self) -> AppResult<BootstrapPayload> {
        let settings = self.db.load_settings().await?;
        let providers = self.db.list_providers().await?;
        let conversations = self.db.list_conversations().await?;
        use crate::models::{AttachmentLimits, ProviderFormat::*};
        Ok(BootstrapPayload {
            app: self.app_info(),
            attachment_max: AttachmentLimits::MAX,
            attachment_defaults: AttachmentLimits::default(),
            image_budgets: [OpenAiChat, AnthropicMessages, Gemini]
                .into_iter()
                .map(|format| (format, format.image_budget()))
                .collect(),
            settings,
            providers,
            conversations,
        })
    }

    pub async fn diagnostics(&self) -> AppResult<Diagnostics> {
        let stats = self.db.stats().await?;
        Ok(Diagnostics {
            app: self.app_info(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            data_dir: self.paths.data_dir.display().to_string(),
            db_path: self.paths.db_path.display().to_string(),
            log_dir: self.paths.log_dir.display().to_string(),
            conversation_count: stats.conversations,
            message_count: stats.messages,
            provider_count: stats.providers,
        })
    }

    pub async fn get_settings(&self) -> AppResult<AppSettings> {
        self.db.load_settings().await
    }

    pub async fn update_settings(&self, settings: AppSettings) -> AppResult<AppSettings> {
        settings.attachment_limits.validate()?;
        if settings.prompts.len() > 100
            || settings.prompts.iter().any(|p| {
                p.title.trim().is_empty()
                    || p.title.chars().count() > 80
                    || p.body.trim().is_empty()
                    || p.body.chars().count() > MAX_SYSTEM_PROMPT_CHARS
            })
        {
            return Err(AppError::Validation("Save up to 100 prompts with titles up to 80 characters and text up to 12,000 characters.".into()));
        }
        if settings.system_prompt.chars().count() > MAX_SYSTEM_PROMPT_CHARS {
            return Err(AppError::Validation(format!(
                "The system prompt is too long. Keep it under {MAX_SYSTEM_PROMPT_CHARS} characters."
            )));
        }
        if let Some(conversation_id) = &settings.last_conversation_id {
            if self.db.get_summary(conversation_id.clone()).await.is_err() {
                return Err(AppError::Validation(
                    "That conversation no longer exists. Start a new chat instead.".into(),
                ));
            }
        }
        self.db.save_settings(settings.clone()).await?;
        Ok(settings)
    }
}
