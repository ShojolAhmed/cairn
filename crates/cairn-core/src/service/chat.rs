//! Chat orchestration.
//!
//! The service owns the full generation lifecycle: validating provider and
//! model, persisting the turn, streaming from the adapter, emitting transport-
//! neutral events, snapshotting partial output, and finalising the message.
//! A transport only forwards [`ChatStreamEvent`]s (Tauri events today, SSE for
//! the future Web UI).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::error::{AppError, AppResult, ProviderErrorKind};
use crate::models::{
    new_id, now_iso, ChatEventPayload, ChatStartResult, ChatStreamEvent, ChatStreamHandle,
    DeltaChannel, EditAndResendInput, Message, MessageStatus, ProviderMessage, ProviderRole,
    RegenerateInput, Role, StartChatInput, StreamChunk,
};
use crate::providers::{Provider, ProviderRequest};
use crate::secrets::provider_secret_key;
use crate::store::Database;

use super::{ActiveGeneration, AppService};

const MAX_USER_CONTENT_CHARS: usize = 200_000;
const SNAPSHOT_INTERVAL: Duration = Duration::from_millis(700);
const EVENT_BUFFER: usize = 128;

struct GenerationJob {
    request_id: String,
    conversation_id: String,
    assistant: Message,
    request: ProviderRequest,
    cancel: CancellationToken,
    tx: mpsc::Sender<ChatStreamEvent>,
}

enum Finish {
    Complete,
    Stopped,
    Failed(AppError),
}

fn validate_media(request: &ProviderRequest, history: &[ProviderMessage]) -> AppResult<()> {
    let images: Vec<_> = history
        .iter()
        .flat_map(|m| &m.attachments)
        .filter(|a| a.mime.starts_with("image/"))
        .collect();
    if images.is_empty() {
        return Ok(());
    }
    let model = request.model.to_ascii_lowercase();
    let name = model.rsplit('/').next().unwrap_or_default();
    if ![
        "gpt-4o",
        "gpt-4.1",
        "gpt-5",
        "o4-mini",
        "o3",
        "claude-3",
        "claude-sonnet",
        "claude-haiku",
        "claude-opus",
        "gemini-1.5",
        "gemini-2",
        "gemini-3",
        "llava",
        "qwen2.5-vl",
        "qwen3-vl",
        "gemma3",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
        || name.contains("text-only")
        || name.contains("o3-mini")
    {
        return Err(AppError::Validation(
            "This history contains images. Choose a supported vision model.".into(),
        ));
    }
    let budget = request.config.format.image_budget();
    if images
        .iter()
        .any(|a| a.byte_len() > budget.per_image_mb * 1_000_000)
    {
        return Err(AppError::Validation(format!(
            "Cairn allows up to {} MB per image for {}. Resize the image or choose another provider.",
            budget.per_image_mb, request.config.name
        )));
    }
    if images.iter().map(|a| a.byte_len()).sum::<usize>() > budget.history_mb * 1_000_000 {
        return Err(AppError::Validation(format!(
            "Images in this chat exceed the {} MB history limit for {}. Start a new chat or choose another provider.",
            budget.history_mb, request.config.name
        )));
    }
    Ok(())
}
fn validate_content(raw: &str) -> AppResult<String> {
    let content = raw.trim();
    if content.is_empty() {
        return Err(AppError::Validation(
            "Write a message before sending.".into(),
        ));
    }
    if content.chars().count() > MAX_USER_CONTENT_CHARS {
        return Err(AppError::Validation(format!(
            "That message is too long. Keep messages under {MAX_USER_CONTENT_CHARS} characters."
        )));
    }
    Ok(content.to_string())
}

/// Turn the first message into a compact, readable conversation title.
pub fn heuristic_title(content: &str) -> String {
    let collapsed = content.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let mut title: String = chars.by_ref().take(48).collect();
    if title.is_empty() {
        return "New conversation".into();
    }
    if chars.next().is_some() {
        title.push('…');
    }
    title
}

fn user_message(conversation_id: &str, content: &str, now: &str) -> Message {
    Message {
        usage: Default::default(),
        attachments: vec![],
        id: new_id(),
        conversation_id: conversation_id.to_string(),
        role: Role::User,
        content: content.to_string(),
        reasoning: String::new(),
        status: MessageStatus::Complete,
        provider_id: None,
        model_id: None,
        error: None,
        created_at: now.to_string(),
        updated_at: now.to_string(),
    }
}

fn assistant_placeholder(
    conversation_id: &str,
    provider_id: &str,
    model: &str,
    now: &str,
) -> Message {
    Message {
        usage: Default::default(),
        attachments: vec![],
        id: new_id(),
        conversation_id: conversation_id.to_string(),
        role: Role::Assistant,
        content: String::new(),
        reasoning: String::new(),
        status: MessageStatus::Streaming,
        provider_id: Some(provider_id.to_string()),
        model_id: Some(model.to_string()),
        error: None,
        created_at: now.to_string(),
        updated_at: now.to_string(),
    }
}

/// Convert stored messages into provider history. Empty assistant placeholders
/// (failed/stopped before any text) are skipped so they never produce invalid
/// empty content blocks.
fn messages_to_history(messages: &[Message]) -> Vec<ProviderMessage> {
    messages
        .iter()
        .filter_map(|message| {
            if message.role == Role::Assistant && message.content.trim().is_empty() {
                return None;
            }
            let role = match message.role {
                Role::User => ProviderRole::User,
                Role::Assistant => ProviderRole::Assistant,
            };
            Some(ProviderMessage {
                attachments: message.attachments.clone(),
                role,
                content: message.content.clone(),
            })
        })
        .collect()
}

/// Providers differ on whether consecutive same-role messages are accepted
/// (Anthropic and Gemini merge them, some gateways reject them). Normalising
/// once here keeps every adapter well-behaved: empty messages are removed and
/// consecutive same-role turns are joined with a blank line. A leading
/// assistant message (if malformed data ever produces one) is dropped.
pub fn normalize_history(messages: Vec<ProviderMessage>) -> Vec<ProviderMessage> {
    let mut out: Vec<ProviderMessage> = Vec::new();
    for mut message in messages {
        for file in &message.attachments {
            if let Some(text) = &file.text {
                message
                    .content
                    .push_str(&format!("\n\nAttached document ({})\n{}", file.name, text));
            }
        }
        message.attachments.retain(|a| a.text.is_none());
        if message.content.trim().is_empty() {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.role == message.role => {
                last.content.push_str("\n\n");
                last.attachments.extend(message.attachments.clone());
                last.content.push_str(message.content.trim());
            }
            _ => out.push(message),
        }
    }
    while out
        .first()
        .is_some_and(|message| message.role == ProviderRole::Assistant)
    {
        out.remove(0);
    }
    out
}

impl AppService {
    /// Send a new user message and begin streaming the assistant reply.
    pub async fn start_chat(&self, mut input: StartChatInput) -> AppResult<ChatStreamHandle> {
        if let Some(id) = input.conversation_id.clone() {
            if let Some(choice) = self.db.get_summary(id).await?.model_override {
                (input.provider_id, input.model) = choice;
            }
        }

        if !input.attachments.is_empty() {
            input.attachments = crate::media::prepare(
                input.attachments,
                self.db.load_settings().await?.attachment_limits,
            )
            .await?;
            if input.content.trim().is_empty() {
                input.content = "Describe the attached files.".into();
            }
        }
        let content = validate_content(&input.content)?;
        let mut request = self
            .prepare_generation(&input.provider_id, &input.model)
            .await?;
        let now = now_iso();
        let request_id = new_id();

        let (conversation_id, user, assistant, summary, history) = match input.conversation_id {
            Some(conversation_id) => {
                self.cancel_conversation(&conversation_id);
                let detail = self.db.get_conversation(conversation_id.clone()).await?;
                let mut raw = messages_to_history(&detail.messages);
                raw.push(ProviderMessage {
                    attachments: input.attachments.clone(),
                    role: ProviderRole::User,
                    content: content.clone(),
                });
                let history = normalize_history(raw);
                validate_media(&request, &history)?;
                let mut user = user_message(&conversation_id, &content, &now);
                user.attachments = input.attachments.clone();
                let assistant =
                    assistant_placeholder(&conversation_id, &input.provider_id, &input.model, &now);
                let summary = self
                    .db
                    .append_turn(conversation_id.clone(), user.clone(), assistant.clone())
                    .await?;
                (conversation_id, user, assistant, summary, history)
            }
            None => {
                let conversation_id = new_id();
                let history = normalize_history(vec![ProviderMessage {
                    attachments: input.attachments.clone(),
                    role: ProviderRole::User,
                    content: content.clone(),
                }]);
                let title = heuristic_title(&content);
                validate_media(&request, &history)?;
                let mut user = user_message(&conversation_id, &content, &now);
                user.attachments = input.attachments.clone();
                let assistant =
                    assistant_placeholder(&conversation_id, &input.provider_id, &input.model, &now);
                let summary = self
                    .db
                    .create_conversation_with_messages(
                        conversation_id.clone(),
                        title,
                        user.clone(),
                        assistant.clone(),
                    )
                    .await?;
                (conversation_id, user, assistant, summary, history)
            }
        };

        request.messages = history;
        self.remember_conversation(&conversation_id).await;
        Ok(self.spawn_generation(
            request_id,
            conversation_id,
            Some(user),
            assistant,
            summary,
            request,
        ))
    }

    /// Replace a user message, discard everything after it, and regenerate.
    pub async fn edit_and_resend(
        &self,
        mut input: EditAndResendInput,
    ) -> AppResult<ChatStreamHandle> {
        if let Some(choice) = self
            .db
            .get_summary(input.conversation_id.clone())
            .await?
            .model_override
        {
            (input.provider_id, input.model) = choice;
        }

        let content = validate_content(&input.content)?;
        let mut request = self
            .prepare_generation(&input.provider_id, &input.model)
            .await?;
        let detail = self
            .db
            .get_conversation(input.conversation_id.clone())
            .await?;
        let index = detail
            .messages
            .iter()
            .position(|message| message.id == input.user_message_id)
            .ok_or_else(|| AppError::NotFound("That message no longer exists.".into()))?;
        if detail.messages[index].role != Role::User {
            return Err(AppError::Validation(
                "Only your own messages can be edited.".into(),
            ));
        }
        let mut raw = messages_to_history(&detail.messages[..index]);
        raw.push(ProviderMessage {
            attachments: detail.messages[index].attachments.clone(),
            role: ProviderRole::User,
            content: content.clone(),
        });
        request.messages = normalize_history(raw);
        validate_media(&request, &request.messages)?;

        let now = now_iso();
        let request_id = new_id();
        let assistant = assistant_placeholder(
            &input.conversation_id,
            &input.provider_id,
            &input.model,
            &now,
        );
        self.cancel_conversation(&input.conversation_id);
        // Editing the opening message refreshes an auto-generated title. The
        // store only applies it while the current title is still the expected
        // value, so a manual rename is never overwritten.
        let retitle =
            (index == 0).then(|| (detail.conversation.title.clone(), heuristic_title(&content)));
        let (updated_user, summary) = self
            .db
            .replace_user_and_append(
                input.conversation_id.clone(),
                input.user_message_id,
                content,
                assistant.clone(),
                retitle,
            )
            .await?;

        Ok(self.spawn_generation(
            request_id,
            input.conversation_id,
            Some(updated_user),
            assistant,
            summary,
            request,
        ))
    }

    /// Replace an assistant message (and anything after it) with a fresh reply
    /// to the same preceding user prompt.
    pub async fn regenerate(&self, mut input: RegenerateInput) -> AppResult<ChatStreamHandle> {
        if let Some(choice) = self
            .db
            .get_summary(input.conversation_id.clone())
            .await?
            .model_override
        {
            (input.provider_id, input.model) = choice;
        }

        let detail = self
            .db
            .get_conversation(input.conversation_id.clone())
            .await?;
        let index = detail
            .messages
            .iter()
            .position(|message| message.id == input.assistant_message_id)
            .ok_or_else(|| AppError::NotFound("That reply no longer exists.".into()))?;
        if detail.messages[index].role != Role::Assistant {
            return Err(AppError::Validation(
                "Only assistant replies can be regenerated.".into(),
            ));
        }
        let history = normalize_history(messages_to_history(&detail.messages[..index]));
        if history
            .last()
            .is_none_or(|message| message.role != ProviderRole::User)
        {
            return Err(AppError::Validation(
                "This reply cannot be regenerated because there is no prompt before it.".into(),
            ));
        }
        let mut request = self
            .prepare_generation(&input.provider_id, &input.model)
            .await?;
        validate_media(&request, &history)?;
        request.messages = history;

        let now = now_iso();
        let request_id = new_id();
        let assistant = assistant_placeholder(
            &input.conversation_id,
            &input.provider_id,
            &input.model,
            &now,
        );
        self.cancel_conversation(&input.conversation_id);
        let summary = self
            .db
            .replace_assistant(
                input.conversation_id.clone(),
                input.assistant_message_id,
                assistant.clone(),
            )
            .await?;

        Ok(self.spawn_generation(
            request_id,
            input.conversation_id,
            None,
            assistant,
            summary,
            request,
        ))
    }

    /// Request cancellation of an active generation. Returns `false` when the
    /// request already finished or is unknown (safe to call from a Stop button).
    pub fn stop_chat(&self, request_id: &str) -> bool {
        let active = self.active.lock().ok();
        let Some(active) = active else {
            return false;
        };
        match active.get(request_id) {
            Some(generation) => {
                generation.token.cancel();
                true
            }
            None => false,
        }
    }

    /// Used by chat commands with an existing conversation before replacing
    /// history, and by the conversation service before deletes.
    pub(super) fn cancel_conversation(&self, conversation_id: &str) {
        let Ok(active) = self.active.lock() else {
            return;
        };
        for generation in active.values() {
            if generation.conversation_id == conversation_id {
                generation.token.cancel();
            }
        }
    }

    pub(super) fn cancel_conversations(&self, conversation_ids: &[String]) {
        if let Ok(active) = self.active.lock() {
            for generation in active.values() {
                if conversation_ids.contains(&generation.conversation_id) {
                    generation.token.cancel();
                }
            }
        }
    }

    pub(super) fn cancel_all(&self) {
        if let Ok(active) = self.active.lock() {
            for generation in active.values() {
                generation.token.cancel();
            }
        }
    }

    async fn remember_conversation(&self, conversation_id: &str) {
        match self.db.load_settings().await {
            Ok(mut settings) => {
                if settings.last_conversation_id.as_deref() != Some(conversation_id) {
                    settings.last_conversation_id = Some(conversation_id.to_string());
                    if let Err(error) = self.db.save_settings(settings).await {
                        tracing::warn!(%error, "could not update last conversation pointer");
                    }
                }
            }
            Err(error) => tracing::warn!(%error, "could not load settings to update pointer"),
        }
    }

    /// Validate the selected provider/model, resolve its credential, and build
    /// the shell of a provider request (messages are filled by the caller).
    async fn prepare_generation(
        &self,
        provider_id: &str,
        model: &str,
    ) -> AppResult<ProviderRequest> {
        let config = self.db.get_provider(provider_id.to_string()).await.map_err(|error| {
            match error {
                AppError::NotFound(_) => AppError::NotFound(
                    "The selected provider no longer exists. Choose another provider or add it in Settings.".into(),
                ),
                other => other,
            }
        })?;

        if config.requires_api_key && !config.has_api_key {
            return Err(AppError::Validation(format!(
                "{} needs an API key before you can chat. Add one in Settings → Providers.",
                config.name
            )));
        }
        if config.models.is_empty() {
            return Err(AppError::Validation(format!(
                "{} has no models configured. Add a model in Settings → Providers.",
                config.name
            )));
        }
        if !config.models.iter().any(|candidate| candidate == model) {
            return Err(AppError::Validation(format!(
                "The model '{model}' is not configured for {}. Choose another model or add it in provider settings.",
                config.name
            )));
        }

        let api_key = if config.has_api_key {
            self.secrets.get(&provider_secret_key(&config.id)).await?
        } else {
            None
        };
        if config.requires_api_key && api_key.is_none() {
            return Err(AppError::Validation(format!(
                "The API key for {} is missing from the credential store. Re-enter it in Settings → Providers.",
                config.name
            )));
        }

        let settings = self.db.load_settings().await?;
        let stream = config.params.streaming;
        Ok(ProviderRequest {
            config,
            api_key,
            model: model.to_string(),
            system: settings.system_prompt,
            messages: Vec::new(),
            stream,
        })
    }

    fn spawn_generation(
        &self,
        request_id: String,
        conversation_id: String,
        user_message: Option<Message>,
        assistant: Message,
        summary: crate::models::ConversationSummary,
        request: ProviderRequest,
    ) -> ChatStreamHandle {
        let adapter = self.hub.adapter(request.config.format);
        let cancel = CancellationToken::new();
        let (tx, rx) = mpsc::channel(EVENT_BUFFER);

        if let Ok(mut active) = self.active.lock() {
            active.insert(
                request_id.clone(),
                ActiveGeneration {
                    conversation_id: conversation_id.clone(),
                    token: cancel.clone(),
                },
            );
        }

        let start = ChatStartResult {
            request_id: request_id.clone(),
            conversation_id: conversation_id.clone(),
            user_message,
            assistant_message: assistant.clone(),
            conversation: summary,
        };

        let job = GenerationJob {
            request_id: request_id.clone(),
            conversation_id,
            assistant,
            request,
            cancel: cancel.clone(),
            tx,
        };
        let db = self.db.clone();
        let active = Arc::clone(&self.active);
        tokio::spawn(async move {
            run_generation(db, adapter, job, Arc::clone(&active)).await;
            release_active(&active, &request_id);
        });

        ChatStreamHandle {
            start,
            events: rx,
            cancel,
        }
    }
}

fn snapshot_event(
    request_id: &str,
    conversation_id: &str,
    message_id: &str,
    payload: ChatEventPayload,
) -> ChatStreamEvent {
    ChatStreamEvent {
        request_id: request_id.to_string(),
        conversation_id: conversation_id.to_string(),
        message_id: message_id.to_string(),
        payload,
    }
}

async fn emit_delta(
    tx: &mpsc::Sender<ChatStreamEvent>,
    events_open: &mut bool,
    request_id: &str,
    assistant: &Message,
    channel: DeltaChannel,
    delta: &str,
) {
    if !*events_open || delta.is_empty() {
        return;
    }
    let event = snapshot_event(
        request_id,
        &assistant.conversation_id,
        &assistant.id,
        ChatEventPayload::Delta {
            channel,
            usage: assistant.usage,
            delta: delta.to_string(),
        },
    );
    if tx.send(event).await.is_err() {
        // The consumer went away (window closed or HTTP client disconnected).
        // Keep generating and persisting so the finished reply is not lost.
        *events_open = false;
    }
}

fn release_active(active: &Arc<Mutex<HashMap<String, ActiveGeneration>>>, request_id: &str) {
    if let Ok(mut map) = active.lock() {
        map.remove(request_id);
    }
}

async fn run_generation(
    db: Database,
    adapter: Arc<dyn Provider>,
    job: GenerationJob,
    active: Arc<Mutex<HashMap<String, ActiveGeneration>>>,
) {
    let GenerationJob {
        request_id,
        conversation_id,
        mut assistant,
        request,
        cancel,
        tx,
    } = job;
    let message_id = assistant.id.clone();
    let provider_id = assistant.provider_id.clone().unwrap_or_default();

    let mut content = String::new();
    let mut reasoning = String::new();
    let mut output_chars = 0u64;
    let mut events_open = true;
    let mut last_snapshot = Instant::now();

    let finish: Finish = 'run: {
        let mut stream = tokio::select! {
            biased;
            _ = cancel.cancelled() => break 'run Finish::Stopped,
            result = adapter.chat(request) => match result {
                Ok(stream) => stream,
                Err(error) => break 'run Finish::Failed(error),
            },
        };

        loop {
            let item = tokio::select! {
                biased;
                _ = cancel.cancelled() => break 'run Finish::Stopped,
                item = stream.recv() => item,
            };
            match item {
                None => break,
                Some(Ok(StreamChunk::Usage(input, output))) => {
                    assistant.usage.input = input.or(assistant.usage.input);
                    assistant.usage.output = output.or(assistant.usage.output);
                }
                Some(Ok(StreamChunk::Reasoning(delta))) => {
                    output_chars += delta.chars().count() as u64;
                    assistant.usage.estimate = output_chars.div_ceil(4);
                    reasoning.push_str(&delta);
                    emit_delta(
                        &tx,
                        &mut events_open,
                        &request_id,
                        &assistant,
                        DeltaChannel::Reasoning,
                        &delta,
                    )
                    .await;
                }
                Some(Ok(StreamChunk::Text(delta))) => {
                    output_chars += delta.chars().count() as u64;
                    assistant.usage.estimate = output_chars.div_ceil(4);
                    content.push_str(&delta);
                    emit_delta(
                        &tx,
                        &mut events_open,
                        &request_id,
                        &assistant,
                        DeltaChannel::Text,
                        &delta,
                    )
                    .await;
                }
                Some(Err(error)) => break 'run Finish::Failed(error),
            }

            if last_snapshot.elapsed() >= SNAPSHOT_INTERVAL {
                if let Err(error) = db
                    .update_message_content(
                        message_id.clone(),
                        content.clone(),
                        reasoning.clone(),
                        assistant.usage,
                        now_iso(),
                    )
                    .await
                {
                    tracing::warn!(%error, "could not snapshot streaming message");
                }
                last_snapshot = Instant::now();
            }
        }

        if cancel.is_cancelled() {
            Finish::Stopped
        } else {
            Finish::Complete
        }
    };

    let finish = match finish {
        Finish::Complete if content.trim().is_empty() && reasoning.trim().is_empty() => {
            Finish::Failed(AppError::provider(
                Some(provider_id.clone()),
                ProviderErrorKind::Response,
                None,
                "The model returned an empty response. Try again or check the model configuration.",
            ))
        }
        Finish::Complete if content.trim().is_empty() => Finish::Failed(AppError::provider(
            Some(provider_id.clone()),
            ProviderErrorKind::Response,
            None,
            "The model finished reasoning without producing an answer. Increase max output tokens or lower reasoning effort, then try again.",
        )),
        other => other,
    };

    let now = now_iso();
    let (status, stored_error) = match &finish {
        Finish::Complete => (MessageStatus::Complete, None),
        Finish::Stopped => (MessageStatus::Stopped, None),
        Finish::Failed(error) => {
            let payload = error.to_payload();
            tracing::warn!(
                provider = %provider_id,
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
                "generation ended with an error"
            );
            (MessageStatus::Error, Some(payload))
        }
    };

    assistant.content = content;
    assistant.reasoning = reasoning;
    assistant.status = status;
    assistant.error = stored_error;
    assistant.updated_at = now;

    if let Err(error) = db.finalize_message(assistant.clone()).await {
        tracing::error!(%error, "could not persist final assistant message");
        let payload = AppError::Storage(error.to_string()).to_payload();
        if let Ok(conversation) = db.get_summary(conversation_id.clone()).await {
            let event = snapshot_event(
                &request_id,
                &conversation_id,
                &message_id,
                ChatEventPayload::Error {
                    error: payload,
                    message: assistant,
                    conversation,
                },
            );
            // Release before emitting the terminal event so `stop_chat` reports
            // "already finished" as soon as a client observes completion.
            release_active(&active, &request_id);
            let _ = tx.send(event).await;
        }
        return;
    }

    // A deleted conversation produces no summary; there is nothing to emit.
    let Ok(conversation) = db.get_summary(conversation_id.clone()).await else {
        return;
    };
    let payload = match &assistant.error {
        Some(error) => ChatEventPayload::Error {
            error: error.clone(),
            message: assistant,
            conversation,
        },
        None => ChatEventPayload::Done {
            message: assistant,
            conversation,
        },
    };
    let event = snapshot_event(&request_id, &conversation_id, &message_id, payload);
    release_active(&active, &request_id);
    let _ = tx.send(event).await;
}

#[cfg(test)]
#[path = "chat_tests.rs"]
mod tests;
