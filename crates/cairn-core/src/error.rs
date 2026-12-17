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

    #[error("Network request failed: {0}")]
    Network(String),

    #[error("{0}")]
    Timeout(String),

    #[error("Generation cancelled")]
    Cancelled,

    #[error("{message}")]
    Provider {
        provider_id: Option<String>,
        kind: ProviderErrorKind,
        status: Option<u16>,
        message: String,
        retry_after_secs: Option<u64>,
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
        }
    }

    pub fn timeout(message: impl Into<String>) -> Self {
        Self::Timeout(message.into())
    }

    pub fn to_payload(&self) -> ErrorPayload {
        match self {
            Self::Validation(message) => ErrorPayload {
                code: ErrorCode::Validation,
                message: message.clone(),
                retryable: false,
                retry_after_secs: None,
                provider_id: None,
                status: None,
            },
            Self::NotFound(message) => ErrorPayload {
                code: ErrorCode::NotFound,
                message: message.clone(),
                retryable: false,
                retry_after_secs: None,
                provider_id: None,
                status: None,
            },
            Self::Conflict(message) => ErrorPayload {
                code: ErrorCode::Conflict,
                message: message.clone(),
                retryable: false,
                retry_after_secs: None,
                provider_id: None,
                status: None,
            },
            Self::Storage(message) => ErrorPayload {
                code: ErrorCode::Storage,
                message: format!("Could not access local storage: {message}"),
                retryable: false,
                retry_after_secs: None,
                provider_id: None,
                status: None,
            },
            Self::Secrets(message) => ErrorPayload {
                code: ErrorCode::Secrets,
                message: format!("Credential store unavailable: {message}"),
                retryable: false,
                retry_after_secs: None,
                provider_id: None,
                status: None,
            },
            Self::Network(message) => ErrorPayload {
                code: ErrorCode::Network,
                message: format!("Network request failed. {message}"),
                retryable: true,
                retry_after_secs: None,
                provider_id: None,
                status: None,
            },
            Self::Timeout(message) => ErrorPayload {
                code: ErrorCode::Timeout,
                message: message.clone(),
                retryable: true,
                retry_after_secs: None,
                provider_id: None,
                status: None,
            },
            Self::Cancelled => ErrorPayload {
                code: ErrorCode::Cancelled,
                message: "Generation cancelled".into(),
                retryable: false,
                retry_after_secs: None,
                provider_id: None,
                status: None,
            },
            Self::Provider {
                provider_id,
                kind,
                status,
                message,
                retry_after_secs,
            } => ErrorPayload {
                code: kind.code(),
                message: message.clone(),
                retryable: kind.retryable(),
                retry_after_secs: *retry_after_secs,
                provider_id: provider_id.clone(),
                status: *status,
            },
            Self::Internal(_message) => ErrorPayload {
                code: ErrorCode::Internal,
                message: "Something went wrong inside Cairn. Check the log for details.".into(),
                retryable: false,
                retry_after_secs: None,
                provider_id: None,
                status: None,
            },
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
            }
        } else {
            match payload.code {
                ErrorCode::Validation => Self::Validation(payload.message),
                ErrorCode::NotFound => Self::NotFound(payload.message),
                ErrorCode::Conflict => Self::Conflict(payload.message),
                ErrorCode::Storage => Self::Storage(payload.message),
                ErrorCode::Secrets => Self::Secrets(payload.message),
                ErrorCode::Network => Self::Network(payload.message),
                ErrorCode::Timeout => Self::Timeout(payload.message),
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
