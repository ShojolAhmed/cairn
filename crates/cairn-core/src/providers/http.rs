//! Shared HTTP plumbing: timeouts, error-body parsing, classification, and
//! message sanitisation. Adapters translate provider-specific JSON shapes into
//! a normalised [`AppError::Provider`].

use std::time::Duration;

use reqwest::header::HeaderMap;
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde_json::Value;

use crate::error::{AppError, AppResult, ProviderErrorKind};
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

/// Send a request and require a 2xx response. Error responses are read (with a
/// cap) and converted into normalised, user-safe provider errors.
pub async fn send_checked(
    request: RequestBuilder,
    provider_id: &str,
    format: ProviderFormat,
    timeout: Duration,
) -> AppResult<Response> {
    let response = tokio::time::timeout(timeout, request.send())
        .await
        .map_err(|_| {
            AppError::timeout(format!(
                "{} did not respond within {} seconds. Check your connection and try again.",
                provider_label(provider_id),
                timeout.as_secs()
            ))
        })?
        .map_err(transport_error)?;

    if response.status().is_success() {
        return Ok(response);
    }

    let status = response.status();
    let retry_after = parse_retry_after(response.headers());
    let body = read_body_limited(response).await;
    Err(error_from_response(
        provider_id,
        format,
        status,
        retry_after,
        &body,
    ))
}

/// Read and decode a JSON response body, enforcing a total timeout and
/// returning a friendly error when the body is not valid JSON.
pub async fn read_json_response(
    response: Response,
    provider_id: &str,
    timeout: Duration,
) -> AppResult<Value> {
    let text = tokio::time::timeout(timeout, response.text())
        .await
        .map_err(|_| {
            AppError::timeout(format!(
                "{} stopped responding while sending its reply. Try again.",
                provider_label(provider_id)
            ))
        })?
        .map_err(transport_error)?;
    serde_json::from_str::<Value>(&text).map_err(|_| {
        AppError::provider(
            Some(provider_id.to_string()),
            ProviderErrorKind::Response,
            None,
            "The provider returned a response that was not valid JSON.",
        )
    })
}

pub fn transport_error(error: reqwest::Error) -> AppError {
    if error.is_timeout() {
        AppError::timeout("The request timed out. Check your connection and try again.")
    } else if error.is_connect() {
        AppError::Network(
            "Could not connect to the provider. Check your internet connection and base URL."
                .into(),
        )
    } else if error.is_body() || error.is_decode() {
        AppError::Network("The connection was interrupted while reading the response.".into())
    } else {
        AppError::Network("The request could not be completed.".into())
    }
}

pub fn stream_interrupted() -> AppError {
    AppError::provider(
        None,
        ProviderErrorKind::Stream,
        None,
        "The response stream was interrupted before it finished. Retry to continue.",
    )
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

/// Convert a non-2xx HTTP response into a normalised error.
pub fn error_from_response(
    provider_id: &str,
    format: ProviderFormat,
    status: StatusCode,
    retry_after: Option<u64>,
    body: &str,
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
    AppError::provider_with_retry(
        Some(provider_id.to_string()),
        kind,
        Some(status.as_u16()),
        message,
        retry_after,
    )
}

/// Convert an error embedded in a JSON response body or stream event.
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
    AppError::provider_with_retry(
        Some(provider_id.to_string()),
        kind,
        status,
        message,
        retry_after,
    )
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
/// are shown to the user or written to logs.
pub fn redact_secrets(input: &str) -> String {
    input
        .split_whitespace()
        .map(|token| {
            let lower = token.to_ascii_lowercase();
            let credential_like = (lower.contains("sk-") && token.len() >= 12)
                || (lower.contains("gsk_") && token.len() >= 12)
                || (lower.contains("aiza") && token.len() >= 16)
                || (lower.starts_with("bearer") && token.len() > 7 && lower != "bearer")
                || (lower.contains("api_key=")
                    || lower.contains("apikey=")
                    || lower.contains("key="));
            if credential_like {
                "[redacted]".to_string()
            } else {
                token.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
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
        );
        let payload = err.to_payload();
        assert_eq!(payload.code, crate::error::ErrorCode::ProviderContextLength);
        assert!(payload.message.contains("too long"));
        assert!(payload.message.contains("Start a new chat"));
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
