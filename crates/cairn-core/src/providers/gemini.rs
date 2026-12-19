//! Google Gemini adapter (`v1beta/models/{model}:generateContent|streamGenerateContent`).
//!
//! Uses the native API rather than the OpenAI compatibility layer so that
//! `thought` parts, system instructions, and `thinkingConfig` are first-class.

use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{json, Map, Value};
use tokio::sync::mpsc;

use crate::error::{AppError, AppResult, ProviderErrorKind};
use crate::models::{
    ProviderConfig, ProviderFormat, ProviderRole, ReasoningEffort, ReasoningMode, StreamChunk,
};

use super::http::{self, HEADERS_TIMEOUT, MODELS_TIMEOUT, NON_STREAM_TIMEOUT, STREAM_IDLE_TIMEOUT};
use super::sse::{SseEvent, SseParser};
use super::{
    apply_custom_headers, base_headers, clean_key, has_header, normalize_models, Provider,
    ProviderRequest, ProviderStream,
};

pub struct GeminiProvider {
    client: Client,
}

impl GeminiProvider {
    pub fn new(client: Client) -> Self {
        Self { client }
    }
}

/// Canonicalise a Gemini base URL to the API root.
pub fn normalize_base_url(raw: &str) -> String {
    let mut base = raw.trim().trim_end_matches('/').to_string();
    let lower = base.to_ascii_lowercase();
    if let Some(index) = lower.find("/v1beta/models") {
        base.truncate(index);
    }
    for suffix in ["/v1beta", "/v1"] {
        if base.to_ascii_lowercase().ends_with(suffix) {
            base.truncate(base.len() - suffix.len());
            break;
        }
    }
    base.trim_end_matches('/').to_string()
}

fn generate_endpoint(base_url: &str, model: &str, stream: bool) -> String {
    let root = normalize_base_url(base_url);
    let model = model.trim().trim_start_matches("models/");
    if stream {
        format!("{root}/v1beta/models/{model}:streamGenerateContent?alt=sse")
    } else {
        format!("{root}/v1beta/models/{model}:generateContent")
    }
}

fn models_endpoint(base_url: &str) -> String {
    format!(
        "{}/v1beta/models?pageSize=1000",
        normalize_base_url(base_url)
    )
}

/// Thinking budget in tokens for each effort level. `make_body` sends `0` when
/// reasoning is explicitly disabled.
pub fn thinking_budget(effort: ReasoningEffort) -> u32 {
    match effort {
        ReasoningEffort::Low => 2048,
        ReasoningEffort::Medium => 8192,
        ReasoningEffort::High => 24576,
    }
}

pub fn build_body(request: &ProviderRequest) -> Value {
    let mut body = match &request.config.extra_body {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    };

    let contents: Vec<Value> = request
        .messages
        .iter()
        .map(|message| {
            let role = match message.role {
                ProviderRole::User => "user",
                ProviderRole::Assistant => "model",
            };
            json!({ "role": role, "parts": parts(message) })
        })
        .collect();
    body.insert("contents".into(), Value::Array(contents));

    if !request.system.trim().is_empty() {
        body.insert(
            "systemInstruction".into(),
            json!({ "parts": [{ "text": request.system }] }),
        );
    }

    let mut generation = match body.remove("generationConfig") {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    };
    let params = &request.config.params;
    if let Some(max_tokens) = params.max_tokens {
        generation.insert("maxOutputTokens".into(), json!(max_tokens));
    }
    if let Some(temperature) = params.temperature {
        generation.insert("temperature".into(), json!(temperature));
    }
    if let Some(top_p) = params.top_p {
        generation.insert("topP".into(), json!(top_p));
    }
    match request.config.reasoning.mode {
        ReasoningMode::Default => {}
        ReasoningMode::Enabled => {
            generation.insert(
                "thinkingConfig".into(),
                json!({
                    "includeThoughts": true,
                    "thinkingBudget": thinking_budget(request.config.reasoning.effort)
                }),
            );
        }
        ReasoningMode::Disabled => {
            generation.insert(
                "thinkingConfig".into(),
                json!({ "includeThoughts": false, "thinkingBudget": 0 }),
            );
        }
    }
    if !generation.is_empty() {
        body.insert("generationConfig".into(), Value::Object(generation));
    }

    Value::Object(body)
}

#[async_trait]
impl Provider for GeminiProvider {
    async fn chat(&self, request: ProviderRequest) -> AppResult<ProviderStream> {
        let body = build_body(&request);
        let url = generate_endpoint(&request.config.base_url, &request.model, request.stream);
        let provider_id = request.config.id.clone();
        let mut builder = base_headers(self.client.post(&url).json(&body), request.stream);
        if let Some(key) = clean_key(request.api_key.as_deref()) {
            if !has_header(&request.config.headers, "x-goog-api-key") {
                builder = builder.header("x-goog-api-key", key);
            }
        }
        builder = apply_custom_headers(builder, &request.config.headers)?;

        if request.stream {
            let response = http::send_checked(
                builder,
                &provider_id,
                ProviderFormat::Gemini,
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
                ProviderFormat::Gemini,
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
            if !has_header(&config.headers, "x-goog-api-key") {
                builder = builder.header("x-goog-api-key", key);
            }
        }
        builder = apply_custom_headers(builder, &config.headers)?;
        let response =
            http::send_checked(builder, &config.id, ProviderFormat::Gemini, MODELS_TIMEOUT).await?;
        let value = http::read_json_response(response, &config.id, "GET", MODELS_TIMEOUT).await?;
        if value.get("error").is_some_and(|error| !error.is_null()) {
            return Err(http::error_from_value(
                &config.id,
                ProviderFormat::Gemini,
                Some(200),
                None,
                &value,
            ));
        }
        let mut models = Vec::new();
        if let Some(items) = value.get("models").and_then(Value::as_array) {
            for item in items {
                let supported = item
                    .get("supportedGenerationMethods")
                    .and_then(Value::as_array)
                    .map(|methods| {
                        methods
                            .iter()
                            .any(|method| method.as_str() == Some("generateContent"))
                    })
                    .unwrap_or(true);
                if !supported {
                    continue;
                }
                if let Some(name) = item.get("name").and_then(Value::as_str) {
                    models.push(name.trim_start_matches("models/").to_string());
                }
            }
        }
        Ok(normalize_models(models))
    }
}

struct Parts {
    text: String,
    reasoning: String,
}

fn extract_parts(value: &Value) -> Parts {
    let mut parts = Parts {
        text: String::new(),
        reasoning: String::new(),
    };
    let Some(candidates) = value.get("candidates").and_then(Value::as_array) else {
        return parts;
    };
    for candidate in candidates {
        let Some(content_parts) = candidate
            .pointer("/content/parts")
            .and_then(Value::as_array)
        else {
            continue;
        };
        for part in content_parts {
            let Some(text) = part.get("text").and_then(Value::as_str) else {
                continue;
            };
            if part
                .get("thought")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                parts.reasoning.push_str(text);
            } else {
                parts.text.push_str(text);
            }
        }
    }
    parts
}

/// Returns a human-readable block reason when Gemini refused to answer.
fn blocked_reason(value: &Value) -> Option<String> {
    if let Some(candidates) = value.get("candidates").and_then(Value::as_array) {
        for candidate in candidates {
            let reason = candidate.get("finishReason").and_then(Value::as_str);
            if let Some(reason) = reason {
                if matches!(
                    reason,
                    "SAFETY"
                        | "RECITATION"
                        | "BLOCKLIST"
                        | "PROHIBITED_CONTENT"
                        | "SPII"
                        | "IMAGE_SAFETY"
                ) {
                    return Some(reason.replace('_', " ").to_ascii_lowercase());
                }
            }
        }
    }
    let prompt_reason = value
        .pointer("/promptFeedback/blockReason")
        .and_then(Value::as_str);
    prompt_reason.map(|reason| reason.replace('_', " ").to_ascii_lowercase())
}

fn blocked_error(provider_id: &str, reason: &str) -> AppError {
    AppError::provider(
        Some(provider_id.to_string()),
        ProviderErrorKind::Blocked,
        None,
        format!("The response was blocked by Gemini's safety filters ({reason})."),
    )
}

fn chunk_parts(parts: Parts) -> Vec<StreamChunk> {
    let mut chunks = Vec::new();
    if !parts.reasoning.is_empty() {
        chunks.push(StreamChunk::Reasoning(parts.reasoning));
    }
    if !parts.text.is_empty() {
        chunks.push(StreamChunk::Text(parts.text));
    }
    chunks
}

fn counts(value: &Value) -> Option<StreamChunk> {
    let u = value
        .get("usageMetadata")
        .or_else(|| value.pointer("/message/usage"))?;
    let input = u.get("promptTokenCount").and_then(Value::as_u64);
    let output = u.get("candidatesTokenCount").and_then(Value::as_u64);
    (input.is_some() || output.is_some()).then_some(StreamChunk::Usage(input, output))
}
#[test]
fn reads_usage() {
    assert_eq!(
        counts(&json!({"usageMetadata":{"promptTokenCount":11,"candidatesTokenCount":5}})),
        Some(StreamChunk::Usage(Some(11), Some(5)))
    );
}
fn parse_non_stream(provider_id: &str, value: &Value) -> AppResult<ProviderStream> {
    if value.get("error").is_some_and(|error| !error.is_null()) {
        return Err(http::error_from_value(
            provider_id,
            ProviderFormat::Gemini,
            Some(200),
            None,
            value,
        ));
    }
    let mut chunks = chunk_parts(extract_parts(value));
    if chunks.is_empty() {
        if let Some(reason) = blocked_reason(value) {
            return Err(blocked_error(provider_id, &reason));
        }
    }
    chunks.extend(counts(value));
    Ok(ProviderStream::from_chunks(chunks))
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
            ProviderFormat::Gemini,
            None,
            None,
            &value,
        ));
    }
    if let Some(reason) = blocked_reason(&value) {
        return Err(blocked_error(provider_id, &reason));
    }
    let mut chunks = chunk_parts(extract_parts(&value));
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
    let mut parts = vec![json!({"text":message.content})];
    for a in &message.attachments {
        parts.push(json!({"inlineData":{"mimeType":a.mime,"data":a.data}}));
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
    assert!(parts(&message)[1]["inlineData"].is_object());
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{now_iso, GenerationParams, ProviderMessage, ReasoningConfig};

    fn config(reasoning: ReasoningConfig) -> ProviderConfig {
        let now = now_iso();
        ProviderConfig {
            id: "gemini".into(),
            name: "Google Gemini".into(),
            description: String::new(),
            format: ProviderFormat::Gemini,
            base_url: "https://generativelanguage.googleapis.com".into(),
            models: vec!["gemini-test".into()],
            requires_api_key: true,
            builtin: true,
            has_api_key: true,
            params: GenerationParams {
                max_tokens: Some(2048),
                temperature: Some(0.5),
                top_p: None,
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

    fn request(reasoning: ReasoningConfig) -> ProviderRequest {
        ProviderRequest {
            config: config(reasoning),
            api_key: None,
            model: "gemini-test".into(),
            system: "Be brief.".into(),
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
            stream: true,
        }
    }

    #[test]
    fn normalizes_urls_and_endpoints() {
        assert_eq!(
            normalize_base_url(
                "https://generativelanguage.googleapis.com/v1beta/models/gemini:generateContent"
            ),
            "https://generativelanguage.googleapis.com"
        );
        assert_eq!(
            generate_endpoint(
                "https://proxy.test/gemini/v1beta",
                "models/gemini-test",
                true
            ),
            "https://proxy.test/gemini/v1beta/models/gemini-test:streamGenerateContent?alt=sse"
        );
    }

    #[test]
    fn builds_body_and_maps_roles() {
        let body = build_body(&request(ReasoningConfig::default()));
        assert_eq!(body["contents"][0]["role"], "user");
        assert_eq!(body["contents"][1]["role"], "model");
        assert_eq!(body["systemInstruction"]["parts"][0]["text"], "Be brief.");
        assert_eq!(body["generationConfig"]["maxOutputTokens"], 2048);
        assert_eq!(body["generationConfig"]["temperature"], 0.5);
        assert!(body["generationConfig"].get("thinkingConfig").is_none());
    }

    #[test]
    fn enabled_and_disabled_thinking() {
        let enabled = ReasoningConfig {
            mode: ReasoningMode::Enabled,
            effort: ReasoningEffort::High,
            ..ReasoningConfig::default()
        };
        let body = build_body(&request(enabled));
        assert_eq!(
            body["generationConfig"]["thinkingConfig"]["includeThoughts"],
            true
        );
        assert_eq!(
            body["generationConfig"]["thinkingConfig"]["thinkingBudget"],
            24576
        );

        let disabled = ReasoningConfig {
            mode: ReasoningMode::Disabled,
            ..ReasoningConfig::default()
        };
        let body = build_body(&request(disabled));
        assert_eq!(
            body["generationConfig"]["thinkingConfig"]["thinkingBudget"],
            0
        );
        assert_eq!(
            body["generationConfig"]["thinkingConfig"]["includeThoughts"],
            false
        );
    }

    #[test]
    fn extracts_thought_and_answer_parts() {
        let value = json!({
            "candidates": [{
                "content": { "parts": [
                    { "text": "Considering options", "thought": true },
                    { "text": "Here is the answer." }
                ]},
                "finishReason": "STOP"
            }]
        });
        let chunks = chunk_parts(extract_parts(&value));
        assert_eq!(
            chunks,
            vec![
                StreamChunk::Reasoning("Considering options".into()),
                StreamChunk::Text("Here is the answer.".into())
            ]
        );
    }

    #[test]
    fn reports_blocked_responses() {
        let value = json!({
            "promptFeedback": { "blockReason": "SAFETY" }
        });
        assert_eq!(blocked_reason(&value).as_deref(), Some("safety"));
        let err = parse_non_stream("gemini", &value).unwrap_err().to_payload();
        assert_eq!(err.code, crate::error::ErrorCode::ProviderBlocked);
    }
}
