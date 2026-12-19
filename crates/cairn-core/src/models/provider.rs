use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Wire format spoken by a provider. Each format has a dedicated adapter.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum ProviderFormat {
    #[serde(rename = "openai_chat")]
    OpenAiChat,
    #[serde(rename = "anthropic_messages")]
    AnthropicMessages,
    #[serde(rename = "gemini")]
    Gemini,
}

impl ProviderFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAiChat => "openai_chat",
            Self::AnthropicMessages => "anthropic_messages",
            Self::Gemini => "gemini",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "openai_chat" => Some(Self::OpenAiChat),
            "anthropic_messages" => Some(Self::AnthropicMessages),
            "gemini" => Some(Self::Gemini),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OpenAiChat => "OpenAI-compatible",
            Self::AnthropicMessages => "Anthropic Messages",
            Self::Gemini => "Google Gemini",
        }
    }
}

/// Whether the user wants provider-default, explicit, or suppressed reasoning.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningMode {
    #[default]
    Default,
    Enabled,
    Disabled,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningEffort {
    Low,
    #[default]
    Medium,
    High,
}

impl ReasoningEffort {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// How an OpenAI-compatible provider expects reasoning controls.
///
/// * `Native` — send nothing; rely on the model default or `extra_body`.
/// * `Effort` — send `reasoning_effort` (OpenAI and most gateways).
/// * `OpenRouter` — send OpenRouter's `reasoning` object.
///
/// Anthropic and Gemini adapters always use their native thinking fields.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningDialect {
    #[default]
    Native,
    Effort,
    OpenRouter,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ReasoningConfig {
    pub mode: ReasoningMode,
    pub effort: ReasoningEffort,
    pub dialect: ReasoningDialect,
}

impl Default for ReasoningConfig {
    fn default() -> Self {
        Self {
            mode: ReasoningMode::Default,
            effort: ReasoningEffort::Medium,
            dialect: ReasoningDialect::Native,
        }
    }
}

/// Which field an OpenAI-compatible endpoint expects for the output limit.
///
/// `Auto` uses `max_completion_tokens` for the built-in OpenAI provider and
/// `max_tokens` for every other gateway.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MaxTokensField {
    #[default]
    Auto,
    MaxTokens,
    MaxCompletionTokens,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GenerationParams {
    /// Maximum output tokens. `None` lets the provider apply its own default.
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub streaming: bool,
    pub max_tokens_field: MaxTokensField,
}

impl Default for GenerationParams {
    fn default() -> Self {
        Self {
            max_tokens: None,
            temperature: None,
            top_p: None,
            streaming: true,
            max_tokens_field: MaxTokensField::Auto,
        }
    }
}

/// Stored provider configuration. Secrets are deliberately *not* part of it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub id: String,
    pub name: String,
    pub description: String,
    pub format: ProviderFormat,
    pub base_url: String,
    pub models: Vec<String>,
    pub requires_api_key: bool,
    pub builtin: bool,
    /// Mirrors whether an API key exists in the OS credential store. Kept as
    /// metadata so listing providers never has to touch the credential vault.
    pub has_api_key: bool,
    pub params: GenerationParams,
    pub reasoning: ReasoningConfig,
    pub headers: BTreeMap<String, String>,
    pub extra_body: Option<Value>,
    pub created_at: String,
    pub updated_at: String,
}

impl ProviderConfig {
    /// A provider can be used for chat when it has a model and any required
    /// credential has been saved.
    pub fn is_ready(&self) -> bool {
        !self.models.is_empty() && (!self.requires_api_key || self.has_api_key)
    }
}

/// Editable provider form submitted by desktop or web clients.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderDraft {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: String,
    /// Required for new custom providers; ignored for built-in providers.
    #[serde(default)]
    pub format: Option<ProviderFormat>,
    #[serde(default)]
    pub base_url: String,
    /// Left blank while editing to keep the stored credential.
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub clear_api_key: bool,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub params: GenerationParams,
    #[serde(default)]
    pub reasoning: ReasoningConfig,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub extra_body: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTestResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub model: String,
    pub message: String,
}

/// Lightweight protocol-neutral chat message used by all adapters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderMessage {
    pub attachments: Vec<super::Attachment>,
    pub role: ProviderRole,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderRole {
    User,
    Assistant,
}

impl ProviderRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }
}

/// One incremental piece produced by a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamChunk {
    Usage(Option<u64>, Option<u64>),
    Text(String),
    Reasoning(String),
}
