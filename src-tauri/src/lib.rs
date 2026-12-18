//! Tauri desktop shell for Cairn.
//!
//! This crate is intentionally thin. Commands translate between IPC payloads
//! and [`cairn_core::AppService`], and forward transport-neutral chat events to
//! the webview. All domain logic lives in `cairn-core`.

use std::sync::{Arc, Mutex};

use cairn_core::{
    init_logging, AppError, AppPaths, AppService, AppSettings, BootstrapPayload, ChatStartResult,
    ChatStreamEvent, ChatStreamHandle, ConnectionTestResult, ConversationDetail,
    ConversationSummary, Diagnostics, EditAndResendInput, ErrorCode, ErrorPayload,
    KeyringSecretStore, LogGuard, ProviderConfig, ProviderDraft, RegenerateInput, StartChatInput,
};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::mpsc;
use url::Url;

const SECRET_SERVICE: &str = "dev.cairn.desktop";
const MAX_URL_LENGTH: usize = 4096;
const MAX_FRONTEND_LOG_CHARS: usize = 500;

struct AppState {
    service: Arc<AppService>,
    #[allow(dead_code)]
    _log_guard: Mutex<Option<LogGuard>>,
}

fn to_ipc(error: AppError) -> ErrorPayload {
    let payload = error.to_payload();
    if payload.code == ErrorCode::Internal {
        tracing::error!(detail = %error, "internal command failure");
    }
    payload
}

fn open_failure(message: impl Into<String>) -> ErrorPayload {
    ErrorPayload {
        code: ErrorCode::Internal,
        message: message.into(),
        retryable: false,
        retry_after_secs: None,
        provider_id: None,
        status: None,
        diagnostics: None,
    }
}

/// Forward events from a running generation to the webview. When the window
/// closes the emit fails and this task ends; the core generation keeps going
/// and persists its result so nothing is lost.
fn forward_chat_events(app: AppHandle, mut events: mpsc::Receiver<ChatStreamEvent>) {
    tauri::async_runtime::spawn(async move {
        while let Some(event) = events.recv().await {
            if let Err(error) = app.emit("chat:event", &event) {
                tracing::warn!(%error, "could not emit chat event; stopping forwarder");
                break;
            }
        }
    });
}

fn accept_chat_handle(app: AppHandle, handle: ChatStreamHandle) -> ChatStartResult {
    let ChatStreamHandle {
        start,
        events,
        cancel: _,
    } = handle;
    forward_chat_events(app, events);
    start
}

#[tauri::command]
async fn bootstrap(state: State<'_, AppState>) -> Result<BootstrapPayload, ErrorPayload> {
    let service = Arc::clone(&state.service);
    service.bootstrap().await.map_err(to_ipc)
}

#[tauri::command]
async fn get_conversation(
    state: State<'_, AppState>,
    id: String,
) -> Result<ConversationDetail, ErrorPayload> {
    let service = Arc::clone(&state.service);
    service.get_conversation(id).await.map_err(to_ipc)
}

#[tauri::command]
async fn rename_conversation(
    state: State<'_, AppState>,
    id: String,
    title: String,
) -> Result<ConversationSummary, ErrorPayload> {
    let service = Arc::clone(&state.service);
    service.rename_conversation(id, title).await.map_err(to_ipc)
}

#[tauri::command]
async fn set_conversation_pinned(
    state: State<'_, AppState>,
    id: String,
    pinned: bool,
) -> Result<ConversationSummary, ErrorPayload> {
    let service = Arc::clone(&state.service);
    service
        .set_conversation_pinned(id, pinned)
        .await
        .map_err(to_ipc)
}

#[tauri::command]
async fn delete_conversation(state: State<'_, AppState>, id: String) -> Result<(), ErrorPayload> {
    let service = Arc::clone(&state.service);
    service.delete_conversation(id).await.map_err(to_ipc)
}

#[tauri::command]
async fn clear_conversations(state: State<'_, AppState>) -> Result<(), ErrorPayload> {
    let service = Arc::clone(&state.service);
    service.clear_conversations().await.map_err(to_ipc)
}

#[tauri::command]
async fn update_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, ErrorPayload> {
    let service = Arc::clone(&state.service);
    service.update_settings(settings).await.map_err(to_ipc)
}

#[tauri::command]
async fn set_last_conversation(
    state: State<'_, AppState>,
    conversation_id: Option<String>,
) -> Result<AppSettings, ErrorPayload> {
    let service = Arc::clone(&state.service);
    service
        .set_last_conversation(conversation_id)
        .await
        .map_err(to_ipc)
}

#[tauri::command]
async fn save_provider(
    state: State<'_, AppState>,
    draft: ProviderDraft,
) -> Result<ProviderConfig, ErrorPayload> {
    let service = Arc::clone(&state.service);
    service.save_provider(draft).await.map_err(to_ipc)
}

#[tauri::command]
async fn delete_provider(state: State<'_, AppState>, id: String) -> Result<(), ErrorPayload> {
    let service = Arc::clone(&state.service);
    service.delete_provider(id).await.map_err(to_ipc)
}

#[tauri::command]
async fn test_provider(
    state: State<'_, AppState>,
    draft: ProviderDraft,
) -> Result<ConnectionTestResult, ErrorPayload> {
    let service = Arc::clone(&state.service);
    service.test_provider(draft).await.map_err(to_ipc)
}

#[tauri::command]
async fn fetch_provider_models(
    state: State<'_, AppState>,
    draft: ProviderDraft,
) -> Result<Vec<String>, ErrorPayload> {
    let service = Arc::clone(&state.service);
    service.fetch_provider_models(draft).await.map_err(to_ipc)
}

#[tauri::command]
async fn start_chat(
    app: AppHandle,
    state: State<'_, AppState>,
    input: StartChatInput,
) -> Result<ChatStartResult, ErrorPayload> {
    let service = Arc::clone(&state.service);
    let handle = service.start_chat(input).await.map_err(to_ipc)?;
    Ok(accept_chat_handle(app, handle))
}

#[tauri::command]
async fn edit_and_resend(
    app: AppHandle,
    state: State<'_, AppState>,
    input: EditAndResendInput,
) -> Result<ChatStartResult, ErrorPayload> {
    let service = Arc::clone(&state.service);
    let handle = service.edit_and_resend(input).await.map_err(to_ipc)?;
    Ok(accept_chat_handle(app, handle))
}

#[tauri::command]
async fn regenerate(
    app: AppHandle,
    state: State<'_, AppState>,
    input: RegenerateInput,
) -> Result<ChatStartResult, ErrorPayload> {
    let service = Arc::clone(&state.service);
    let handle = service.regenerate(input).await.map_err(to_ipc)?;
    Ok(accept_chat_handle(app, handle))
}

#[tauri::command]
fn stop_chat(state: State<'_, AppState>, request_id: String) -> bool {
    state.service.stop_chat(&request_id)
}

#[tauri::command]
async fn get_diagnostics(state: State<'_, AppState>) -> Result<Diagnostics, ErrorPayload> {
    let service = Arc::clone(&state.service);
    service.diagnostics().await.map_err(to_ipc)
}

fn validate_external_url(raw: &str) -> Result<Url, ErrorPayload> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_URL_LENGTH {
        return Err(AppError::Validation("That link is not valid.".into()).to_payload());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(
            AppError::Validation("Links cannot contain spaces or line breaks.".into()).to_payload(),
        );
    }
    let url = Url::parse(trimmed)
        .map_err(|_| AppError::Validation("That link is not a valid URL.".into()).to_payload())?;
    match url.scheme() {
        "http" | "https" => {
            if url.host_str().is_none() {
                return Err(
                    AppError::Validation("That link is missing a host name.".into()).to_payload(),
                );
            }
        }
        "mailto" => {
            if url.path().is_empty() {
                return Err(
                    AppError::Validation("That email link is missing an address.".into())
                        .to_payload(),
                );
            }
        }
        _ => {
            return Err(AppError::Validation(
                "Only web links (http or https) and email links can be opened.".into(),
            )
            .to_payload());
        }
    }
    Ok(url)
}

/// Open a validated web or email link in the user's default browser. This
/// avoids exposing the shell or opener plugins to the webview.
#[tauri::command]
fn open_external_url(url: String) -> Result<(), ErrorPayload> {
    let parsed = validate_external_url(&url)?;
    open::that_detached(parsed.as_str())
        .map_err(|error| open_failure(format!("Could not open the link in your browser: {error}")))
}

/// Open Cairn's data folder (database and logs) in the system file manager.
#[tauri::command]
async fn open_app_location(state: State<'_, AppState>) -> Result<(), ErrorPayload> {
    let paths = state.service.paths().clone();
    paths
        .ensure_dirs()
        .map_err(|error| open_failure(format!("Could not create the data folder: {error}")))?;
    open::that_detached(&paths.data_dir).map_err(|error| {
        open_failure(format!(
            "Could not open the data folder in your file manager: {error}"
        ))
    })
}

/// Optional breadcrumb from the UI. Messages are length-limited and logged at
/// the selected level; callers must not include secrets or conversation text.
#[tauri::command]
fn log_frontend_event(level: String, message: String) {
    let text: String = message
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_FRONTEND_LOG_CHARS)
        .collect();
    match level.as_str() {
        "error" => tracing::error!(frontend = true, "{text}"),
        "warn" => tracing::warn!(frontend = true, "{text}"),
        _ => tracing::info!(frontend = true, "{text}"),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app.path().app_data_dir().map_err(|error| {
                std::io::Error::other(format!("cannot resolve app data directory: {error}"))
            })?;
            let paths = AppPaths::from_data_dir(data_dir);
            paths.ensure_dirs()?;

            let log_guard = match init_logging(&paths.log_dir, cfg!(debug_assertions)) {
                Ok(guard) => Some(guard),
                Err(error) => {
                    eprintln!("Cairn could not initialise file logging: {error}");
                    None
                }
            };

            let secrets = Arc::new(KeyringSecretStore::new(SECRET_SERVICE));
            let service = tauri::async_runtime::block_on(AppService::new(paths, secrets))
                .map_err(|error| std::io::Error::other(error.to_string()))?;

            app.manage(AppState {
                service: Arc::new(service),
                _log_guard: Mutex::new(log_guard),
            });
            tracing::info!(version = env!("CARGO_PKG_VERSION"), "Cairn desktop started");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            get_conversation,
            rename_conversation,
            set_conversation_pinned,
            delete_conversation,
            clear_conversations,
            update_settings,
            set_last_conversation,
            save_provider,
            delete_provider,
            test_provider,
            fetch_provider_models,
            start_chat,
            edit_and_resend,
            regenerate,
            stop_chat,
            get_diagnostics,
            open_app_location,
            open_external_url,
            log_frontend_event,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Cairn");
}
