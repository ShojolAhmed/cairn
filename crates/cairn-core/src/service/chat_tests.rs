//! End-to-end chat tests against a tiny local OpenAI-compatible mock server.
//! They exercise the real HTTP client, SSE parser, adapter, service, database,
//! cancellation, and event payload shape.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use super::*;
use crate::models::{
    ChatEventPayload, GenerationParams, ProviderDraft, ProviderFormat, ReasoningConfig,
};
use crate::secrets::MemorySecretStore;

struct MockServer {
    base_url: String,
    handle: JoinHandle<()>,
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn start_mock() -> MockServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let _ = handle_connection(socket).await;
            });
        }
    });
    MockServer {
        base_url: format!("http://{address}/v1"),
        handle,
    }
}

async fn handle_connection(mut socket: TcpStream) -> std::io::Result<()> {
    let mut buffer = Vec::new();
    let mut temp = [0u8; 4096];
    let header_end = loop {
        let read = socket.read(&mut temp).await?;
        if read == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&temp[..read]);
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break position + 4;
        }
    };

    let header_text = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let first_line = header_text.lines().next().unwrap_or("");
    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
    let content_length = header_text
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                value.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);

    while buffer.len() < header_end + content_length {
        let read = socket.read(&mut temp).await?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&temp[..read]);
    }
    let body_bytes = &buffer[header_end..(header_end + content_length).min(buffer.len())];
    let body: Value = serde_json::from_slice(body_bytes).unwrap_or(Value::Null);

    if path.ends_with("/models") {
        let response = json!({
            "object": "list",
            "data": [
                { "id": "zeta" },
                { "id": "mock-model" },
                { "id": "alpha" }
            ]
        });
        return write_json(&mut socket, "200 OK", "", &response.to_string()).await;
    }

    if path.ends_with("/chat/completions") {
        let stream = body.get("stream").and_then(Value::as_bool).unwrap_or(false);
        let prompt = body
            .get("messages")
            .and_then(Value::as_array)
            .and_then(|messages| {
                messages
                    .iter()
                    .rev()
                    .find(|message| message.get("role").and_then(Value::as_str) == Some("user"))
            })
            .and_then(|message| message.get("content").and_then(Value::as_str))
            .unwrap_or("")
            .to_string();

        // Model-keyed failure shapes used by the diagnostics tests.
        let model = body.get("model").and_then(Value::as_str).unwrap_or("");
        if model == "html-page-model" {
            return write_text(
                &mut socket,
                "200 OK",
                "text/html; charset=utf-8",
                "",
                "<!DOCTYPE html><html><head><title>Gateway sign-in</title></head><body>Please sign in.</body></html>",
            )
            .await;
        }
        if model == "auth-model" {
            return write_text(
                &mut socket,
                "401 Unauthorized",
                "application/json",
                "x-request-id: req-diagnostic-401\r\n",
                r#"{"error":{"message":"Invalid token sk-live-1234567890abcdef","type":"invalid_request_error"}}"#,
            )
            .await;
        }

        if prompt.contains("http-429") {
            let error = json!({ "error": { "message": "Rate limit reached for mock-model", "type": "rate_limit_error" } });
            return write_json(
                &mut socket,
                "429 Too Many Requests",
                "Retry-After: 3\r\nx-request-id: req-rate-429\r\n",
                &error.to_string(),
            )
            .await;
        }

        if !stream {
            let response = json!({
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "reasoning_content": "Quick thought",
                        "content": "Non-stream reply"
                    }
                }]
            });
            return write_json(&mut socket, "200 OK", "", &response.to_string()).await;
        }

        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nx-request-id: req-stream-1\r\nConnection: close\r\n\r\n";
        socket.write_all(head.as_bytes()).await?;
        socket.flush().await?;

        if prompt.contains("slow") {
            send_sse(
                &mut socket,
                &json!({"choices":[{"delta":{"reasoning_content":"Thinking first. "}}]})
                    .to_string(),
            )
            .await?;
            send_sse(
                &mut socket,
                &json!({"choices":[{"delta":{"content":"Hello"}}]}).to_string(),
            )
            .await?;
            tokio::time::sleep(Duration::from_millis(1800)).await;
            let _ = send_sse(
                &mut socket,
                &json!({"choices":[{"delta":{"content":" later"}}]}).to_string(),
            )
            .await;
            let _ = send_sse(&mut socket, "[DONE]").await;
            return Ok(());
        }

        if prompt.contains("fail-mid") {
            send_sse(
                &mut socket,
                &json!({"choices":[{"delta":{"content":"Partial"}}]}).to_string(),
            )
            .await?;
            tokio::time::sleep(Duration::from_millis(20)).await;
            send_sse(
                &mut socket,
                &json!({"error":{"message":"Rate limit reached","type":"rate_limit_error"}})
                    .to_string(),
            )
            .await?;
            return Ok(());
        }

        send_sse(
            &mut socket,
            &json!({"choices":[{"delta":{"reasoning_content":"Weighing options. "}}]}).to_string(),
        )
        .await?;
        tokio::time::sleep(Duration::from_millis(10)).await;
        send_sse(
            &mut socket,
            &json!({"choices":[{"delta":{"content":"Hello"}}]}).to_string(),
        )
        .await?;
        tokio::time::sleep(Duration::from_millis(10)).await;
        send_sse(
            &mut socket,
            &json!({"choices":[{"delta":{"content":" from Cairn."}}]}).to_string(),
        )
        .await?;
        send_sse(
            &mut socket,
            r#"{"choices":[],"usage":{"prompt_tokens":7,"completion_tokens":5}}"#,
        )
        .await?;
        send_sse(&mut socket, "[DONE]").await?;
        return Ok(());
    }

    write_json(
        &mut socket,
        "404 Not Found",
        "",
        r#"{"error":{"message":"not found"}}"#,
    )
    .await
}

async fn send_sse(socket: &mut TcpStream, data: &str) -> std::io::Result<()> {
    let payload = format!("data: {data}\n\n");
    socket.write_all(payload.as_bytes()).await?;
    socket.flush().await
}

async fn write_json(
    socket: &mut TcpStream,
    status: &str,
    extra_headers: &str,
    body: &str,
) -> std::io::Result<()> {
    write_text(socket, status, "application/json", extra_headers, body).await
}

async fn write_text(
    socket: &mut TcpStream,
    status: &str,
    content_type: &str,
    extra_headers: &str,
    body: &str,
) -> std::io::Result<()> {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n{extra_headers}\r\n{body}",
        body.len()
    );
    socket.write_all(response.as_bytes()).await?;
    socket.flush().await
}

fn gateway_draft(base_url: &str, streaming: bool) -> ProviderDraft {
    ProviderDraft {
        id: None,
        name: "Mock Gateway".into(),
        format: Some(ProviderFormat::OpenAiChat),
        base_url: base_url.into(),
        api_key: None,
        clear_api_key: false,
        models: vec![
            "mock-model".into(),
            "mock-model-2".into(),
            "auth-model".into(),
            "html-page-model".into(),
        ],
        params: GenerationParams {
            max_tokens: Some(2048),
            temperature: None,
            top_p: None,
            streaming,
            ..GenerationParams::default()
        },
        reasoning: ReasoningConfig::default(),
        headers: BTreeMap::new(),
        extra_body: None,
    }
}

async fn setup(streaming: bool) -> (AppService, MockServer) {
    let mock = start_mock().await;
    let service = AppService::new_in_memory(Arc::new(MemorySecretStore::new()))
        .await
        .unwrap();
    service
        .save_provider(gateway_draft(&mock.base_url, streaming))
        .await
        .unwrap();
    (service, mock)
}

async fn collect_until_terminal(
    handle: &mut ChatStreamHandle,
) -> (Vec<ChatStreamEvent>, ChatStreamEvent) {
    let mut events = Vec::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(6), handle.events.recv())
            .await
            .expect("timed out waiting for chat event")
            .expect("chat event channel closed before a terminal event");
        let terminal = matches!(
            event.payload,
            ChatEventPayload::Done { .. } | ChatEventPayload::Error { .. }
        );
        events.push(event);
        if terminal {
            let last = events.last().unwrap().clone();
            return (events, last);
        }
    }
}

async fn begin(
    service: &AppService,
    conversation_id: Option<String>,
    content: &str,
) -> ChatStreamHandle {
    begin_with_model(service, conversation_id, "mock-model", content).await
}

async fn begin_with_model(
    service: &AppService,
    conversation_id: Option<String>,
    model: &str,
    content: &str,
) -> ChatStreamHandle {
    let provider = service
        .list_providers()
        .await
        .unwrap()
        .into_iter()
        .find(|provider| !provider.builtin)
        .unwrap();
    let input = StartChatInput {
        attachments: vec![],
        conversation_id,
        content: content.into(),
        provider_id: provider.id,
        model: model.into(),
    };
    service.start_chat(input).await.unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn streaming_turn_persists_reasoning_text_and_event_shape() {
    let (service, _mock) = setup(true).await;
    let mut handle = begin(&service, None, "Hello there, Cairn").await;

    assert_eq!(
        handle.start.assistant_message.status,
        MessageStatus::Streaming
    );
    assert_eq!(handle.start.conversation.title, "Hello there, Cairn");
    assert_eq!(handle.start.conversation.message_count, 2);
    let conversation_id = handle.start.conversation_id.clone();

    let (events, terminal) = collect_until_terminal(&mut handle).await;

    // Delta events serialise with the flattened, tagged shape Tauri forwards.
    let first_json = serde_json::to_value(&events[0]).unwrap();
    assert_eq!(first_json["type"], "delta");
    assert_eq!(first_json["channel"], "reasoning");
    assert!(first_json.get("requestId").is_some());
    assert!(first_json.get("conversationId").is_some());
    assert!(first_json.get("messageId").is_some());

    let text_deltas: String = events
        .iter()
        .filter_map(|event| match &event.payload {
            ChatEventPayload::Delta {
                channel: DeltaChannel::Text,
                delta,
                ..
            } => Some(delta.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text_deltas, "Hello from Cairn.");

    let ChatEventPayload::Done {
        message,
        conversation,
    } = terminal.payload
    else {
        panic!("expected a done event, got {:?}", terminal.payload);
    };
    assert_eq!(message.status, MessageStatus::Complete);
    assert_eq!(message.content, "Hello from Cairn.");
    assert_eq!(message.reasoning, "Weighing options. ");
    assert_eq!(message.model_id.as_deref(), Some("mock-model"));
    assert_eq!(conversation.preview, "Hello from Cairn.");
    assert_eq!(conversation.message_count, 2);

    let detail = service
        .get_conversation(conversation_id.clone())
        .await
        .unwrap();
    assert_eq!(detail.messages.len(), 2);
    assert_eq!(detail.messages[0].role, Role::User);
    assert_eq!(detail.messages[1].status, MessageStatus::Complete);
    assert_eq!(
        (message.usage.input, message.usage.output),
        (Some(7), Some(5))
    );
    assert!(message.usage.estimate > 0);
    assert_eq!(detail.messages[1].usage, message.usage);
    assert_eq!(detail.messages[1].content, "Hello from Cairn.");
    assert_eq!(
        service
            .get_settings()
            .await
            .unwrap()
            .last_conversation_id
            .as_deref(),
        Some(conversation_id.as_str())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn follow_up_regenerate_and_edit_keep_history_consistent() {
    let (service, _mock) = setup(true).await;
    let first = begin(&service, None, "First question").await;
    let conversation_id = first.start.conversation_id.clone();
    let mut first = first;
    collect_until_terminal(&mut first).await;

    // Follow-up in the same conversation.
    let mut second = begin(&service, Some(conversation_id.clone()), "Second question").await;
    assert_eq!(second.start.conversation.message_count, 4);
    let (_, terminal) = collect_until_terminal(&mut second).await;
    assert!(matches!(terminal.payload, ChatEventPayload::Done { .. }));

    let detail = service
        .get_conversation(conversation_id.clone())
        .await
        .unwrap();
    assert_eq!(detail.messages.len(), 4);
    let first_user = detail.messages[0].clone();
    let last_assistant = detail.messages[3].clone();

    // Regenerate the newest reply: user turns stay, assistant id is replaced.
    let provider = service
        .list_providers()
        .await
        .unwrap()
        .into_iter()
        .find(|p| !p.builtin)
        .unwrap();
    let mut regenerated = service
        .regenerate(RegenerateInput {
            conversation_id: conversation_id.clone(),
            assistant_message_id: last_assistant.id.clone(),
            provider_id: provider.id.clone(),
            model: "mock-model".into(),
        })
        .await
        .unwrap();
    assert!(regenerated.start.user_message.is_none());
    assert_ne!(regenerated.start.assistant_message.id, last_assistant.id);
    collect_until_terminal(&mut regenerated).await;
    let detail = service
        .get_conversation(conversation_id.clone())
        .await
        .unwrap();
    assert_eq!(detail.messages.len(), 4);
    assert_ne!(detail.messages[3].id, last_assistant.id);
    assert_eq!(detail.messages[0].content, "First question");

    // Edit the first user message: everything after it is replaced by one new reply.
    let mut edited = service
        .edit_and_resend(EditAndResendInput {
            conversation_id: conversation_id.clone(),
            user_message_id: first_user.id.clone(),
            content: "  Edited first question  ".into(),
            provider_id: provider.id,
            model: "mock-model".into(),
        })
        .await
        .unwrap();
    assert_eq!(
        edited.start.user_message.as_ref().unwrap().content,
        "Edited first question"
    );
    assert_ne!(
        edited.start.assistant_message.id,
        regenerated.start.assistant_message.id
    );
    let (_, terminal) = collect_until_terminal(&mut edited).await;
    assert!(matches!(terminal.payload, ChatEventPayload::Done { .. }));
    let detail = service.get_conversation(conversation_id).await.unwrap();
    assert_eq!(detail.messages.len(), 2);
    assert_eq!(detail.messages[0].content, "Edited first question");
    assert_eq!(detail.messages[1].status, MessageStatus::Complete);
    // Editing the opening prompt refreshes the auto-generated title.
    assert_eq!(detail.conversation.title, "Edited first question");
    // Editing failed/empty placeholders never sends empty assistant history.
    assert!(messages_to_history(&detail.messages)
        .iter()
        .all(|message| !message.content.trim().is_empty()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_cancels_generation_and_keeps_partial_text() {
    let (service, _mock) = setup(true).await;
    let mut handle = begin(&service, None, "please be slow").await;
    let request_id = handle.start.request_id.clone();
    let message_id = handle.start.assistant_message.id.clone();

    // Wait for the first text delta ("Hello") from the slow mock response.
    loop {
        let event = tokio::time::timeout(Duration::from_secs(4), handle.events.recv())
            .await
            .unwrap()
            .unwrap();
        if let ChatEventPayload::Delta {
            channel: DeltaChannel::Text,
            delta,
            ..
        } = &event.payload
        {
            if delta == "Hello" {
                break;
            }
        }
    }
    assert!(service.stop_chat(&request_id));

    let mut terminal = None;
    while let Ok(Some(event)) =
        tokio::time::timeout(Duration::from_secs(2), handle.events.recv()).await
    {
        if matches!(
            event.payload,
            ChatEventPayload::Done { .. } | ChatEventPayload::Error { .. }
        ) {
            terminal = Some(event);
            break;
        }
    }
    let terminal = terminal.expect("stop should produce a terminal event promptly");
    let ChatEventPayload::Done { message, .. } = terminal.payload else {
        panic!("stopped generation should finish with a done event");
    };
    assert_eq!(message.status, MessageStatus::Stopped);
    assert_eq!(message.content, "Hello");
    assert_eq!(message.id, message_id);
    assert!(!service.stop_chat(&request_id));
    tokio::time::sleep(Duration::from_millis(50)).await;

    let detail = service
        .get_conversation(handle.start.conversation_id.clone())
        .await
        .unwrap();
    assert_eq!(detail.messages[1].status, MessageStatus::Stopped);
    assert_eq!(detail.messages[1].content, "Hello");
    assert!(!detail.messages[1].content.contains("later"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn parses_http_rate_limits_and_midstream_errors() {
    let (service, _mock) = setup(true).await;

    // HTTP 429 before any content: retry-after and status are preserved.
    let mut limited = begin(&service, None, "http-429 please").await;
    let limited_conversation = limited.start.conversation_id.clone();
    let (_, terminal) = collect_until_terminal(&mut limited).await;
    let ChatEventPayload::Error { error, message, .. } = terminal.payload else {
        panic!("expected an error event");
    };
    assert_eq!(error.code, crate::error::ErrorCode::ProviderRateLimit);
    assert!(error.retryable);
    assert_eq!(error.status, Some(429));
    assert_eq!(error.retry_after_secs, Some(3));
    assert_eq!(message.status, MessageStatus::Error);
    let diag = error.diagnostics.as_ref().expect("wire diagnostics");
    assert_eq!(diag.method.as_deref(), Some("POST"));
    assert!(
        diag.endpoint
            .as_deref()
            .unwrap()
            .ends_with("/v1/chat/completions"),
        "unexpected endpoint: {:?}",
        diag.endpoint
    );
    assert_eq!(diag.status_text.as_deref(), Some("429 Too Many Requests"));
    assert_eq!(diag.request_id.as_deref(), Some("req-rate-429"));
    assert_eq!(diag.content_type.as_deref(), Some("application/json"));
    assert!(diag
        .response_body
        .as_deref()
        .unwrap()
        .contains("rate_limit_error"));

    // Error persisted with the message, including its diagnostics.
    let detail = service
        .get_conversation(limited_conversation)
        .await
        .unwrap();
    assert_eq!(detail.messages[1].status, MessageStatus::Error);
    assert_eq!(
        detail.messages[1].error.as_ref().map(|error| error.code),
        Some(crate::error::ErrorCode::ProviderRateLimit)
    );
    let stored = detail.messages[1]
        .error
        .as_ref()
        .and_then(|error| error.diagnostics.as_ref())
        .expect("persisted diagnostics");
    assert_eq!(stored.request_id.as_deref(), Some("req-rate-429"));
    assert!(stored
        .response_body
        .as_deref()
        .unwrap()
        .contains("Rate limit reached"));

    // Mid-stream error after partial output keeps the partial reply and
    // inherits the endpoint/request id of the streaming response.
    let mut broken = begin(&service, None, "fail-mid please").await;
    let (_, terminal) = collect_until_terminal(&mut broken).await;
    let ChatEventPayload::Error { error, message, .. } = terminal.payload else {
        panic!("expected an error event");
    };
    assert_eq!(message.status, MessageStatus::Error);
    assert_eq!(message.content, "Partial");
    assert_eq!(error.code, crate::error::ErrorCode::ProviderRateLimit);
    assert!(error.retryable);
    let diag = error.diagnostics.as_ref().expect("stream diagnostics");
    assert!(diag
        .endpoint
        .as_deref()
        .unwrap()
        .ends_with("/v1/chat/completions"));
    assert_eq!(diag.status_text.as_deref(), Some("200 OK"));
    assert_eq!(diag.request_id.as_deref(), Some("req-stream-1"));
    assert_eq!(diag.content_type.as_deref(), Some("text/event-stream"));
    assert!(diag
        .response_body
        .as_deref()
        .unwrap()
        .contains("Rate limit reached"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn diagnostics_explain_auth_failures_and_html_pages_without_leaking_keys() {
    let (service, _mock) = setup(false).await;

    // Wrong credentials: the provider echoes the rejected key in its response.
    let mut rejected = begin_with_model(&service, None, "auth-model", "Hello").await;
    let (_, terminal) = collect_until_terminal(&mut rejected).await;
    let ChatEventPayload::Error { error, message, .. } = terminal.payload else {
        panic!("expected an error event");
    };
    assert_eq!(error.code, crate::error::ErrorCode::ProviderAuth);
    assert_eq!(message.status, MessageStatus::Error);
    assert!(!message.content.contains("invalid_request_error"));
    // The friendly message stays abstract; the raw error lives in diagnostics.
    assert!(!error.message.contains("invalid_request_error"));
    let diag = error.diagnostics.as_ref().expect("auth diagnostics");
    assert_eq!(diag.status_text.as_deref(), Some("401 Unauthorized"));
    assert_eq!(diag.request_id.as_deref(), Some("req-diagnostic-401"));
    assert_eq!(diag.content_type.as_deref(), Some("application/json"));
    let body = diag.response_body.as_deref().expect("response excerpt");
    assert!(body.contains("invalid_request_error"));
    assert!(body.contains("[redacted]"));
    assert!(!body.contains("sk-live-1234567890abcdef"));
    let serialized = serde_json::to_string(&error).unwrap();
    assert!(!serialized.contains("sk-live-1234567890abcdef"));

    // Right URL for the API but an HTML sign-in page instead of JSON.
    let mut html = begin_with_model(&service, None, "html-page-model", "Hello").await;
    let (_, terminal) = collect_until_terminal(&mut html).await;
    let ChatEventPayload::Error { error, .. } = terminal.payload else {
        panic!("expected an error event");
    };
    assert_eq!(error.code, crate::error::ErrorCode::ProviderResponse);
    let diag = error.diagnostics.as_ref().expect("html diagnostics");
    assert_eq!(diag.status_text.as_deref(), Some("200 OK"));
    assert_eq!(
        diag.content_type.as_deref(),
        Some("text/html; charset=utf-8")
    );
    assert!(diag
        .endpoint
        .as_deref()
        .unwrap()
        .ends_with("/v1/chat/completions"));
    assert!(diag
        .response_body
        .as_deref()
        .unwrap()
        .contains("<title>Gateway sign-in</title>"));
    // The default message still speaks in plain language.
    assert!(!error.message.contains("<html>"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn non_streaming_mode_returns_complete_reply() {
    let (service, _mock) = setup(false).await;
    let mut handle = begin(&service, None, "Hello without streaming").await;
    let (_, terminal) = collect_until_terminal(&mut handle).await;
    let ChatEventPayload::Done { message, .. } = terminal.payload else {
        panic!("expected done");
    };
    assert_eq!(message.content, "Non-stream reply");
    assert_eq!(message.reasoning, "Quick thought");
    assert_eq!(message.status, MessageStatus::Complete);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn validates_selection_and_supports_models_and_connection_test() {
    let (service, mock) = setup(true).await;
    let provider = service
        .list_providers()
        .await
        .unwrap()
        .into_iter()
        .find(|p| !p.builtin)
        .unwrap();

    // Unknown model is rejected before a conversation is created.
    let err = service
        .start_chat(StartChatInput {
            attachments: vec![],
            conversation_id: None,
            content: "Hi".into(),
            provider_id: provider.id.clone(),
            model: "not-configured".into(),
        })
        .await
        .err()
        .unwrap();
    assert!(matches!(err, AppError::Validation(_)));
    assert!(service.list_conversations().await.unwrap().is_empty());

    // Built-in without a key is not usable, with actionable guidance.
    let err = service
        .start_chat(StartChatInput {
            attachments: vec![],
            conversation_id: None,
            content: "Hello".into(),
            provider_id: "openai".into(),
            model: "gpt-4.1".into(),
        })
        .await
        .err()
        .unwrap();
    assert!(matches!(err, AppError::Validation(_)));
    assert!(err.to_string().contains("API key"));

    // Model fetching uses the unsaved draft and returns a sorted, deduped list.
    let draft = gateway_draft(&mock.base_url, true);
    let models = service.fetch_provider_models(draft.clone()).await.unwrap();
    assert_eq!(models, vec!["alpha", "mock-model", "zeta"]);

    let result = service.test_provider(draft).await.unwrap();
    assert!(result.ok);
    assert_eq!(result.model, "mock-model");
    assert!(result.message.contains("Connected"));
}

#[test]
fn history_normalisation_merges_roles_and_drops_empty_placeholders() {
    let history = normalize_history(vec![
        ProviderMessage {
            attachments: vec![],
            role: ProviderRole::Assistant,
            content: "orphan".into(),
        },
        ProviderMessage {
            attachments: vec![],
            role: ProviderRole::User,
            content: "First".into(),
        },
        ProviderMessage {
            attachments: vec![],
            role: ProviderRole::Assistant,
            content: "   ".into(),
        },
        ProviderMessage {
            attachments: vec![],
            role: ProviderRole::User,
            content: "Second".into(),
        },
        ProviderMessage {
            attachments: vec![],
            role: ProviderRole::Assistant,
            content: "Answer one".into(),
        },
        ProviderMessage {
            attachments: vec![],
            role: ProviderRole::Assistant,
            content: "Answer two".into(),
        },
        ProviderMessage {
            attachments: vec![],
            role: ProviderRole::User,
            content: "Third".into(),
        },
    ]);
    assert_eq!(
        history,
        vec![
            ProviderMessage {
                attachments: vec![],
                role: ProviderRole::User,
                content: "First\n\nSecond".into()
            },
            ProviderMessage {
                attachments: vec![],
                role: ProviderRole::Assistant,
                content: "Answer one\n\nAnswer two".into()
            },
            ProviderMessage {
                attachments: vec![],
                role: ProviderRole::User,
                content: "Third".into()
            },
        ]
    );
}

#[test]
fn titles_are_compact_and_bounded() {
    assert_eq!(heuristic_title("  Hello   world  "), "Hello world");
    let long = "a".repeat(80);
    let title = heuristic_title(&long);
    assert_eq!(title.chars().count(), 49);
    assert!(title.ends_with('…'));
    assert_eq!(heuristic_title("   "), "New conversation");
}

#[tokio::test]
async fn override_controls_follow_up_and_document_search() {
    let (service, _mock) = setup(true).await;
    let mut first = begin(&service, None, "original").await;
    let id = first.start.conversation_id.clone();
    let provider = first.start.assistant_message.provider_id.clone().unwrap();
    collect_until_terminal(&mut first).await;
    service
        .set_model_override(id.clone(), Some((provider.clone(), "mock-model-2".into())))
        .await
        .unwrap();
    let mut next = service
        .start_chat(StartChatInput {
            conversation_id: Some(id.clone()),
            provider_id: provider,
            model: "mock-model".into(),
            content: "question".into(),
            attachments: vec![crate::Attachment {
                name: "a.txt".into(),
                mime: "text/plain".into(),
                text: None,
                data: "bmVlZGxl".into(),
            }],
        })
        .await
        .unwrap();
    assert_eq!(
        next.start.assistant_message.model_id.as_deref(),
        Some("mock-model-2")
    );
    collect_until_terminal(&mut next).await;
    assert_eq!(
        service.search_history("needle".into()).await.unwrap(),
        vec![id]
    );
}

#[tokio::test]
async fn removing_a_model_clears_its_override() {
    let (service, _mock) = setup(true).await;
    let mut first = begin(&service, None, "first").await;
    let id = first.start.conversation_id.clone();
    let provider = first.start.assistant_message.provider_id.clone().unwrap();
    collect_until_terminal(&mut first).await;
    service
        .set_model_override(id.clone(), Some((provider.clone(), "mock-model-2".into())))
        .await
        .unwrap();
    let mut config = service.db.get_provider(provider).await.unwrap();
    config.models.retain(|m| m != "mock-model-2");
    service.db.save_provider(config, 100).await.unwrap();
    assert!(service
        .get_conversation(id)
        .await
        .unwrap()
        .conversation
        .model_override
        .is_none());
}

#[test]
fn provider_image_limits_apply_to_replay_and_ignore_document_bytes() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut request = ProviderRequest {
        config: crate::providers::builtin::builtin_providers().remove(0),
        api_key: None,
        model: "claude-sonnet-4".into(),
        system: String::new(),
        messages: vec![],
        stream: true,
    };
    let message = |bytes| ProviderMessage {
        role: ProviderRole::User,
        content: String::new(),
        attachments: vec![crate::Attachment {
            name: "photo.png".into(),
            mime: "image/png".into(),
            text: None,
            data: STANDARD.encode(vec![0u8; bytes]),
        }],
    };
    request.config.format = ProviderFormat::AnthropicMessages;
    assert!(validate_media(&request, &[message(5_000_000)]).is_ok());
    assert!(validate_media(&request, &[message(5_000_001)]).is_err());
    request.config.format = ProviderFormat::Gemini;
    request.model = "gemini-2.5-flash".into();
    let mut history = [message(7_000_000), message(6_000_000)];
    assert!(validate_media(&request, &history).is_err());
    request.config.format = ProviderFormat::OpenAiChat;
    request.model = "gpt-4o".into();
    assert!(validate_media(&request, &history).is_ok());
    request.model = "text-only".into();
    assert!(validate_media(&request, &history).is_err());
    for m in &mut history {
        m.attachments[0].mime = "application/document".into();
    }
    assert!(validate_media(&request, &history).is_ok());
}
