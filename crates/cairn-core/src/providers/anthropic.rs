//! Anthropic Messages API adapter (`POST /v1/messages`).
//!
//! Handles Anthropic-specific behaviour: the `anthropic-version` header,
//! `x-api-key` authentication, system prompts as a top-level field, extended
//! thinking budgets, and the event-typed SSE protocol (`content_block_delta`,
//! `thinking_delta`, `message_stop`, …).

use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{json, Map, Value};
use tokio::sync::mpsc;

use crate::error::{AppError, AppResult, ProviderErrorKind};
use crate::models::{ProviderConfig, ProviderFormat, ReasoningEffort, ReasoningMode, StreamChunk};

use super::http::{self, HEADERS_TIMEOUT, MODELS_TIMEOUT, NON_STREAM_TIMEOUT, STREAM_IDLE_TIMEOUT};
use super::sse::{SseEvent, SseParser};
use super::{
    apply_custom_headers, base_headers, clean_key, has_header, normalize_models, Provider,
    ProviderRequest, ProviderStream,
};

const ANTHROPIC_VERSION: &str = "2023-06-01";

pub struct AnthropicProvider {
    client: Client,
}

impl AnthropicProvider {
    pub fn new(client: Client) -> Self {
        Self { client }
    }
}

/// Canonicalise an Anthropic base URL to the API root.
pub fn normalize_base_url(raw: &str) -> String {
    let mut base = raw.trim().trim_end_matches('/').to_string();
    for suffix in ["/v1/messages", "/v1"] {
        if base.to_ascii_lowercase().ends_with(suffix) {
            base.truncate(base.len() - suffix.len());
            base = base.trim_end_matches('/').to_string();
            break;
        }
    }
    base
}

fn messages_endpoint(base_url: &str) -> String {
    format!("{}/v1/messages", normalize_base_url(base_url))
}

fn models_endpoint(base_url: &str) -> String {
    format!("{}/v1/models?limit=1000", normalize_base_url(base_url))
}

/// Token budget used for extended thinking at each effort level. Anthropic
/// requires `budget_tokens >= 1024` and strictly less than `max_tokens`.
pub fn thinking_budget(effort: ReasoningEffort) -> u32 {
    match effort {
        ReasoningEffort::Low => 2048,
        ReasoningEffort::Medium => 8192,
        ReasoningEffort::High => 16384,
    }
}

/// Build the Messages request body. Returns a validation error when the
/// configured output limit cannot accommodate the thinking budget.
pub fn build_body(request: &ProviderRequest) -> AppResult<Value> {
    let mut body = match &request.config.extra_body {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    };

    body.insert("model".into(), json!(request.model));
    body.insert("stream".into(), json!(request.stream));

    if !request.system.trim().is_empty() {
        body.insert("system".into(), json!(request.system));
    }

    let messages: Vec<Value> = request
        .messages
        .iter()
        .map(|message| json!({ "role": message.role.as_str(), "content": parts(message) }))
        .collect();
    body.insert("messages".into(), Value::Array(messages));

    let params = &request.config.params;
    let thinking = request.config.reasoning.mode == ReasoningMode::Enabled;
    let budget = thinking.then(|| thinking_budget(request.config.reasoning.effort));

    let max_tokens = match (params.max_tokens, budget) {
        (Some(max_tokens), Some(budget)) if max_tokens <= budget => {
            return Err(AppError::Validation(format!(
                "Max output tokens ({max_tokens}) must be greater than the Anthropic thinking budget ({budget}). Increase max output tokens or lower reasoning effort."
            )));
        }
        (Some(max_tokens), _) => max_tokens,
        (None, Some(budget)) => budget + 4096,
        (None, None) => 4096,
    };
    body.insert("max_tokens".into(), json!(max_tokens));

    if let Some(budget) = budget {
        body.insert(
            "thinking".into(),
            json!({ "type": "enabled", "budget_tokens": budget }),
        );
        // Extended thinking does not allow a custom temperature/top_p.
    } else {
        if let Some(temperature) = params.temperature {
            body.insert("temperature".into(), json!(temperature));
        }
        if let Some(top_p) = params.top_p {
            body.insert("top_p".into(), json!(top_p));
        }
    }

    Ok(Value::Object(body))
}

#[async_trait]
impl Provider for AnthropicProvider {
    async fn chat(&self, request: ProviderRequest) -> AppResult<ProviderStream> {
        let body = build_body(&request)?;
        let url = messages_endpoint(&request.config.base_url);
        let provider_id = request.config.id.clone();
        let mut builder = base_headers(self.client.post(&url).json(&body), request.stream)
            .header("anthropic-version", ANTHROPIC_VERSION);
        if let Some(key) = clean_key(request.api_key.as_deref()) {
            if !has_header(&request.config.headers, "x-api-key") {
                builder = builder.header("x-api-key", key);
            }
        }
        builder = apply_custom_headers(builder, &request.config.headers)?;

        if request.stream {
            let response = http::send_checked(
                builder,
                &provider_id,
                ProviderFormat::AnthropicMessages,
                HEADERS_TIMEOUT,
            )
            .await?;
            let (tx, stream) = ProviderStream::channel(64);
            tokio::spawn(read_stream(response, provider_id, tx));
            Ok(stream)
        } else {
            let response = http::send_checked(
                builder,
                &provider_id,
                ProviderFormat::AnthropicMessages,
                NON_STREAM_TIMEOUT,
            )
            .await?;
            let value =
                http::read_json_response(response, &provider_id, "POST", NON_STREAM_TIMEOUT)
                    .await?;
            parse_non_stream(&provider_id, &value)
        }
    }

    async fn list_models(
        &self,
        config: &ProviderConfig,
        api_key: Option<&str>,
    ) -> AppResult<Vec<String>> {
        let url = models_endpoint(&config.base_url);
        let mut builder = base_headers(self.client.get(&url), false)
            .header("anthropic-version", ANTHROPIC_VERSION);
        if let Some(key) = clean_key(api_key) {
            if !has_header(&config.headers, "x-api-key") {
                builder = builder.header("x-api-key", key);
            }
        }
        builder = apply_custom_headers(builder, &config.headers)?;
        let response = http::send_checked(
            builder,
            &config.id,
            ProviderFormat::AnthropicMessages,
            MODELS_TIMEOUT,
        )
        .await?;
        let value = http::read_json_response(response, &config.id, "GET", MODELS_TIMEOUT).await?;
        if value.get("error").is_some_and(|error| !error.is_null()) {
            return Err(http::error_from_value(
                &config.id,
                ProviderFormat::AnthropicMessages,
                Some(200),
                None,
                &value,
            ));
        }
        let models = value
            .get("data")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("id").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        Ok(normalize_models(models))
    }
}

fn counts(value: &Value) -> Option<StreamChunk> {
    let u = value
        .get("usage")
        .or_else(|| value.pointer("/message/usage"))?;
    let input = u.get("input_tokens").and_then(Value::as_u64);
    let output = u.get("output_tokens").and_then(Value::as_u64);
    (input.is_some() || output.is_some()).then_some(StreamChunk::Usage(input, output))
}
#[test]
fn reads_usage() {
    assert_eq!(
        counts(&json!({"usage":{"input_tokens":11,"output_tokens":5}})),
        Some(StreamChunk::Usage(Some(11), Some(5)))
    );
}
fn parse_non_stream(provider_id: &str, value: &Value) -> AppResult<ProviderStream> {
    if value.get("error").is_some_and(|error| !error.is_null()) {
        return Err(http::error_from_value(
            provider_id,
            ProviderFormat::AnthropicMessages,
            Some(200),
            None,
            value,
        ));
    }
    if value.get("stop_reason").and_then(Value::as_str) == Some("refusal") {
        return Err(blocked_error(provider_id));
    }

    let mut chunks = Vec::new();
    if let Some(blocks) = value.get("content").and_then(Value::as_array) {
        for block in blocks {
            let block_type = block.get("type").and_then(Value::as_str).unwrap_or("");
            let field = match block_type {
                "thinking" => "thinking",
                "text" => "text",
                _ => continue,
            };
            if let Some(text) = block.get(field).and_then(Value::as_str) {
                if !text.is_empty() {
                    chunks.push(chunk_for(block_type, text));
                }
            }
        }
    }
    chunks.extend(counts(value));
    Ok(ProviderStream::from_chunks(chunks))
}

fn chunk_for(block_type: &str, text: &str) -> StreamChunk {
    if block_type == "thinking" {
        StreamChunk::Reasoning(text.to_string())
    } else {
        StreamChunk::Text(text.to_string())
    }
}

fn blocked_error(provider_id: &str) -> AppError {
    AppError::provider(
        Some(provider_id.to_string()),
        ProviderErrorKind::Blocked,
        None,
        "The response was blocked by the provider's safety filters.",
    )
}

#[derive(Debug)]
enum StreamStep {
    Chunks(Vec<StreamChunk>),
    Done,
}

fn interpret_event(provider_id: &str, event: &SseEvent) -> AppResult<StreamStep> {
    let data = event.data.trim();
    if data.is_empty() {
        return Ok(StreamStep::Chunks(Vec::new()));
    }
    let value: Value = serde_json::from_str(data).map_err(|_| {
        AppError::provider(
            Some(provider_id.to_string()),
            ProviderErrorKind::Stream,
            None,
            "The provider sent a malformed streaming chunk.",
        )
    })?;
    let kind = event
        .event
        .as_deref()
        .filter(|name| !name.is_empty() && *name != "message")
        .or_else(|| value.get("type").and_then(Value::as_str))
        .unwrap_or("");

    match kind {
        "error" => Err(http::error_from_value(
            provider_id,
            ProviderFormat::AnthropicMessages,
            None,
            None,
            &value,
        )),
        "message_stop" => Ok(StreamStep::Done),
        "content_block_start" => {
            let block = value.get("content_block").unwrap_or(&Value::Null);
            let block_type = block.get("type").and_then(Value::as_str).unwrap_or("");
            let field = match block_type {
                "thinking" => "thinking",
                "text" => "text",
                _ => return Ok(StreamStep::Chunks(Vec::new())),
            };
            let chunks = block
                .get(field)
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(|text| vec![chunk_for(block_type, text)])
                .unwrap_or_default();
            Ok(StreamStep::Chunks(chunks))
        }
        "content_block_delta" => {
            let delta = value.get("delta").unwrap_or(&Value::Null);
            let delta_type = delta.get("type").and_then(Value::as_str).unwrap_or("");
            let chunk = match delta_type {
                "text_delta" => delta
                    .get("text")
                    .and_then(Value::as_str)
                    .filter(|text| !text.is_empty())
                    .map(|text| StreamChunk::Text(text.to_string())),
                "thinking_delta" => delta
                    .get("thinking")
                    .and_then(Value::as_str)
                    .filter(|text| !text.is_empty())
                    .map(|text| StreamChunk::Reasoning(text.to_string())),
                // signature_delta, input_json_delta, etc. are not display text.
                _ => None,
            };
            Ok(StreamStep::Chunks(chunk.into_iter().collect()))
        }
        "message_start" | "message_delta" => {
            if value.pointer("/delta/stop_reason").and_then(Value::as_str) == Some("refusal") {
                Err(blocked_error(provider_id))
            } else {
                Ok(StreamStep::Chunks(counts(&value).into_iter().collect()))
            }
        }
        // message_start, content_block_stop, ping, and future events.
        _ => Ok(StreamStep::Chunks(Vec::new())),
    }
}

async fn send_chunks(tx: &mpsc::Sender<AppResult<StreamChunk>>, chunks: Vec<StreamChunk>) -> bool {
    for chunk in chunks {
        if tx.send(Ok(chunk)).await.is_err() {
            return false;
        }
    }
    true
}

async fn read_stream(
    response: reqwest::Response,
    provider_id: String,
    tx: mpsc::Sender<AppResult<StreamChunk>>,
) {
    let context = http::response_diagnostics(&response, Some("POST"), None);
    let mut bytes = response.bytes_stream();
    let mut parser = SseParser::new();

    loop {
        let next = tokio::time::timeout(STREAM_IDLE_TIMEOUT, bytes.next()).await;
        let (events, at_eof) = match next {
            Err(_) => {
                let _ = tx
                    .send(Err(AppError::timeout(format!(
                        "{} stopped sending data. The partial reply was kept — retry to continue.",
                        http::provider_label(&provider_id)
                    ))
                    .with_diagnostics(Some(context.clone()))))
                    .await;
                return;
            }
            Ok(None) => (parser.finish(), true),
            Ok(Some(Err(_))) => {
                let _ = tx
                    .send(Err(
                        http::stream_interrupted().with_diagnostics(Some(context.clone()))
                    ))
                    .await;
                return;
            }
            Ok(Some(Ok(chunk))) => (parser.feed(&chunk), false),
        };

        for event in events {
            match interpret_event(&provider_id, &event) {
                Ok(StreamStep::Chunks(chunks)) => {
                    if !send_chunks(&tx, chunks).await {
                        return;
                    }
                }
                Ok(StreamStep::Done) => return,
                Err(error) => {
                    let _ = tx
                        .send(Err(http::attach_response_context(error, &context)))
                        .await;
                    return;
                }
            }
        }
        if at_eof {
            return;
        }
    }
}

fn parts(message: &crate::models::ProviderMessage) -> serde_json::Value {
    if message.attachments.is_empty() {
        return json!(message.content);
    }
    let mut parts = vec![json!({"type":"text","text":message.content})];
    for a in &message.attachments {
        parts.push(
            json!({"type":"image","source":{"type":"base64","media_type":a.mime,"data":a.data}}),
        );
    }
    json!(parts)
}
#[test]
fn image_content_block() {
    let message = crate::models::ProviderMessage {
        role: crate::models::ProviderRole::User,
        content: "test".into(),
        attachments: vec![crate::models::Attachment {
            text: None,
            name: "x".into(),
            mime: "image/png".into(),
            data: "AA==".into(),
        }],
    };
    assert!(parts(&message)[1]["source"].is_object());
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        now_iso, GenerationParams, ProviderMessage, ProviderRole, ReasoningConfig,
    };

    fn config(max_tokens: Option<u32>, reasoning: ReasoningConfig) -> ProviderConfig {
        let now = now_iso();
        ProviderConfig {
            id: "anthropic".into(),
            name: "Anthropic".into(),
            description: String::new(),
            format: ProviderFormat::AnthropicMessages,
            base_url: "https://api.anthropic.com".into(),
            models: vec!["claude-test".into()],
            requires_api_key: true,
            builtin: true,
            has_api_key: true,
            params: GenerationParams {
                max_tokens,
                temperature: Some(0.3),
                top_p: Some(0.8),
                streaming: true,
                ..GenerationParams::default()
            },
            reasoning,
            headers: Default::default(),
            extra_body: None,
            created_at: now.clone(),
            updated_at: now,
        }
    }

    fn request(config: ProviderConfig) -> ProviderRequest {
        ProviderRequest {
            config,
            api_key: None,
            model: "claude-test".into(),
            system: "Be kind.".into(),
            messages: vec![
                ProviderMessage {
                    attachments: vec![],
                    role: ProviderRole::User,
                    content: "Hello".into(),
                },
                ProviderMessage {
                    attachments: vec![],
                    role: ProviderRole::Assistant,
                    content: "Hi".into(),
                },
                ProviderMessage {
                    attachments: vec![],
                    role: ProviderRole::User,
                    content: "Again".into(),
                },
            ],
            stream: true,
        }
    }

    #[test]
    fn normalizes_base_urls() {
        assert_eq!(
            normalize_base_url("https://api.anthropic.com/v1/messages"),
            "https://api.anthropic.com"
        );
        assert_eq!(
            normalize_base_url("https://api.anthropic.com/v1/"),
            "https://api.anthropic.com"
        );
        assert_eq!(
            normalize_base_url("https://proxy.test/anthropic"),
            "https://proxy.test/anthropic"
        );
    }

    #[test]
    fn disabled_thinking_uses_standard_fields() {
        let body = build_body(&request(config(Some(4096), ReasoningConfig::default()))).unwrap();
        assert_eq!(body["max_tokens"], 4096);
        assert_eq!(body["system"], "Be kind.");
        assert!((body["temperature"].as_f64().unwrap() - 0.3).abs() < 1e-6);
        assert!((body["top_p"].as_f64().unwrap() - 0.8).abs() < 1e-6);
        assert!(body.get("thinking").is_none());
        assert_eq!(body["messages"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn enabled_thinking_adds_budget_and_omits_sampling_fields() {
        let reasoning = ReasoningConfig {
            mode: ReasoningMode::Enabled,
            effort: ReasoningEffort::Medium,
            ..ReasoningConfig::default()
        };
        let body = build_body(&request(config(Some(16000), reasoning))).unwrap();
        assert_eq!(body["thinking"]["type"], "enabled");
        assert_eq!(body["thinking"]["budget_tokens"], 8192);
        assert_eq!(body["max_tokens"], 16000);
        assert!(body.get("temperature").is_none());
        assert!(body.get("top_p").is_none());
    }

    #[test]
    fn rejects_budget_not_below_max_tokens() {
        let reasoning = ReasoningConfig {
            mode: ReasoningMode::Enabled,
            effort: ReasoningEffort::High,
            ..ReasoningConfig::default()
        };
        let err = build_body(&request(config(Some(4096), reasoning))).unwrap_err();
        assert!(matches!(err, AppError::Validation(_)));
    }

    #[test]
    fn interprets_thinking_and_text_stream_events() {
        let thinking = SseEvent {
            event: Some("content_block_delta".into()),
            data: json!({"type": "content_block_delta", "delta": {"type": "thinking_delta", "thinking": "hmm"}}).to_string(),
        };
        match interpret_event("anthropic", &thinking).unwrap() {
            StreamStep::Chunks(chunks) => {
                assert_eq!(chunks, vec![StreamChunk::Reasoning("hmm".into())])
            }
            StreamStep::Done => panic!("unexpected done"),
        }
        let text = SseEvent {
            event: Some("content_block_delta".into()),
            data: json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": "Hello"}}).to_string(),
        };
        match interpret_event("anthropic", &text).unwrap() {
            StreamStep::Chunks(chunks) => {
                assert_eq!(chunks, vec![StreamChunk::Text("Hello".into())])
            }
            StreamStep::Done => panic!("unexpected done"),
        }
        let stop = SseEvent {
            event: Some("message_stop".into()),
            data: json!({"type": "message_stop"}).to_string(),
        };
        assert!(matches!(
            interpret_event("anthropic", &stop).unwrap(),
            StreamStep::Done
        ));
    }

    #[test]
    fn interprets_stream_error_events() {
        let event = SseEvent {
            event: Some("error".into()),
            data: json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}).to_string(),
        };
        let payload = interpret_event("anthropic", &event)
            .unwrap_err()
            .to_payload();
        assert_eq!(payload.code, crate::error::ErrorCode::ProviderUnavailable);
        assert!(payload.retryable);
    }
}
