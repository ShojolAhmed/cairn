//! OpenAI Chat Completions adapter.
//!
//! Also powers every OpenAI-compatible gateway (OpenRouter, Ollama's `/v1`
//! endpoint, AgentRouter, local servers, …). Reasoning output is recognised in
//! all common shapes: `reasoning_content`, `reasoning`, and OpenRouter's
//! `reasoning_details`.

use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{json, Map, Value};
use tokio::sync::mpsc;

use crate::error::{AppError, AppResult, ProviderErrorKind};
use crate::models::{
    GenerationParams, MaxTokensField, ProviderConfig, ProviderFormat, ReasoningConfig,
    ReasoningDialect, ReasoningMode, StreamChunk,
};

use super::http::{self, HEADERS_TIMEOUT, MODELS_TIMEOUT, NON_STREAM_TIMEOUT, STREAM_IDLE_TIMEOUT};
use super::sse::{SseEvent, SseParser};
use super::{
    apply_custom_headers, base_headers, clean_key, has_header, normalize_models, Provider,
    ProviderRequest, ProviderStream,
};

pub struct OpenAiProvider {
    client: Client,
}

impl OpenAiProvider {
    pub fn new(client: Client) -> Self {
        Self { client }
    }
}

/// Accept API roots (`…/v1`) as well as pasted full endpoints.
pub fn normalize_base_url(raw: &str) -> String {
    let mut base = raw.trim().trim_end_matches('/').to_string();
    for suffix in ["/chat/completions", "/models"] {
        if base.to_ascii_lowercase().ends_with(suffix) {
            base.truncate(base.len() - suffix.len());
            base = base.trim_end_matches('/').to_string();
        }
    }
    base
}

fn chat_endpoint(base_url: &str) -> String {
    let base = normalize_base_url(base_url);
    format!("{base}/chat/completions")
}

fn models_endpoint(base_url: &str) -> String {
    let base = normalize_base_url(base_url);
    format!("{base}/models")
}

fn max_tokens_field(config: &ProviderConfig, params: &GenerationParams) -> &'static str {
    match params.max_tokens_field {
        MaxTokensField::Auto => {
            if config.id == super::builtin::OPENAI_ID {
                "max_completion_tokens"
            } else {
                "max_tokens"
            }
        }
        MaxTokensField::MaxTokens => "max_tokens",
        MaxTokensField::MaxCompletionTokens => "max_completion_tokens",
    }
}

/// Build the JSON request body. The request is assembled in layers:
/// 1. user-supplied `extra_body` (for gateway-specific switches);
/// 2. first-class settings (model, messages, limits, reasoning), which always
///    win over `extra_body` so the conversation cannot be corrupted by a typo.
pub fn build_body(request: &ProviderRequest) -> Value {
    let mut body = match &request.config.extra_body {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    };

    body.insert("model".into(), json!(request.model));
    if request.stream && matches!(request.config.id.as_str(), "openai" | "openrouter") {
        body.insert("stream_options".into(), json!({"include_usage":true}));
    }
    body.insert("stream".into(), json!(request.stream));

    let mut messages: Vec<Value> = Vec::with_capacity(request.messages.len() + 1);
    if !request.system.trim().is_empty() {
        messages.push(json!({ "role": "system", "content": request.system }));
    }
    for message in &request.messages {
        messages.push(json!({ "role": message.role.as_str(), "content": parts(message) }));
    }
    body.insert("messages".into(), Value::Array(messages));

    let params = &request.config.params;
    if let Some(max_tokens) = params.max_tokens {
        body.insert(
            max_tokens_field(&request.config, params).into(),
            json!(max_tokens),
        );
    }
    if let Some(temperature) = params.temperature {
        body.insert("temperature".into(), json!(temperature));
    }
    if let Some(top_p) = params.top_p {
        body.insert("top_p".into(), json!(top_p));
    }

    apply_reasoning(&mut body, &request.config.reasoning);
    Value::Object(body)
}

fn apply_reasoning(body: &mut Map<String, Value>, reasoning: &ReasoningConfig) {
    if reasoning.mode == ReasoningMode::Default {
        return;
    }
    let disabled = reasoning.mode == ReasoningMode::Disabled;
    match reasoning.dialect {
        ReasoningDialect::Native => {}
        ReasoningDialect::Effort => {
            let effort = if disabled {
                "none"
            } else {
                reasoning.effort.as_str()
            };
            body.insert("reasoning_effort".into(), json!(effort));
        }
        ReasoningDialect::OpenRouter => {
            let value = if disabled {
                json!({ "enabled": false })
            } else {
                json!({ "effort": reasoning.effort.as_str() })
            };
            body.insert("reasoning".into(), value);
        }
    }
}

#[async_trait]
impl Provider for OpenAiProvider {
    async fn chat(&self, request: ProviderRequest) -> AppResult<ProviderStream> {
        let body = build_body(&request);
        let url = chat_endpoint(&request.config.base_url);
        let provider_id = request.config.id.clone();
        let mut builder = base_headers(self.client.post(&url).json(&body), request.stream);
        if let Some(key) = clean_key(request.api_key.as_deref()) {
            if !has_header(&request.config.headers, "authorization") {
                builder = builder.bearer_auth(key);
            }
        }
        builder = apply_custom_headers(builder, &request.config.headers)?;

        if request.stream {
            let response = http::send_checked(
                builder,
                &provider_id,
                ProviderFormat::OpenAiChat,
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
                ProviderFormat::OpenAiChat,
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
        let mut builder = base_headers(self.client.get(&url), false);
        if let Some(key) = clean_key(api_key) {
            if !has_header(&config.headers, "authorization") {
                builder = builder.bearer_auth(key);
            }
        }
        builder = apply_custom_headers(builder, &config.headers)?;
        let response = http::send_checked(
            builder,
            &config.id,
            ProviderFormat::OpenAiChat,
            MODELS_TIMEOUT,
        )
        .await?;
        let value = http::read_json_response(response, &config.id, "GET", MODELS_TIMEOUT).await?;
        if value.get("error").is_some_and(|error| !error.is_null()) {
            return Err(http::error_from_value(
                &config.id,
                ProviderFormat::OpenAiChat,
                Some(200),
                None,
                &value,
            ));
        }

        let mut models = Vec::new();
        if let Some(items) = value.get("data").and_then(Value::as_array) {
            for item in items {
                if let Some(id) = item
                    .get("id")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("name").and_then(Value::as_str))
                {
                    models.push(id.to_string());
                }
            }
        } else if let Some(items) = value.get("models").and_then(Value::as_array) {
            // Ollama native `/api/tags` shape (and some gateways).
            for item in items {
                if let Some(id) = item
                    .get("name")
                    .and_then(Value::as_str)
                    .or_else(|| item.get("id").and_then(Value::as_str))
                    .or_else(|| item.get("model").and_then(Value::as_str))
                {
                    models.push(id.to_string());
                }
            }
        }
        Ok(normalize_models(models))
    }
}

fn counts(value: &Value) -> Option<StreamChunk> {
    let u = value
        .get("usage")
        .or_else(|| value.pointer("/message/usage"))?;
    let input = u.get("prompt_tokens").and_then(Value::as_u64);
    let output = u.get("completion_tokens").and_then(Value::as_u64);
    (input.is_some() || output.is_some()).then_some(StreamChunk::Usage(input, output))
}
#[test]
fn reads_usage() {
    assert_eq!(
        counts(&json!({"usage":{"prompt_tokens":11,"completion_tokens":5}})),
        Some(StreamChunk::Usage(Some(11), Some(5)))
    );
}
fn parse_non_stream(provider_id: &str, value: &Value) -> AppResult<ProviderStream> {
    if value.get("error").is_some_and(|error| !error.is_null()) {
        return Err(http::error_from_value(
            provider_id,
            ProviderFormat::OpenAiChat,
            Some(200),
            None,
            value,
        ));
    }
    let Some(choice) = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
    else {
        return Err(AppError::provider(
            Some(provider_id.to_string()),
            ProviderErrorKind::Response,
            None,
            "The provider returned a response without any choices.",
        ));
    };
    let message = choice.get("message").unwrap_or(&Value::Null);
    let mut chunks = Vec::new();
    if let Some(reasoning) = reasoning_from(message) {
        chunks.push(StreamChunk::Reasoning(reasoning));
    }
    if let Some(text) = content_from(message.get("content")) {
        chunks.push(StreamChunk::Text(text));
    }
    chunks.extend(counts(value));
    Ok(ProviderStream::from_chunks(chunks))
}

fn content_from(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Array(parts) => {
            let mut out = String::new();
            for part in parts {
                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    out.push_str(text);
                } else if let Some(text) = part.get("content").and_then(Value::as_str) {
                    out.push_str(text);
                }
            }
            (!out.is_empty()).then_some(out)
        }
        _ => None,
    }
}

fn reasoning_from(delta: &Value) -> Option<String> {
    // Priority order avoids duplicating the same text when a gateway exposes
    // both `reasoning_content` and `reasoning`.
    if let Some(value) = delta.get("reasoning_content") {
        if let Some(text) = reasoning_value_to_string(value) {
            return Some(text);
        }
    }
    if let Some(value) = delta.get("reasoning") {
        if let Some(text) = reasoning_value_to_string(value) {
            return Some(text);
        }
    }
    if let Some(details) = delta.get("reasoning_details").and_then(Value::as_array) {
        let mut out = String::new();
        for detail in details {
            if let Some(text) = detail.get("text").and_then(Value::as_str) {
                out.push_str(text);
            } else if let Some(text) = detail.get("summary").and_then(Value::as_str) {
                out.push_str(text);
            }
        }
        if !out.is_empty() {
            return Some(out);
        }
    }
    None
}

fn reasoning_value_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Object(map) => map
            .get("content")
            .or_else(|| map.get("text"))
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string),
        _ => None,
    }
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
    if data == "[DONE]" {
        return Ok(StreamStep::Done);
    }
    let value: Value = serde_json::from_str(data).map_err(|_| {
        AppError::provider(
            Some(provider_id.to_string()),
            ProviderErrorKind::Stream,
            None,
            "The provider sent a malformed streaming chunk.",
        )
    })?;
    if value.get("error").is_some_and(|error| !error.is_null()) {
        return Err(http::error_from_value(
            provider_id,
            ProviderFormat::OpenAiChat,
            None,
            None,
            &value,
        ));
    }
    let Some(choice) = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
    else {
        return Ok(StreamStep::Chunks(counts(&value).into_iter().collect()));
    };
    let delta = choice.get("delta").unwrap_or(&Value::Null);
    let mut chunks = Vec::new();
    if let Some(reasoning) = reasoning_from(delta) {
        chunks.push(StreamChunk::Reasoning(reasoning));
    }
    if let Some(text) = content_from(delta.get("content")) {
        chunks.push(StreamChunk::Text(text));
    }
    chunks.extend(counts(&value));
    Ok(StreamStep::Chunks(chunks))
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
        parts.push(json!({"type":"image_url","image_url":{"url":format!("data:{};base64,{}",a.mime,a.data)}}));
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
    assert!(parts(&message)[1]["image_url"].is_object());
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{now_iso, ProviderMessage, ProviderRole, ReasoningEffort};
    use std::collections::BTreeMap;

    fn config(extra_body: Option<Value>) -> ProviderConfig {
        let now = now_iso();
        ProviderConfig {
            id: "custom".into(),
            name: "Custom".into(),
            description: String::new(),
            format: ProviderFormat::OpenAiChat,
            base_url: "https://gateway.test/v1".into(),
            models: vec!["model-x".into()],
            requires_api_key: false,
            builtin: false,
            has_api_key: false,
            params: GenerationParams {
                max_tokens: Some(1024),
                temperature: Some(0.4),
                top_p: Some(0.9),
                streaming: true,
                max_tokens_field: MaxTokensField::Auto,
            },
            reasoning: ReasoningConfig {
                mode: ReasoningMode::Disabled,
                effort: ReasoningEffort::High,
                dialect: ReasoningDialect::Effort,
            },
            headers: BTreeMap::new(),
            extra_body,
            created_at: now.clone(),
            updated_at: now,
        }
    }

    fn request(config: ProviderConfig, stream: bool) -> ProviderRequest {
        ProviderRequest {
            config,
            api_key: None,
            model: "model-x".into(),
            system: "Be concise.".into(),
            messages: vec![
                ProviderMessage {
                    attachments: vec![],
                    role: ProviderRole::User,
                    content: "Hi".into(),
                },
                ProviderMessage {
                    attachments: vec![],
                    role: ProviderRole::Assistant,
                    content: "Hello".into(),
                },
                ProviderMessage {
                    attachments: vec![],
                    role: ProviderRole::User,
                    content: "Again".into(),
                },
            ],
            stream,
        }
    }

    #[test]
    fn normalizes_pasted_endpoints() {
        assert_eq!(
            normalize_base_url("https://api.openai.com/v1/chat/completions/"),
            "https://api.openai.com/v1"
        );
        assert_eq!(
            normalize_base_url("https://gateway.test/v1/models"),
            "https://gateway.test/v1"
        );
        assert_eq!(
            normalize_base_url(" https://gateway.test/v1 "),
            "https://gateway.test/v1"
        );
    }

    #[test]
    fn builds_body_with_extra_fields_limits_and_disabled_reasoning() {
        let cfg = config(Some(
            json!({ "enable_thinking": false, "model": "should-not-win" }),
        ));
        let body = build_body(&request(cfg, true));
        assert_eq!(body["model"], "model-x");
        assert_eq!(body["stream"], true);
        assert_eq!(body["max_tokens"], 1024);
        assert!((body["temperature"].as_f64().unwrap() - 0.4).abs() < 1e-6);
        assert!((body["top_p"].as_f64().unwrap() - 0.9).abs() < 1e-6);
        assert_eq!(body["enable_thinking"], false);
        assert_eq!(body["reasoning_effort"], "none");
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn openai_builtin_uses_max_completion_tokens_automatically() {
        let mut cfg = config(None);
        cfg.id = "openai".into();
        cfg.builtin = true;
        let body = build_body(&request(cfg, false));
        assert_eq!(body["max_completion_tokens"], 1024);
        assert!(body.get("max_tokens").is_none());
        assert_eq!(body["stream"], false);
    }

    #[test]
    fn openrouter_dialect_and_enabled_effort() {
        let mut cfg = config(None);
        cfg.reasoning = ReasoningConfig {
            mode: ReasoningMode::Enabled,
            effort: ReasoningEffort::Low,
            dialect: ReasoningDialect::OpenRouter,
        };
        let body = build_body(&request(cfg, true));
        assert_eq!(body["reasoning"]["effort"], "low");
    }

    #[test]
    fn interprets_reasoning_and_text_deltas() {
        let event = SseEvent {
            event: None,
            data: json!({
                "choices": [{
                    "delta": {
                        "reasoning_content": "Let me think",
                        "content": "The answer"
                    }
                }]
            })
            .to_string(),
        };
        let step = interpret_event("p", &event).unwrap();
        match step {
            StreamStep::Chunks(chunks) => assert_eq!(
                chunks,
                vec![
                    StreamChunk::Reasoning("Let me think".into()),
                    StreamChunk::Text("The answer".into())
                ]
            ),
            StreamStep::Done => panic!("expected chunks"),
        }

        let done = interpret_event(
            "p",
            &SseEvent {
                event: None,
                data: "[DONE]".into(),
            },
        )
        .unwrap();
        assert!(matches!(done, StreamStep::Done));
    }

    #[test]
    fn interprets_openrouter_reasoning_field_and_errors() {
        let event = SseEvent {
            event: None,
            data: json!({ "choices": [{ "delta": { "reasoning": "step", "content": null } }] })
                .to_string(),
        };
        match interpret_event("p", &event).unwrap() {
            StreamStep::Chunks(chunks) => {
                assert_eq!(chunks, vec![StreamChunk::Reasoning("step".into())])
            }
            StreamStep::Done => panic!("unexpected done"),
        }

        let error_event = SseEvent {
            event: None,
            data: json!({ "error": { "message": "Rate limit reached" } }).to_string(),
        };
        let err = interpret_event("p", &error_event).unwrap_err().to_payload();
        assert_eq!(err.code, crate::error::ErrorCode::ProviderRateLimit);
        assert!(err.retryable);
    }

    #[test]
    fn parses_non_stream_response_with_reasoning() {
        let value = json!({
            "choices": [{
                "message": {
                    "role": "assistant",
                    "reasoning_content": "Thinking…",
                    "content": "Final"
                }
            }]
        });
        let mut stream = parse_non_stream("p", &value).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let chunks: Vec<_> = rt.block_on(async {
            let mut out = Vec::new();
            while let Some(item) = stream.recv().await {
                out.push(item.unwrap());
            }
            out
        });
        assert_eq!(
            chunks,
            vec![
                StreamChunk::Reasoning("Thinking…".into()),
                StreamChunk::Text("Final".into())
            ]
        );
    }
}
