//! Provider abstraction and protocol adapters.
//!
//! A provider is modelled as *configuration* (endpoint, models, parameters,
//! reasoning controls, custom headers/body) plus one of three protocol
//! adapters. Adding a new built-in or custom OpenAI-compatible gateway is
//! therefore a configuration change, not new networking code.

pub mod anthropic;
pub mod builtin;
pub mod gemini;
pub mod http;
pub mod limits;
pub mod openai;
pub mod sse;

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use reqwest::header::{HeaderName, HeaderValue, ACCEPT, CONTENT_TYPE};
use reqwest::RequestBuilder;
use tokio::sync::mpsc;

use crate::error::{AppError, AppResult};
use crate::models::{ProviderConfig, ProviderFormat, ProviderMessage, StreamChunk};

/// Everything an adapter needs to issue one completion request.
///
/// Deliberately does not implement `Debug`/`Clone`: it carries the API key.
pub struct ProviderRequest {
    pub config: ProviderConfig,
    pub api_key: Option<String>,
    pub model: String,
    pub system: String,
    pub messages: Vec<ProviderMessage>,
    pub stream: bool,
}

/// Incremental output stream. Dropping the receiver cancels the background
/// reader, which drops the HTTP response and closes the connection.
#[derive(Debug)]
pub struct ProviderStream {
    rx: mpsc::Receiver<AppResult<StreamChunk>>,
}

impl ProviderStream {
    pub(crate) fn channel(buffer: usize) -> (mpsc::Sender<AppResult<StreamChunk>>, Self) {
        let (tx, rx) = mpsc::channel(buffer);
        (tx, Self { rx })
    }

    pub(crate) fn from_chunks(chunks: Vec<StreamChunk>) -> Self {
        let (tx, rx) = mpsc::channel(chunks.len().max(1) + 1);
        for chunk in chunks {
            let _ = tx.try_send(Ok(chunk));
        }
        Self { rx }
    }

    pub async fn recv(&mut self) -> Option<AppResult<StreamChunk>> {
        self.rx.recv().await
    }
}

#[async_trait]
pub trait Provider: Send + Sync {
    /// Perform a streaming or non-streaming chat request. When `request.stream`
    /// is false, the returned stream yields the complete text/reasoning pieces
    /// at once (so callers have one code path for both modes).
    async fn chat(&self, request: ProviderRequest) -> AppResult<ProviderStream>;

    /// Fetch model identifiers from the provider's model-listing endpoint.
    async fn list_models(
        &self,
        config: &ProviderConfig,
        api_key: Option<&str>,
    ) -> AppResult<Vec<String>>;
}

/// Holds one adapter per wire format, sharing a single HTTP client.
pub struct ProviderHub {
    openai: Arc<dyn Provider>,
    anthropic: Arc<dyn Provider>,
    gemini: Arc<dyn Provider>,
}

impl ProviderHub {
    pub fn new() -> AppResult<Self> {
        let client = http::build_client()?;
        Ok(Self {
            openai: Arc::new(openai::OpenAiProvider::new(client.clone())),
            anthropic: Arc::new(anthropic::AnthropicProvider::new(client.clone())),
            gemini: Arc::new(gemini::GeminiProvider::new(client)),
        })
    }

    pub fn adapter(&self, format: ProviderFormat) -> Arc<dyn Provider> {
        match format {
            ProviderFormat::OpenAiChat => self.openai.clone(),
            ProviderFormat::AnthropicMessages => self.anthropic.clone(),
            ProviderFormat::Gemini => self.gemini.clone(),
        }
    }
}

/// Apply user-configured headers last so they can adjust protocol defaults
/// (for example a custom `Authorization` scheme).
pub(crate) fn apply_custom_headers(
    mut builder: RequestBuilder,
    headers: &BTreeMap<String, String>,
) -> AppResult<RequestBuilder> {
    for (name, value) in headers {
        let header_name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| {
            AppError::Validation(format!(
                "Custom header '{name}' is not a valid header name."
            ))
        })?;
        let header_value = HeaderValue::from_str(value).map_err(|_| {
            AppError::Validation(format!(
                "Custom header '{name}' contains characters that are not allowed in HTTP headers."
            ))
        })?;
        builder = builder.header(header_name, header_value);
    }
    Ok(builder)
}

pub(crate) fn has_header(headers: &BTreeMap<String, String>, name: &str) -> bool {
    headers.keys().any(|key| key.eq_ignore_ascii_case(name))
}

pub(crate) fn base_headers(builder: RequestBuilder, stream: bool) -> RequestBuilder {
    let accept = if stream {
        "text/event-stream"
    } else {
        "application/json"
    };
    builder
        .header(CONTENT_TYPE, "application/json")
        .header(ACCEPT, accept)
}

pub(crate) fn normalize_models(mut models: Vec<String>) -> Vec<String> {
    models.retain(|model| !model.trim().is_empty());
    models.sort_by_key(|model| model.to_ascii_lowercase());
    models.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    models
}

/// Convert an optional API key into a trimmed, non-empty value.
pub(crate) fn clean_key(api_key: Option<&str>) -> Option<&str> {
    api_key.map(str::trim).filter(|key| !key.is_empty())
}
