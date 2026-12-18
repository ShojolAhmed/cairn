//! Centralised, user-facing error handling.
//!
//! Every layer returns `AppError`. Transport layers convert it into
//! `ErrorPayload`, which is serialisable, stable, and safe to show to users.
//! Provider errors are parsed by adapters and normalised into
//! [`ProviderErrorKind`] so the UI can react consistently (retry, re-auth,
//! shorten context, etc.).

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Stable error categories shared with the frontend and future HTTP API.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Validation,
    NotFound,
    Conflict,
    Storage,
    Secrets,
    Network,
    Timeout,
    Cancelled,
    ProviderAuth,
    ProviderRateLimit,
    ProviderContextLength,
    ProviderModelNotFound,
    ProviderInvalidRequest,
    ProviderUnavailable,
    ProviderStream,
    ProviderResponse,
    ProviderBlocked,
    Internal,
}

/// Normalised provider failure classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderErrorKind {
    Auth,
    RateLimit,
    ContextLength,
    ModelNotFound,
    InvalidRequest,
    Unavailable,
    Stream,
    Response,
    Blocked,
}

impl ProviderErrorKind {
    pub fn code(self) -> ErrorCode {
        match self {
            Self::Auth => ErrorCode::ProviderAuth,
            Self::RateLimit => ErrorCode::ProviderRateLimit,
            Self::ContextLength => ErrorCode::ProviderContextLength,
            Self::ModelNotFound => ErrorCode::ProviderModelNotFound,
            Self::InvalidRequest => ErrorCode::ProviderInvalidRequest,
            Self::Unavailable => ErrorCode::ProviderUnavailable,
            Self::Stream => ErrorCode::ProviderStream,
            Self::Response => ErrorCode::ProviderResponse,
            Self::Blocked => ErrorCode::ProviderBlocked,
        }
    }

    pub fn retryable(self) -> bool {
        matches!(self, Self::RateLimit | Self::Unavailable | Self::Stream)
    }
}

/// Low-level wire details for advanced troubleshooting.
///
/// Everything here is optional and redacted: tokens, keys, and query-string
/// credentials are stripped before the payload leaves the HTTP layer. The UI
/// keeps these details collapsed behind a "Technical details" disclosure so
/// standard users only ever see the friendly message and hint.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ErrorDiagnostics {
    /// HTTP method of the request that failed, e.g. `POST`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// Resolved request URL (after base-URL normalisation and redirects),
    /// with credential-like query values removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    /// Human-readable HTTP status, e.g. `401 Unauthorized` or `200 OK`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_text: Option<String>,
    /// Provider request identifier from headers such as `x-request-id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// Response `Content-Type` header, when one was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Redacted, trimmed and size-limited excerpt of what the provider sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_body: Option<String>,
    /// Underlying transport failure (DNS, TLS, connection reset, …) when no
    /// HTTP response was received.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport_error: Option<String>,
}

impl ErrorDiagnostics {
    pub fn is_empty(&self) -> bool {
        self.method.is_none()
            && self.endpoint.is_none()
            && self.status_text.is_none()
            && self.request_id.is_none()
            && self.content_type.is_none()
            && self.response_body.is_none()
            && self.transport_error.is_none()
    }
}

/// Serializable error sent across the Tauri IPC boundary (and later HTTP).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ErrorPayload {
    pub code: ErrorCode,
    pub message: String,
    pub retryable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<Box<ErrorDiagnostics>>,
}

#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    Validation(String),

    #[error("{0}")]
    NotFound(String),

    #[error("{0}")]
    Conflict(String),

    #[error("Could not access local storage: {0}")]
    Storage(String),

    #[error("Credential store unavailable: {0}")]
    Secrets(String),

    #[error("Network request failed: {message}")]
    Network {
        message: String,
        diagnostics: Option<Box<ErrorDiagnostics>>,
    },

    #[error("{message}")]
    Timeout {
        message: String,
        diagnostics: Option<Box<ErrorDiagnostics>>,
    },

    #[error("Generation cancelled")]
    Cancelled,

    #[error("{message}")]
    Provider {
        provider_id: Option<String>,
        kind: ProviderErrorKind,
        status: Option<u16>,
        message: String,
        retry_after_secs: Option<u64>,
        diagnostics: Option<Box<ErrorDiagnostics>>,
    },

    #[error("Something went wrong: {0}")]
    Internal(String),
}

impl AppError {
    pub fn provider(
        provider_id: impl Into<Option<String>>,
        kind: ProviderErrorKind,
        status: Option<u16>,
        message: impl Into<String>,
    ) -> Self {
        Self::Provider {
            provider_id: provider_id.into(),
            kind,
            status,
            message: message.into(),
            retry_after_secs: None,
            diagnostics: None,
        }
    }

    pub fn provider_with_retry(
        provider_id: impl Into<Option<String>>,
        kind: ProviderErrorKind,
        status: Option<u16>,
        message: impl Into<String>,
        retry_after_secs: Option<u64>,
    ) -> Self {
        Self::Provider {
            provider_id: provider_id.into(),
            kind,
            status,
            message: message.into(),
            retry_after_secs,
            diagnostics: None,
        }
    }

    pub fn timeout(message: impl Into<String>) -> Self {
        Self::Timeout {
            message: message.into(),
            diagnostics: None,
        }
    }

    pub fn network(message: impl Into<String>) -> Self {
        Self::Network {
            message: message.into(),
            diagnostics: None,
        }
    }

    /// Attach (or replace) the technical diagnostics carried to the UI.
    pub fn with_diagnostics(mut self, diagnostics: Option<ErrorDiagnostics>) -> Self {
        let diagnostics = diagnostics.filter(|value| !value.is_empty());
        match &mut self {
            Self::Provider {
                diagnostics: slot, ..
            }
            | Self::Network {
                diagnostics: slot, ..
            }
            | Self::Timeout {
                diagnostics: slot, ..
            } => *slot = diagnostics.map(Box::new),
            _ => {}
        }
        self
    }

    pub fn diagnostics(&self) -> Option<&ErrorDiagnostics> {
        match self {
            Self::Provider { diagnostics, .. }
            | Self::Network { diagnostics, .. }
            | Self::Timeout { diagnostics, .. } => diagnostics.as_deref(),
            _ => None,
        }
    }

    pub fn to_payload(&self) -> ErrorPayload {
        let simple = |code: ErrorCode, message: String, retryable: bool| ErrorPayload {
            code,
            message,
            retryable,
            retry_after_secs: None,
            provider_id: None,
            status: None,
            diagnostics: None,
        };
        match self {
            Self::Validation(message) => simple(ErrorCode::Validation, message.clone(), false),
            Self::NotFound(message) => simple(ErrorCode::NotFound, message.clone(), false),
            Self::Conflict(message) => simple(ErrorCode::Conflict, message.clone(), false),
            Self::Storage(message) => simple(
                ErrorCode::Storage,
                format!("Could not access local storage: {message}"),
                false,
            ),
            Self::Secrets(message) => simple(
                ErrorCode::Secrets,
                format!("Credential store unavailable: {message}"),
                false,
            ),
            Self::Network {
                message,
                diagnostics,
            } => ErrorPayload {
                diagnostics: diagnostics.clone(),
                ..simple(
                    ErrorCode::Network,
                    format!("Network request failed. {message}"),
                    true,
                )
            },
            Self::Timeout {
                message,
                diagnostics,
            } => ErrorPayload {
                diagnostics: diagnostics.clone(),
                ..simple(ErrorCode::Timeout, message.clone(), true)
            },
            Self::Cancelled => simple(ErrorCode::Cancelled, "Generation cancelled".into(), false),
            Self::Provider {
                provider_id,
                kind,
                status,
                message,
                retry_after_secs,
                diagnostics,
            } => ErrorPayload {
                code: kind.code(),
                message: message.clone(),
                retryable: kind.retryable(),
                retry_after_secs: *retry_after_secs,
                provider_id: provider_id.clone(),
                status: *status,
                diagnostics: diagnostics.clone(),
            },
            Self::Internal(_message) => simple(
                ErrorCode::Internal,
                "Something went wrong inside Cairn. Check the log for details.".into(),
                false,
            ),
        }
    }
}

impl From<ErrorPayload> for AppError {
    fn from(payload: ErrorPayload) -> Self {
        // Rehydrating a stored error for display. The provider kind is inferred
        // from the stable error code so persistence round-trips losslessly.
        let kind = match payload.code {
            ErrorCode::ProviderAuth => Some(ProviderErrorKind::Auth),
            ErrorCode::ProviderRateLimit => Some(ProviderErrorKind::RateLimit),
            ErrorCode::ProviderContextLength => Some(ProviderErrorKind::ContextLength),
            ErrorCode::ProviderModelNotFound => Some(ProviderErrorKind::ModelNotFound),
            ErrorCode::ProviderInvalidRequest => Some(ProviderErrorKind::InvalidRequest),
            ErrorCode::ProviderUnavailable => Some(ProviderErrorKind::Unavailable),
            ErrorCode::ProviderStream => Some(ProviderErrorKind::Stream),
            ErrorCode::ProviderResponse => Some(ProviderErrorKind::Response),
            ErrorCode::ProviderBlocked => Some(ProviderErrorKind::Blocked),
            _ => None,
        };
        if let Some(kind) = kind {
            Self::Provider {
                provider_id: payload.provider_id,
                kind,
                status: payload.status,
                message: payload.message,
                retry_after_secs: payload.retry_after_secs,
                diagnostics: payload.diagnostics,
            }
        } else {
            match payload.code {
                ErrorCode::Validation => Self::Validation(payload.message),
                ErrorCode::NotFound => Self::NotFound(payload.message),
                ErrorCode::Conflict => Self::Conflict(payload.message),
                ErrorCode::Storage => Self::Storage(payload.message),
                ErrorCode::Secrets => Self::Secrets(payload.message),
                ErrorCode::Network => Self::Network {
                    message: payload.message,
                    diagnostics: payload.diagnostics,
                },
                ErrorCode::Timeout => Self::Timeout {
                    message: payload.message,
                    diagnostics: payload.diagnostics,
                },
                ErrorCode::Cancelled => Self::Cancelled,
                _ => Self::Internal(payload.message),
            }
        }
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
