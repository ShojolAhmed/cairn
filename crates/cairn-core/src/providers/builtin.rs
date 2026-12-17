//! Built-in provider presets.
//!
//! Presets are starting points: API keys, model lists, base URLs, reasoning
//! controls, and advanced request options stay editable in Settings. Model
//! catalogs change frequently, so the editor can fetch live models from the
//! provider and users can always type any model identifier.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::models::{
    now_iso, GenerationParams, ProviderConfig, ProviderFormat, ReasoningConfig, ReasoningDialect,
    ReasoningEffort, ReasoningMode,
};

pub const OPENAI_ID: &str = "openai";
pub const ANTHROPIC_ID: &str = "anthropic";
pub const GEMINI_ID: &str = "gemini";
pub const OPENROUTER_ID: &str = "openrouter";
pub const OLLAMA_ID: &str = "ollama";

fn base(
    id: &str,
    name: &str,
    description: &str,
    format: ProviderFormat,
    base_url: &str,
    models: &[&str],
) -> ProviderConfig {
    let now = now_iso();
    ProviderConfig {
        id: id.into(),
        name: name.into(),
        description: description.into(),
        format,
        base_url: base_url.into(),
        models: models.iter().map(|model| (*model).to_string()).collect(),
        requires_api_key: true,
        builtin: true,
        has_api_key: false,
        params: GenerationParams::default(),
        reasoning: ReasoningConfig::default(),
        headers: BTreeMap::new(),
        extra_body: None,
        created_at: now.clone(),
        updated_at: now,
    }
}

/// Ordered built-in presets. Order is also the display order.
pub fn builtin_providers() -> Vec<ProviderConfig> {
    let mut openai = base(
        OPENAI_ID,
        "OpenAI",
        "GPT models from OpenAI.",
        ProviderFormat::OpenAiChat,
        "https://api.openai.com/v1",
        &["gpt-4.1", "gpt-4.1-mini", "o4-mini"],
    );
    openai.reasoning = ReasoningConfig {
        mode: ReasoningMode::Default,
        effort: ReasoningEffort::Medium,
        dialect: ReasoningDialect::Effort,
    };

    let mut anthropic = base(
        ANTHROPIC_ID,
        "Anthropic",
        "Claude models from Anthropic.",
        ProviderFormat::AnthropicMessages,
        "https://api.anthropic.com",
        &["claude-sonnet-4-5", "claude-haiku-4-5", "claude-opus-4-1"],
    );
    anthropic.params = GenerationParams {
        max_tokens: Some(8192),
        ..GenerationParams::default()
    };

    let gemini = base(
        GEMINI_ID,
        "Google Gemini",
        "Gemini models through the native Google AI API.",
        ProviderFormat::Gemini,
        "https://generativelanguage.googleapis.com",
        &["gemini-2.5-pro", "gemini-2.5-flash"],
    );

    let mut openrouter = base(
        OPENROUTER_ID,
        "OpenRouter",
        "One API for models from many providers.",
        ProviderFormat::OpenAiChat,
        "https://openrouter.ai/api/v1",
        &[
            "openai/gpt-4.1",
            "anthropic/claude-sonnet-4.5",
            "google/gemini-2.5-pro",
            "deepseek/deepseek-r1",
        ],
    );
    openrouter.reasoning.dialect = ReasoningDialect::OpenRouter;
    openrouter
        .headers
        .insert("X-Title".into(), "Cairn".to_string());

    let mut ollama = base(
        OLLAMA_ID,
        "Ollama",
        "Local models served by Ollama on this computer.",
        ProviderFormat::OpenAiChat,
        "http://localhost:11434/v1",
        &["llama3.2", "qwen2.5-coder:7b", "deepseek-r1:8b"],
    );
    ollama.requires_api_key = false;
    ollama.reasoning.dialect = ReasoningDialect::Native;

    vec![openai, anthropic, gemini, openrouter, ollama]
}

/// Whether an `extra_body` value is acceptable (JSON object or null).
pub fn validate_extra_body(value: &Option<Value>) -> Result<(), String> {
    match value {
        None | Some(Value::Null) => Ok(()),
        Some(Value::Object(_)) => Ok(()),
        Some(_) => Err("Extra request body must be a JSON object.".into()),
    }
}
