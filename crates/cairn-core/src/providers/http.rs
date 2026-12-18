//! Shared HTTP plumbing: timeouts, error-body parsing, classification,
//! message sanitisation, and the redacted technical diagnostics that power
//! the expandable "Technical details" view in the UI.

use std::time::Duration;

use reqwest::header::{HeaderMap, CONTENT_TYPE};
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde_json::Value;

use crate::error::{AppError, AppResult, ErrorDiagnostics, ProviderErrorKind};
use crate::models::ProviderFormat;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Time allowed for a request's response headers to arrive.
pub const HEADERS_TIMEOUT: Duration = Duration::from_secs(60);
/// Non-streaming requests also include reading the body.
pub const NON_STREAM_TIMEOUT: Duration = Duration::from_secs(120);
pub const MODELS_TIMEOUT: Duration = Duration::from_secs(30);
/// Maximum silence between two chunks of a streaming response.
pub const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(90);

const MAX_ERROR_BODY_BYTES: usize = 64 * 1024;
const MAX_DETAIL_CHARS: usize = 480;
/// Longest provider response excerpt kept for the Technical details panel.
const MAX_DIAGNOSTIC_BODY_CHARS: usize = 2000;
const MAX_DIAGNOSTIC_FIELD_CHARS: usize = 160;
const MAX_TRANSPORT_DETAIL_CHARS: usize = 400;

pub fn build_client() -> AppResult<Client> {
    Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .user_agent(concat!("Cairn/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| AppError::Internal(format!("cannot build HTTP client: {e}")))
}

pub fn provider_label(provider_id: &str) -> String {
    if provider_id.is_empty() {
        "The provider".to_string()
    } else {
        format!("Provider '{provider_id}'")
    }
}

/// Method and normalised URL of a request, captured before it is consumed so
/// failures can point at the exact endpoint that was called.
fn request_target(request: &RequestBuilder) -> (Option<String>, Option<String>) {
    request
        .try_clone()
        .and_then(|builder| builder.build().ok())
        .map(|built| {
            (
                Some(built.method().as_str().to_string()),
                Some(sanitize_endpoint(built.url().as_str())),
            )
        })
        .unwrap_or((None, None))
}

/// Send a request and require a 2xx response. Error responses are read (with a
/// cap) and converted into normalised, user-safe provider errors carrying
/// redacted wire diagnostics. Transport failures keep the endpoint and the
/// underlying reqwest cause.
pub async fn send_checked(
    request: RequestBuilder,
    provider_id: &str,
    format: ProviderFormat,
    timeout: Duration,
) -> AppResult<Response> {
    let (method, endpoint) = request_target(&request);
    let base = ErrorDiagnostics {
        method: method.clone(),
        endpoint: endpoint.clone(),
        ..Default::default()
    };

    let response = match tokio::time::timeout(timeout, request.send()).await {
        Err(_) => {
            return Err(AppError::timeout(format!(
                "{} did not respond within {} seconds. Check your connection and try again.",
                provider_label(provider_id),
                timeout.as_secs()
            ))
            .with_diagnostics(Some(base)));
        }
        Ok(Err(error)) => return Err(transport_error_with(error, base)),
        Ok(Ok(response)) => response,
    };

    if response.status().is_success() {
        return Ok(response);
    }

    let status = response.status();
    let retry_after = parse_retry_after(response.headers());
    let diagnostics = response_diagnostics(&response, method.as_deref(), endpoint.as_deref());
    let body = read_body_limited(response).await;
    let diagnostics = ErrorDiagnostics {
        response_body: response_excerpt(&body),
        ..diagnostics
    };
    Err(error_from_response(
        provider_id,
        format,
        status,
        retry_after,
        &body,
        Some(diagnostics),
    ))
}

/// Read and decode a JSON response body, enforcing a total timeout and
/// returning a friendly error when the body is not valid JSON. The non-JSON
/// body itself is kept (redacted, truncated) in the diagnostics so users can
/// see when a base URL returned an HTML page or plain-text error instead.
pub async fn read_json_response(
    response: Response,
    provider_id: &str,
    method: &str,
    timeout: Duration,
) -> AppResult<Value> {
    let diagnostics = response_diagnostics(&response, Some(method), None);
    let text = match tokio::time::timeout(timeout, response.text()).await {
        Err(_) => {
            return Err(AppError::timeout(format!(
                "{} stopped responding while sending its reply. Try again.",
                provider_label(provider_id)
            ))
            .with_diagnostics(Some(diagnostics)));
        }
        Ok(Err(error)) => return Err(transport_error_with(error, diagnostics)),
        Ok(Ok(text)) => text,
    };
    serde_json::from_str::<Value>(&text).map_err(|_| {
        let diagnostics = ErrorDiagnostics {
            response_body: response_excerpt(&text),
            ..diagnostics
        };
        AppError::provider(
            Some(provider_id.to_string()),
            ProviderErrorKind::Response,
            None,
            "The provider returned a response that was not valid JSON.",
        )
        .with_diagnostics(Some(diagnostics))
    })
}

pub fn transport_error(error: reqwest::Error) -> AppError {
    transport_error_with(error, ErrorDiagnostics::default())
}

fn transport_error_with(error: reqwest::Error, mut diagnostics: ErrorDiagnostics) -> AppError {
    diagnostics.transport_error = Some(describe_transport_error(&error));
    let translated = if error.is_timeout() {
        AppError::timeout("The request timed out. Check your connection and try again.")
    } else if error.is_connect() {
        AppError::network(
            "Could not connect to the provider. Check your internet connection and base URL.",
        )
    } else if error.is_body() || error.is_decode() {
        AppError::network("The connection was interrupted while reading the response.")
    } else {
        AppError::network("The request could not be completed.")
    };
    translated.with_diagnostics(Some(diagnostics))
}

pub fn stream_interrupted() -> AppError {
    AppError::provider(
        None,
        ProviderErrorKind::Stream,
        None,
        "The response stream was interrupted before it finished. Retry to continue.",
    )
}

/// Snapshot of the response headers/URL used to enrich errors raised while
/// reading a stream, after the initial `send_checked` call succeeded.
pub fn response_diagnostics(
    response: &Response,
    method: Option<&str>,
    fallback_endpoint: Option<&str>,
) -> ErrorDiagnostics {
    let status = response.status();
    let headers = response.headers();
    let endpoint = sanitize_endpoint(response.url().as_str());
    ErrorDiagnostics {
        method: method.map(str::to_string),
        endpoint: if endpoint.is_empty() {
            fallback_endpoint.map(str::to_string)
        } else {
            Some(endpoint)
        },
        status_text: Some(status_label(status)),
        request_id: request_id(headers),
        content_type: header_value(headers, CONTENT_TYPE.as_str()),
        ..Default::default()
    }
}

/// Merge context about the HTTP exchange into an error raised mid-stream
/// (for example an SSE error frame) without discarding its response excerpt.
pub fn attach_response_context(error: AppError, context: &ErrorDiagnostics) -> AppError {
    if error.diagnostics().is_none() && context.is_empty() {
        return error;
    }
    let mut merged = error.diagnostics().cloned().unwrap_or_default();
    if merged.method.is_none() {
        merged.method = context.method.clone();
    }
    if merged.endpoint.is_none() {
        merged.endpoint = context.endpoint.clone();
    }
    if merged.status_text.is_none() {
        merged.status_text = context.status_text.clone();
    }
    if merged.request_id.is_none() {
        merged.request_id = context.request_id.clone();
    }
    if merged.content_type.is_none() {
        merged.content_type = context.content_type.clone();
    }
    error.with_diagnostics(Some(merged))
}

async fn read_body_limited(mut response: Response) -> String {
    let mut bytes = Vec::new();
    let read = async {
        while let Ok(Some(chunk)) = response.chunk().await {
            let remaining = MAX_ERROR_BODY_BYTES.saturating_sub(bytes.len());
            if remaining == 0 {
                break;
            }
            let take = chunk.len().min(remaining);
            bytes.extend_from_slice(&chunk[..take]);
            if bytes.len() >= MAX_ERROR_BODY_BYTES {
                break;
            }
        }
    };
    let _ = tokio::time::timeout(Duration::from_secs(10), read).await;
    String::from_utf8_lossy(&bytes).into_owned()
}

pub fn parse_retry_after(headers: &HeaderMap) -> Option<u64> {
    headers
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
}

/// Convert a non-2xx HTTP response into a normalised error. When `diagnostics`
/// is supplied its response excerpt is filled from `body`.
pub fn error_from_response(
    provider_id: &str,
    format: ProviderFormat,
    status: StatusCode,
    retry_after: Option<u64>,
    body: &str,
    diagnostics: Option<ErrorDiagnostics>,
) -> AppError {
    let parsed = serde_json::from_str::<Value>(body).ok();
    let detail = parsed
        .as_ref()
        .and_then(|value| extract_error_detail(format, value))
        .or_else(|| plain_text_detail(body));
    let haystack = parsed
        .as_ref()
        .map(|value| value.to_string())
        .unwrap_or_else(|| body.to_string());
    let kind = classify_error(Some(status.as_u16()), &haystack);
    let message = friendly_message(kind, detail.as_deref(), Some(status.as_u16()));
    let diagnostics = diagnostics.map(|base| ErrorDiagnostics {
        response_body: base.response_body.or_else(|| response_excerpt(body)),
        ..base
    });
    AppError::provider_with_retry(
        Some(provider_id.to_string()),
        kind,
        Some(status.as_u16()),
        message,
        retry_after,
    )
    .with_diagnostics(diagnostics)
}

/// Convert an error embedded in a JSON response body or stream event. The
/// offending JSON is attached as a redacted response excerpt.
pub fn error_from_value(
    provider_id: &str,
    format: ProviderFormat,
    status: Option<u16>,
    retry_after: Option<u64>,
    value: &Value,
) -> AppError {
    let detail = extract_error_detail(format, value);
    let haystack = value.to_string();
    let kind = classify_error(status, &haystack);
    let message = friendly_message(kind, detail.as_deref(), status);
    let diagnostics = ErrorDiagnostics {
        status_text: status.map(status_label_code),
        response_body: response_excerpt(&haystack),
        ..Default::default()
    };
    AppError::provider_with_retry(
        Some(provider_id.to_string()),
        kind,
        status,
        message,
        retry_after,
    )
    .with_diagnostics(Some(diagnostics))
}

fn status_label(status: StatusCode) -> String {
    match status.canonical_reason() {
        Some(reason) => format!("{} {reason}", status.as_u16()),
        None => status.as_u16().to_string(),
    }
}

fn status_label_code(code: u16) -> String {
    match StatusCode::from_u16(code)
        .ok()
        .and_then(|status| status.canonical_reason())
    {
        Some(reason) => format!("{code} {reason}"),
        None => code.to_string(),
    }
}

fn request_id(headers: &HeaderMap) -> Option<String> {
    const CANDIDATES: [&str; 5] = [
        "x-request-id",
        "request-id",
        "x-amzn-requestid",
        "cf-ray",
        "x-vercel-id",
    ];
    CANDIDATES
        .iter()
        .find_map(|name| header_value(headers, name).filter(|value| !value.is_empty()))
}

fn header_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| clip(value, MAX_DIAGNOSTIC_FIELD_CHARS))
}

/// Remove query credentials, userinfo, and fragments from an endpoint URL so
/// it can be shown safely in diagnostics.
pub fn sanitize_endpoint(raw: &str) -> String {
    let Ok(mut url) = url::Url::parse(raw) else {
        return redact_secrets(raw);
    };
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_fragment(None);
    if url.query().is_some() {
        const SENSITIVE: [&str; 7] = [
            "key",
            "token",
            "secret",
            "auth",
            "password",
            "signature",
            "credential",
        ];
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .map(|(name, value)| {
                let lower = name.to_ascii_lowercase();
                if SENSITIVE.iter().any(|needle| lower.contains(needle)) {
                    (name.into_owned(), "redacted".to_string())
                } else {
                    (name.into_owned(), value.into_owned())
                }
            })
            .collect();
        url.query_pairs_mut().clear().extend_pairs(pairs);
    }
    url.to_string()
}

/// Underlying transport cause (DNS, TLS, connection reset, …) reduced to one
/// redacted, length-limited line.
fn describe_transport_error(error: &reqwest::Error) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut push = |text: String| {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        if parts.iter().any(|existing| existing.contains(&text)) {
            return;
        }
        parts.push(text);
    };
    push(error.to_string());
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        push(cause.to_string());
        source = cause.source();
    }
    let joined = parts.join(" — ");
    clip(&redact_secrets(&joined), MAX_TRANSPORT_DETAIL_CHARS)
}

/// Pretty-print JSON bodies, redact credential-like tokens, strip stray
/// control characters, and truncate to a readable excerpt.
pub fn response_excerpt(body: &str) -> Option<String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return None;
    }
    let formatted = match serde_json::from_str::<Value>(trimmed) {
        Ok(value) => {
            serde_json::to_string_pretty(&value).unwrap_or_else(|_| clean_controls(trimmed))
        }
        Err(_) => clean_controls(trimmed),
    };
    let redacted = redact_secrets(&formatted);
    Some(clip(&redacted, MAX_DIAGNOSTIC_BODY_CHARS))
}

fn clean_controls(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
        .collect()
}

fn clip(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let mut out: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

/// Find a human-readable provider error message in a JSON body.
pub fn extract_error_detail(format: ProviderFormat, value: &Value) -> Option<String> {
    let candidates: Vec<Option<&str>> = match format {
        ProviderFormat::OpenAiChat => vec![
            value.pointer("/error/message").and_then(Value::as_str),
            value.get("error").and_then(Value::as_str),
            value.get("message").and_then(Value::as_str),
            value.get("detail").and_then(Value::as_str),
            value.pointer("/error/details").and_then(Value::as_str),
        ],
        ProviderFormat::AnthropicMessages => vec![
            value.pointer("/error/message").and_then(Value::as_str),
            value.get("message").and_then(Value::as_str),
            value.get("error").and_then(Value::as_str),
        ],
        ProviderFormat::Gemini => vec![
            value.pointer("/error/message").and_then(Value::as_str),
            value.get("message").and_then(Value::as_str),
            value.get("error").and_then(Value::as_str),
        ],
    };
    candidates
        .into_iter()
        .flatten()
        .find(|text| !text.trim().is_empty())
        .map(sanitise_detail)
}

pub fn classify_error(status: Option<u16>, haystack: &str) -> ProviderErrorKind {
    let lower = haystack.to_ascii_lowercase();
    let has = |patterns: &[&str]| patterns.iter().any(|pattern| lower.contains(pattern));

    if status == Some(401) || status == Some(403) {
        return ProviderErrorKind::Auth;
    }

    let rate_limited = has(&[
        "rate limit",
        "rate_limit",
        "too many requests",
        "quota exceeded",
        "tokens per minute",
        "requests per minute",
    ]);
    if status == Some(429) || rate_limited {
        return ProviderErrorKind::RateLimit;
    }

    let context = has(&[
        "context length",
        "context_length_exceeded",
        "maximum context",
        "max context",
        "too many tokens",
        "prompt is too long",
        "input is too long",
        "exceeds the maximum",
        "exceeded the maximum",
        "reduce the length",
        "context window",
        "token limit",
        "request too large",
        "maximum number of tokens",
    ]);
    if context || status == Some(413) {
        return ProviderErrorKind::ContextLength;
    }

    if has(&[
        "overloaded",
        "temporarily unavailable",
        "service unavailable",
        "server had an error",
        "internal server error",
    ]) || status.is_some_and(|code| code >= 500)
    {
        return ProviderErrorKind::Unavailable;
    }

    if has(&[
        "content policy",
        "safety filter",
        "safety settings",
        "blocked by",
        "prohibited_content",
        "content_filter",
        "refused",
    ]) {
        return ProviderErrorKind::Blocked;
    }

    if status == Some(404)
        || has(&[
            "model not found",
            "model_not_found",
            "not a valid model",
            "unknown model",
            "does not exist",
            "no such model",
            "invalid model",
        ])
    {
        return ProviderErrorKind::ModelNotFound;
    }

    if has(&[
        "invalid api key",
        "incorrect api key",
        "invalid_api_key",
        "authentication_error",
        "authentication failed",
        "unauthorized",
        "invalid x-api-key",
    ]) {
        return ProviderErrorKind::Auth;
    }

    if status.is_none() {
        return ProviderErrorKind::Stream;
    }
    if status == Some(408) {
        return ProviderErrorKind::Unavailable;
    }
    ProviderErrorKind::InvalidRequest
}

fn friendly_message(kind: ProviderErrorKind, detail: Option<&str>, status: Option<u16>) -> String {
    let detail = detail.map(redact_secrets);
    let detail = detail.as_deref().filter(|text| !text.is_empty());

    match kind {
        ProviderErrorKind::Auth => {
            "Authentication failed. Check your API key in provider settings and try again.".into()
        }
        ProviderErrorKind::RateLimit => match detail {
            Some(text) => format!("Rate limit reached. {text}"),
            None => "Rate limit reached. Wait a moment and try again.".into(),
        },
        ProviderErrorKind::ContextLength => {
            let mut message = String::from(
                "This conversation is too long for the selected model. Start a new chat, edit an earlier message, or choose a model with a larger context window.",
            );
            if let Some(text) = detail {
                message.push_str(&format!(" ({text})"));
            }
            message
        }
        ProviderErrorKind::ModelNotFound => match detail {
            Some(text) => format!(
                "The selected model or endpoint was not found. Check the model ID and base URL in provider settings. ({text})"
            ),
            None => "The selected model or endpoint was not found. Check the model ID and base URL in provider settings.".into(),
        },
        ProviderErrorKind::InvalidRequest => match detail {
            Some(text) => format!("The provider rejected the request. {text}"),
            None => match status {
                Some(code) => format!("The provider rejected the request (HTTP {code})."),
                None => "The provider rejected the request. Check the model settings and try again.".into(),
            },
        },
        ProviderErrorKind::Unavailable => match detail {
            Some(text) => format!("The provider is temporarily unavailable. Try again shortly. ({text})"),
            None => "The provider is temporarily unavailable. Try again shortly.".into(),
        },
        ProviderErrorKind::Blocked => match detail {
            Some(text) => format!("The response was blocked by the provider's safety filters. ({text})"),
            None => "The response was blocked by the provider's safety filters.".into(),
        },
        ProviderErrorKind::Stream => match detail {
            Some(text) => format!("The response stream ended unexpectedly. ({text})"),
            None => "The response stream was interrupted before it finished. Retry to continue.".into(),
        },
        ProviderErrorKind::Response => match detail {
            Some(text) => format!("The provider returned an unexpected response. ({text})"),
            None => "The provider returned an unexpected response.".into(),
        },
    }
}

fn plain_text_detail(body: &str) -> Option<String> {
    let trimmed = body.trim();
    if trimmed.is_empty() || trimmed.starts_with('<') || trimmed.starts_with('{') {
        return None;
    }
    Some(sanitise_detail(trimmed))
}

fn sanitise_detail(raw: &str) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let mut out: String = chars.by_ref().take(MAX_DETAIL_CHARS).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

/// Remove common credential-looking tokens from provider messages before they
/// are shown to the user or written to logs. Whitespace (including the line
/// breaks of a pretty-printed JSON excerpt) is preserved exactly.
pub fn redact_secrets(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut token = String::new();
    for ch in input.chars() {
        if ch.is_whitespace() {
            if !token.is_empty() {
                out.push_str(&redact_token(&token));
                token.clear();
            }
            out.push(ch);
        } else {
            token.push(ch);
        }
    }
    if !token.is_empty() {
        out.push_str(&redact_token(&token));
    }
    out
}

fn redact_token(token: &str) -> String {
    let lower = token.to_ascii_lowercase();
    let credential_like = (lower.contains("sk-") && token.len() >= 12)
        || (lower.contains("gsk_") && token.len() >= 12)
        || (lower.contains("aiza") && token.len() >= 16)
        || (lower.starts_with("bearer") && token.len() > 7 && lower != "bearer")
        || lower.contains("api_key=")
        || lower.contains("apikey=")
        || lower.contains("key=");
    if credential_like {
        "[redacted]".to_string()
    } else {
        token.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_common_http_failures() {
        assert_eq!(
            classify_error(
                Some(401),
                "{\"error\":{\"message\":\"Incorrect API key provided\"}}"
            ),
            ProviderErrorKind::Auth
        );
        assert_eq!(
            classify_error(
                Some(429),
                "{\"error\":{\"message\":\"Rate limit reached\"}}"
            ),
            ProviderErrorKind::RateLimit
        );
        assert_eq!(
            classify_error(
                Some(400),
                "{\"error\":{\"code\":\"context_length_exceeded\",\"message\":\"This model's maximum context length is 8192 tokens\"}}"
            ),
            ProviderErrorKind::ContextLength
        );
        assert_eq!(
            classify_error(
                Some(404),
                "{\"error\":{\"message\":\"The model `x` does not exist\"}}"
            ),
            ProviderErrorKind::ModelNotFound
        );
        assert_eq!(
            classify_error(Some(529), "{\"error\":{\"type\":\"overloaded_error\"}}"),
            ProviderErrorKind::Unavailable
        );
        assert_eq!(
            classify_error(
                Some(400),
                "{\"error\":{\"message\":\"temperature must be between 0 and 2\"}}"
            ),
            ProviderErrorKind::InvalidRequest
        );
    }

    #[test]
    fn extracts_provider_specific_messages() {
        let openai = serde_json::json!({"error": {"message": "Bad temperature", "type": "invalid_request_error"}});
        assert_eq!(
            extract_error_detail(ProviderFormat::OpenAiChat, &openai).as_deref(),
            Some("Bad temperature")
        );
        let anthropic = serde_json::json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}});
        assert_eq!(
            extract_error_detail(ProviderFormat::AnthropicMessages, &anthropic).as_deref(),
            Some("Overloaded")
        );
        let gemini = serde_json::json!({"error": {"code": 400, "message": "API key not valid", "status": "INVALID_ARGUMENT"}});
        assert_eq!(
            extract_error_detail(ProviderFormat::Gemini, &gemini).as_deref(),
            Some("API key not valid")
        );
    }

    #[test]
    fn auth_errors_never_echo_provider_details() {
        let err = error_from_response(
            "custom",
            ProviderFormat::OpenAiChat,
            StatusCode::UNAUTHORIZED,
            None,
            "{\"error\":{\"message\":\"Incorrect API key provided: sk-secretvalue123456\"}}",
            None,
        );
        let payload = err.to_payload();
        assert_eq!(payload.code, crate::error::ErrorCode::ProviderAuth);
        assert!(!payload.message.contains("sk-secretvalue123456"));
        assert!(!payload.message.contains("Incorrect API key provided"));
    }

    #[test]
    fn context_errors_get_actionable_guidance() {
        let err = error_from_response(
            "anthropic",
            ProviderFormat::AnthropicMessages,
            StatusCode::BAD_REQUEST,
            None,
            "{\"type\":\"error\",\"error\":{\"type\":\"invalid_request_error\",\"message\":\"prompt is too long: 250000 tokens > 200000 maximum\"}}",
            None,
        );
        let payload = err.to_payload();
        assert_eq!(payload.code, crate::error::ErrorCode::ProviderContextLength);
        assert!(payload.message.contains("too long"));
        assert!(payload.message.contains("Start a new chat"));
    }

    #[test]
    fn diagnostics_preserve_raw_body_with_secrets_redacted() {
        let diagnostics = ErrorDiagnostics {
            method: Some("POST".into()),
            endpoint: Some("https://gateway.test/v1/chat/completions".into()),
            status_text: Some("401 Unauthorized".into()),
            request_id: Some("req_abc123".into()),
            content_type: Some("application/json".into()),
            ..Default::default()
        };
        let err = error_from_response(
            "custom",
            ProviderFormat::OpenAiChat,
            StatusCode::UNAUTHORIZED,
            None,
            "{\"error\":{\"message\":\"Incorrect API key provided: sk-secretvalue123456\",\"type\":\"invalid_request_error\"}}",
            Some(diagnostics),
        );
        let payload = err.to_payload();
        let diag = payload.diagnostics.as_ref().expect("diagnostics attached");
        assert_eq!(diag.method.as_deref(), Some("POST"));
        assert_eq!(diag.status_text.as_deref(), Some("401 Unauthorized"));
        assert_eq!(diag.request_id.as_deref(), Some("req_abc123"));
        let body = diag.response_body.as_deref().expect("body excerpt");
        assert!(body.contains("invalid_request_error"));
        assert!(!body.contains("sk-secretvalue123456"));
        assert!(body.contains("[redacted]"));
        // The friendly message still hides provider detail for auth failures.
        assert!(!payload.message.contains("invalid_request_error"));
    }

    #[test]
    fn diagnostics_survive_payload_round_trip() {
        let err = AppError::provider(
            Some("p".into()),
            ProviderErrorKind::Response,
            None,
            "The provider returned a response that was not valid JSON.",
        )
        .with_diagnostics(Some(ErrorDiagnostics {
            endpoint: Some("https://gateway.test/v1/chat/completions".into()),
            content_type: Some("text/html".into()),
            response_body: Some("<html><title>Sign in</title></html>".into()),
            ..Default::default()
        }));
        let json = serde_json::to_string(&err.to_payload()).unwrap();
        let restored: crate::error::ErrorPayload = serde_json::from_str(&json).unwrap();
        let diag = restored
            .diagnostics
            .clone()
            .expect("diagnostics round-trip");
        assert_eq!(diag.content_type.as_deref(), Some("text/html"));
        assert!(diag.response_body.as_deref().unwrap().contains("Sign in"));
        let rehydrated = AppError::from(restored).to_payload();
        assert_eq!(rehydrated.diagnostics, Some(diag));
    }

    #[test]
    fn excerpts_pretty_print_json_and_strip_credentials() {
        let excerpt = response_excerpt(
            "{\"error\":{\"message\":\"Invalid token sk-live-1234567890abcdef\",\"code\":\"invalid_api_key\"}}",
        )
        .unwrap();
        assert!(excerpt.contains("\n  \"error\""));
        assert!(excerpt.contains("invalid_api_key"));
        assert!(!excerpt.contains("sk-live-1234567890abcdef"));
        assert!(excerpt.contains("[redacted]"));
        assert!(response_excerpt("   ").is_none());
    }

    #[test]
    fn excerpts_are_truncated_and_html_is_kept() {
        let long = "x".repeat(5000);
        let excerpt = response_excerpt(&long).unwrap();
        assert_eq!(excerpt.chars().count(), MAX_DIAGNOSTIC_BODY_CHARS + 1);
        assert!(excerpt.ends_with('…'));
        let html =
            response_excerpt("<!DOCTYPE html><html><title>Not found</title></html>").unwrap();
        assert!(html.contains("<title>Not found</title>"));
    }

    #[test]
    fn endpoints_drop_query_credentials() {
        assert_eq!(
            sanitize_endpoint("https://user:pass@gateway.test/v1/models?key=secret&page=2#frag"),
            "https://gateway.test/v1/models?key=redacted&page=2"
        );
        assert_eq!(
            sanitize_endpoint("https://gateway.test/v1/chat/completions"),
            "https://gateway.test/v1/chat/completions"
        );
    }

    #[test]
    fn value_errors_include_the_offending_json() {
        let value = serde_json::json!({
            "error": {"message": "Model `nope` does not exist", "code": "model_not_found"}
        });
        let payload =
            error_from_value("custom", ProviderFormat::OpenAiChat, None, None, &value).to_payload();
        let body = payload
            .diagnostics
            .as_ref()
            .and_then(|diag| diag.response_body.as_deref())
            .expect("inline error excerpt");
        assert!(body.contains("model_not_found"));
    }

    #[test]
    fn redacts_credential_like_tokens() {
        assert_eq!(
            redact_secrets("failed with sk-abcdef1234567890 and api_key=secret"),
            "failed with [redacted] and [redacted]"
        );
    }

    #[test]
    fn parses_retry_after_header() {
        let mut headers = HeaderMap::new();
        headers.insert("retry-after", "17".parse().unwrap());
        assert_eq!(parse_retry_after(&headers), Some(17));
    }
}
