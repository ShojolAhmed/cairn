//! Provider configuration, validation, connection testing, and model fetching.

use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

use reqwest::header::{HeaderName, HeaderValue};
use serde_json::Value;
use url::Url;

use crate::error::{AppError, AppResult, ProviderErrorKind};
use crate::models::{
    new_id, now_iso, ConnectionTestResult, ProviderConfig, ProviderDraft, ProviderFormat,
    ProviderMessage, ProviderRole, ReasoningDialect, ReasoningMode,
};
use crate::providers::{anthropic, gemini, openai, ProviderRequest};
use crate::secrets::provider_secret_key;

use super::AppService;

const MAX_PROVIDERS: usize = 100;
const MAX_MODELS: usize = 200;
const MAX_HEADERS: usize = 32;
const MAX_EXTRA_BODY_BYTES: usize = 32 * 1024;
const QUICK_TEST_TIMEOUT: Duration = Duration::from_secs(45);

enum KeyAction {
    Keep,
    Set(String),
    Clear,
}

struct PreparedProvider {
    config: ProviderConfig,
    key_action: KeyAction,
}

impl AppService {
    pub async fn list_providers(&self) -> AppResult<Vec<ProviderConfig>> {
        self.db.list_providers().await
    }

    /// Validate, normalise, and persist a provider. API keys are written to the
    /// OS credential vault; everything else goes to SQLite.
    pub async fn save_provider(&self, draft: ProviderDraft) -> AppResult<ProviderConfig> {
        let existing = self.lookup_existing(&draft).await?;
        let prepared = prepare_provider(&draft, existing.as_ref(), true)?;
        let mut config = prepared.config;

        match &prepared.key_action {
            KeyAction::Set(key) => {
                self.secrets
                    .set(&provider_secret_key(&config.id), key)
                    .await?;
                config.has_api_key = true;
            }
            KeyAction::Clear => {
                self.secrets
                    .delete(&provider_secret_key(&config.id))
                    .await?;
                config.has_api_key = false;
            }
            KeyAction::Keep => {
                config.has_api_key = existing.as_ref().is_some_and(|item| item.has_api_key);
            }
        }

        if existing.is_none() {
            let count = self.db.list_providers().await?.len();
            if count >= MAX_PROVIDERS {
                return Err(AppError::Validation(format!(
                    "You can configure up to {MAX_PROVIDERS} providers."
                )));
            }
        }

        self.db.save_provider(config.clone(), 100).await?;
        tracing::info!(
            provider = %config.id,
            format = config.format.as_str(),
            builtin = config.builtin,
            "saved provider settings"
        );
        self.db.get_provider(config.id).await
    }

    /// Remove a custom provider and its credential. Built-ins are protected.
    pub async fn delete_provider(&self, id: String) -> AppResult<()> {
        let existing = self.db.get_provider(id.clone()).await?;
        if existing.builtin {
            return Err(AppError::Conflict(
                "Built-in providers cannot be deleted. You can still clear their API key or change their models.".into(),
            ));
        }
        if existing.has_api_key {
            self.secrets.delete(&provider_secret_key(&id)).await?;
        }
        self.db.delete_provider(id.clone()).await?;

        let mut settings = self.db.load_settings().await?;
        if settings.active_provider_id.as_deref() == Some(id.as_str()) {
            settings.active_provider_id = None;
            settings.active_model = None;
            self.db.save_settings(settings).await?;
        }
        tracing::info!(provider = %id, "deleted custom provider");
        Ok(())
    }

    /// Send a minimal non-streaming request to verify reachability, credentials,
    /// and model availability. Uses the unsaved draft when called from the editor.
    pub async fn test_provider(&self, draft: ProviderDraft) -> AppResult<ConnectionTestResult> {
        let (config, api_key) = self.prepare_draft(draft, true).await?;
        ensure_key_available(&config, api_key.as_deref())?;
        let model =
            config.models.first().cloned().ok_or_else(|| {
                AppError::Validation("Add at least one model before testing.".into())
            })?;

        let mut test_config = config.clone();
        // Reachability test: don't spend tokens on reasoning or sampling.
        test_config.reasoning.mode = ReasoningMode::Default;
        test_config.reasoning.dialect = ReasoningDialect::Native;
        test_config.params.temperature = None;
        test_config.params.top_p = None;

        let request = ProviderRequest {
            config: test_config,
            api_key,
            model: model.clone(),
            system: String::new(),
            messages: vec![ProviderMessage {
                attachments: vec![],
                role: ProviderRole::User,
                content: "Reply with the single word: OK.".into(),
            }],
            stream: false,
        };

        let adapter = self.hub.adapter(config.format);
        let started = Instant::now();
        let result = tokio::time::timeout(QUICK_TEST_TIMEOUT, async {
            let mut stream = adapter.chat(request).await?;
            while let Some(item) = stream.recv().await {
                item?;
            }
            Ok::<(), AppError>(())
        })
        .await;

        let latency_ms = started.elapsed().as_millis() as u64;
        match result {
            Err(_) => Err(AppError::timeout(format!(
                "The connection test timed out after {} seconds. Check the base URL, your network, and the model ID.",
                QUICK_TEST_TIMEOUT.as_secs()
            ))),
            Ok(Err(error)) => {
                let payload = error.to_payload();
                tracing::warn!(
                    provider = %config.id,
                    code = ?payload.code,
                    status = payload.status,
                    endpoint = payload
                        .diagnostics
                        .as_ref()
                        .and_then(|diag| diag.endpoint.as_deref()),
                    request_id = payload
                        .diagnostics
                        .as_ref()
                        .and_then(|diag| diag.request_id.as_deref()),
                    "provider connection test failed"
                );
                Err(error)
            }
            Ok(Ok(())) => Ok(ConnectionTestResult {
                ok: true,
                latency_ms,
                model,
                message: format!("Connected to {} in {latency_ms} ms.", config.name),
            }),
        }
    }

    /// Ask the provider for its current model catalog. The draft does not have
    /// to be saved first, so users can fetch models while configuring a provider.
    pub async fn fetch_provider_models(&self, draft: ProviderDraft) -> AppResult<Vec<String>> {
        // Fetching can happen before any model has been added, so an empty
        // model list is accepted here.
        let (config, api_key) = self.prepare_draft(draft, false).await?;
        ensure_key_available(&config, api_key.as_deref())?;
        let adapter = self.hub.adapter(config.format);
        let models = adapter.list_models(&config, api_key.as_deref()).await?;
        if models.is_empty() {
            return Err(AppError::provider(
                Some(config.id.clone()),
                ProviderErrorKind::Response,
                None,
                "The provider returned an empty model list. Try fetching again or add a model ID manually.",
            ));
        }
        Ok(models)
    }

    async fn lookup_existing(&self, draft: &ProviderDraft) -> AppResult<Option<ProviderConfig>> {
        match draft.id.as_deref() {
            Some(id) => match self.db.get_provider(id.to_string()).await {
                Ok(provider) => Ok(Some(provider)),
                Err(AppError::NotFound(_)) => Err(AppError::Validation(
                    "This provider no longer exists. Close the editor and try again.".into(),
                )),
                Err(error) => Err(error),
            },
            None => Ok(None),
        }
    }

    async fn prepare_draft(
        &self,
        draft: ProviderDraft,
        require_models: bool,
    ) -> AppResult<(ProviderConfig, Option<String>)> {
        let existing = self.lookup_existing(&draft).await?;
        let prepared = prepare_provider(&draft, existing.as_ref(), require_models)?;
        let key = match &prepared.key_action {
            KeyAction::Set(key) => Some(key.clone()),
            KeyAction::Clear => None,
            KeyAction::Keep => {
                if prepared.config.has_api_key {
                    self.secrets
                        .get(&provider_secret_key(&prepared.config.id))
                        .await?
                } else {
                    None
                }
            }
        };
        Ok((prepared.config, key))
    }
}

fn prepare_provider(
    draft: &ProviderDraft,
    existing: Option<&ProviderConfig>,
    require_models: bool,
) -> AppResult<PreparedProvider> {
    let now = now_iso();
    let mut config = match existing {
        Some(existing) => existing.clone(),
        None => ProviderConfig {
            id: new_id(),
            name: String::new(),
            description: "Custom provider".into(),
            format: ProviderFormat::OpenAiChat,
            base_url: String::new(),
            models: Vec::new(),
            requires_api_key: false,
            builtin: false,
            has_api_key: false,
            params: Default::default(),
            reasoning: Default::default(),
            headers: BTreeMap::new(),
            extra_body: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        },
    };

    if !config.builtin {
        config.name = validate_name(&draft.name)?;
        config.format = draft
            .format
            .or_else(|| existing.map(|item| item.format))
            .ok_or_else(|| {
                AppError::Validation("Choose an API format for this provider.".into())
            })?;
        config.description = "Custom provider".into();
        config.requires_api_key = false;
        config.builtin = false;
    }

    config.base_url = normalize_and_validate_base_url(config.format, &draft.base_url)?;
    config.models = normalize_models(&draft.models, require_models)?;
    config.headers = validate_headers(&draft.headers)?;
    config.extra_body = validate_extra_body(draft.extra_body.as_ref())?;

    let mut reasoning = draft.reasoning.clone();
    if config.format != ProviderFormat::OpenAiChat {
        reasoning.dialect = ReasoningDialect::Native;
    }
    validate_params(&draft.params)?;
    if config.format == ProviderFormat::AnthropicMessages
        && reasoning.mode == ReasoningMode::Enabled
    {
        let budget = anthropic::thinking_budget(reasoning.effort);
        if let Some(max_tokens) = draft.params.max_tokens {
            if max_tokens <= budget {
                return Err(AppError::Validation(format!(
                    "Max output tokens ({max_tokens}) must be greater than the Anthropic thinking budget ({budget}). Increase max output tokens or lower reasoning effort."
                )));
            }
        }
    }
    config.reasoning = reasoning;
    config.params = draft.params.clone();

    let key_action = if draft.clear_api_key {
        if draft
            .api_key
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty())
        {
            return Err(AppError::Validation(
                "Enter a new API key or remove the existing one — not both.".into(),
            ));
        }
        KeyAction::Clear
    } else if let Some(raw) = draft
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
    {
        KeyAction::Set(validate_api_key(raw)?)
    } else {
        KeyAction::Keep
    };

    config.updated_at = now;
    Ok(PreparedProvider { config, key_action })
}

fn ensure_key_available(config: &ProviderConfig, api_key: Option<&str>) -> AppResult<()> {
    if config.requires_api_key && api_key.is_none() {
        return Err(AppError::Validation(format!(
            "Add an API key for {} before continuing.",
            config.name
        )));
    }
    Ok(())
}

fn validate_name(raw: &str) -> AppResult<String> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(AppError::Validation("Give this provider a name.".into()));
    }
    if name.chars().count() > 60 {
        return Err(AppError::Validation(
            "Provider names must be 60 characters or fewer.".into(),
        ));
    }
    Ok(name)
}

/// Normalise per format, then validate that the result is a clean http(s) URL
/// without embedded credentials, query strings, or fragments.
pub fn normalize_and_validate_base_url(format: ProviderFormat, raw: &str) -> AppResult<String> {
    if raw.trim().is_empty() {
        return Err(AppError::Validation(
            "Enter the provider's API base URL.".into(),
        ));
    }
    let normalized = match format {
        ProviderFormat::OpenAiChat => openai::normalize_base_url(raw),
        ProviderFormat::AnthropicMessages => anthropic::normalize_base_url(raw),
        ProviderFormat::Gemini => gemini::normalize_base_url(raw),
    };
    if normalized.len() > 500 {
        return Err(AppError::Validation("The base URL is too long.".into()));
    }
    let url = Url::parse(&normalized).map_err(|_| {
        AppError::Validation(
            "Enter a valid http(s) base URL, for example https://api.openai.com/v1.".into(),
        )
    })?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::Validation(
            "The base URL must start with http:// or https://.".into(),
        ));
    }
    if url.host_str().is_none() {
        return Err(AppError::Validation(
            "The base URL must include a host name, for example https://api.openai.com/v1.".into(),
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(AppError::Validation(
            "The base URL must not contain a username or password. Use the API key field or custom headers instead.".into(),
        ));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(AppError::Validation(
            "The base URL must not include a query string or fragment.".into(),
        ));
    }
    // Url normalises a lone trailing slash away for host-only URLs; formats
    // already strip trailing slashes from path-based roots.
    Ok(normalized.trim_end_matches('/').to_string())
}

fn normalize_models(models: &[String], required: bool) -> AppResult<Vec<String>> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in models {
        let model = raw.trim();
        if model.is_empty() {
            continue;
        }
        if model.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(AppError::Validation(format!(
                "Model identifier '{model}' contains spaces or control characters."
            )));
        }
        if model.chars().count() > 200 {
            return Err(AppError::Validation(
                "Model identifiers must be 200 characters or fewer.".into(),
            ));
        }
        if seen.insert(model.to_ascii_lowercase()) {
            out.push(model.to_string());
        }
    }
    if required && out.is_empty() {
        return Err(AppError::Validation(
            "Add at least one model identifier. You can type one manually or fetch the provider's catalog.".into(),
        ));
    }
    if out.len() > MAX_MODELS {
        return Err(AppError::Validation(format!(
            "A provider can list at most {MAX_MODELS} models."
        )));
    }
    Ok(out)
}

fn validate_params(params: &crate::models::GenerationParams) -> AppResult<()> {
    if let Some(max_tokens) = params.max_tokens {
        if !(1..=200_000).contains(&max_tokens) {
            return Err(AppError::Validation(
                "Max output tokens must be between 1 and 200,000.".into(),
            ));
        }
    }
    if let Some(temperature) = params.temperature {
        if !temperature.is_finite() || !(0.0..=2.0).contains(&temperature) {
            return Err(AppError::Validation(
                "Temperature must be between 0 and 2.".into(),
            ));
        }
    }
    if let Some(top_p) = params.top_p {
        if !top_p.is_finite() || !(0.0..=1.0).contains(&top_p) {
            return Err(AppError::Validation(
                "Top P must be between 0 and 1.".into(),
            ));
        }
    }
    Ok(())
}

fn validate_headers(headers: &BTreeMap<String, String>) -> AppResult<BTreeMap<String, String>> {
    const FORBIDDEN: &[&str] = &[
        "host",
        "content-length",
        "transfer-encoding",
        "connection",
        "keep-alive",
        "proxy-connection",
        "proxy-authorization",
        "upgrade",
        "te",
        "trailer",
    ];
    let mut out = BTreeMap::new();
    let mut seen = HashSet::new();
    for (raw_name, raw_value) in headers {
        let name = raw_name.trim();
        let value = raw_value.trim();
        if name.is_empty() {
            if value.is_empty() {
                continue;
            }
            return Err(AppError::Validation(
                "Custom headers need a name. Remove the empty header row or add a name.".into(),
            ));
        }
        let lower = name.to_ascii_lowercase();
        if FORBIDDEN.contains(&lower.as_str()) {
            return Err(AppError::Validation(format!(
                "The '{name}' header is managed by Cairn and cannot be overridden."
            )));
        }
        if !seen.insert(lower) {
            return Err(AppError::Validation(format!(
                "The header '{name}' is listed more than once."
            )));
        }
        HeaderName::from_bytes(name.as_bytes()).map_err(|_| {
            AppError::Validation(format!("'{name}' is not a valid HTTP header name."))
        })?;
        if value.len() > 4096 {
            return Err(AppError::Validation(format!(
                "The value for header '{name}' is too long."
            )));
        }
        HeaderValue::from_str(value).map_err(|_| {
            AppError::Validation(format!(
                "The value for header '{name}' contains characters that are not allowed."
            ))
        })?;
        out.insert(name.to_string(), value.to_string());
    }
    if out.len() > MAX_HEADERS {
        return Err(AppError::Validation(format!(
            "A provider can define at most {MAX_HEADERS} custom headers."
        )));
    }
    Ok(out)
}

fn validate_extra_body(value: Option<&Value>) -> AppResult<Option<Value>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(_)) => {
            let value = value.cloned();
            let size = serde_json::to_vec(value.as_ref().unwrap())
                .map(|bytes| bytes.len())
                .unwrap_or(usize::MAX);
            if size > MAX_EXTRA_BODY_BYTES {
                return Err(AppError::Validation(
                    "Extra request body is too large. Keep it under 32 KB.".into(),
                ));
            }
            Ok(value)
        }
        Some(_) => Err(AppError::Validation(
            "Extra request body must be a JSON object, for example { \"enable_thinking\": false }."
                .into(),
        )),
    }
}

fn validate_api_key(raw: &str) -> AppResult<String> {
    let key = raw.trim();
    if key.is_empty() {
        return Err(AppError::Validation("API key cannot be empty.".into()));
    }
    if key.len() > 8192 {
        return Err(AppError::Validation("That API key is too long.".into()));
    }
    if key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(AppError::Validation(
            "The API key contains spaces or line breaks. Paste it again without extra characters."
                .into(),
        ));
    }
    HeaderValue::from_str(key)
        .map_err(|_| AppError::Validation("The API key contains invalid characters.".into()))?;
    Ok(key.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::models::{GenerationParams, ReasoningConfig};
    use crate::secrets::{MemorySecretStore, SecretStore};

    fn custom_draft(base_url: &str) -> ProviderDraft {
        ProviderDraft {
            id: None,
            name: "Test Gateway".into(),
            format: Some(ProviderFormat::OpenAiChat),
            base_url: base_url.into(),
            api_key: None,
            clear_api_key: false,
            models: vec!["model-one".into(), " model-two ".into(), "model-one".into()],
            params: GenerationParams {
                max_tokens: Some(1024),
                temperature: Some(0.7),
                top_p: None,
                streaming: true,
                ..GenerationParams::default()
            },
            reasoning: ReasoningConfig {
                mode: ReasoningMode::Disabled,
                ..ReasoningConfig::default()
            },
            headers: BTreeMap::new(),
            extra_body: None,
        }
    }

    #[tokio::test]
    async fn saves_custom_provider_normalises_and_dedupes() {
        let secrets = Arc::new(MemorySecretStore::new());
        let service = AppService::new_in_memory(secrets.clone()).await.unwrap();
        let mut draft = custom_draft("https://gateway.test/v1/chat/completions/");
        draft.headers.insert("X-Custom".into(), "enabled".into());
        draft.extra_body = Some(serde_json::json!({ "enable_thinking": false }));
        let saved = service.save_provider(draft).await.unwrap();
        assert_eq!(saved.base_url, "https://gateway.test/v1");
        assert_eq!(saved.models, vec!["model-one", "model-two"]);
        assert!(saved.is_ready());
        assert!(!saved.builtin);
        assert!(!saved.has_api_key);
        assert_eq!(saved.reasoning.mode, ReasoningMode::Disabled);
        assert_eq!(
            saved.extra_body,
            Some(serde_json::json!({ "enable_thinking": false }))
        );
    }

    #[tokio::test]
    async fn api_keys_are_kept_updated_and_cleared_in_secret_store() {
        let secrets = Arc::new(MemorySecretStore::new());
        let service = AppService::new_in_memory(secrets.clone()).await.unwrap();
        let openai = service.db.get_provider("openai".into()).await.unwrap();

        let mut draft = ProviderDraft {
            id: Some(openai.id.clone()),
            name: openai.name.clone(),
            format: Some(openai.format),
            base_url: openai.base_url.clone(),
            api_key: Some("sk-test-secret-123456".into()),
            clear_api_key: false,
            models: openai.models.clone(),
            params: openai.params.clone(),
            reasoning: openai.reasoning.clone(),
            headers: openai.headers.clone(),
            extra_body: openai.extra_body.clone(),
        };
        let saved = service.save_provider(draft.clone()).await.unwrap();
        assert!(saved.has_api_key);
        assert_eq!(
            secrets.get("provider:openai").await.unwrap().as_deref(),
            Some("sk-test-secret-123456")
        );

        // Blank key keeps the stored credential.
        draft.api_key = Some("   ".into());
        let kept = service.save_provider(draft.clone()).await.unwrap();
        assert!(kept.has_api_key);

        // Explicit clear removes it.
        draft.api_key = None;
        draft.clear_api_key = true;
        let cleared = service.save_provider(draft).await.unwrap();
        assert!(!cleared.has_api_key);
        assert!(secrets.get("provider:openai").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn rejects_invalid_configuration_with_clear_messages() {
        let service = AppService::new_in_memory(Arc::new(MemorySecretStore::new()))
            .await
            .unwrap();

        let mut draft = custom_draft("ftp://gateway.test/v1");
        let err = service.save_provider(draft.clone()).await.unwrap_err();
        assert!(matches!(err, AppError::Validation(_)));

        draft = custom_draft("https://user:pass@gateway.test/v1");
        assert!(service
            .save_provider(draft.clone())
            .await
            .unwrap_err()
            .to_string()
            .contains("username or password"));

        draft = custom_draft("https://gateway.test/v1");
        draft.headers.insert("Host".into(), "evil.test".into());
        assert!(service
            .save_provider(draft.clone())
            .await
            .unwrap_err()
            .to_string()
            .contains("managed by Cairn"));

        draft = custom_draft("https://gateway.test/v1");
        draft.extra_body = Some(serde_json::json!([1, 2, 3]));
        assert!(service
            .save_provider(draft.clone())
            .await
            .unwrap_err()
            .to_string()
            .contains("JSON object"));

        draft = custom_draft("https://gateway.test/v1");
        draft.params.temperature = Some(3.0);
        assert!(service
            .save_provider(draft.clone())
            .await
            .unwrap_err()
            .to_string()
            .contains("Temperature"));

        draft = custom_draft("https://gateway.test/v1");
        draft.api_key = Some("sk-bad key\nwith newline".into());
        assert!(service
            .save_provider(draft)
            .await
            .unwrap_err()
            .to_string()
            .contains("API key"));
    }

    #[tokio::test]
    async fn anthropic_budget_validation_and_builtin_protection() {
        let service = AppService::new_in_memory(Arc::new(MemorySecretStore::new()))
            .await
            .unwrap();
        let anthropic = service.db.get_provider("anthropic".into()).await.unwrap();
        let mut draft = ProviderDraft {
            id: Some(anthropic.id.clone()),
            name: "ignored".into(),
            format: Some(ProviderFormat::OpenAiChat), // ignored for built-ins
            base_url: "https://api.anthropic.com/v1".into(),
            api_key: None,
            clear_api_key: false,
            models: vec!["claude-sonnet-4-5".into()],
            params: GenerationParams {
                max_tokens: Some(4096),
                ..GenerationParams::default()
            },
            reasoning: ReasoningConfig {
                mode: ReasoningMode::Enabled,
                effort: crate::models::ReasoningEffort::High,
                ..ReasoningConfig::default()
            },
            headers: BTreeMap::new(),
            extra_body: None,
        };
        let err = service.save_provider(draft.clone()).await.unwrap_err();
        assert!(err
            .to_string()
            .contains("greater than the Anthropic thinking budget"));

        draft.params.max_tokens = Some(20_000);
        let saved = service.save_provider(draft).await.unwrap();
        assert_eq!(saved.format, ProviderFormat::AnthropicMessages);
        assert_eq!(saved.name, "Anthropic");
        assert_eq!(saved.base_url, "https://api.anthropic.com");

        let err = service
            .delete_provider("anthropic".into())
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::Conflict(_)));

        let custom = service
            .save_provider(custom_draft("https://gateway.test/v1"))
            .await
            .unwrap();
        let mut settings = service.get_settings().await.unwrap();
        settings.active_provider_id = Some(custom.id.clone());
        settings.active_model = Some("model-one".into());
        service.update_settings(settings).await.unwrap();
        service.delete_provider(custom.id.clone()).await.unwrap();
        let settings = service.get_settings().await.unwrap();
        assert!(settings.active_provider_id.is_none());
        assert!(matches!(
            service.db.get_provider(custom.id).await.unwrap_err(),
            AppError::NotFound(_)
        ));
    }
}
