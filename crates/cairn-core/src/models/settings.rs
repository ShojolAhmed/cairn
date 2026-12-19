use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SendShortcut {
    #[default]
    Enter,
    ModEnter,
}

pub const DEFAULT_SYSTEM_PROMPT: &str = "You are Cairn, a thoughtful AI assistant. Be clear, direct, and genuinely helpful. Use Markdown when it improves readability.";

/// User preferences persisted in SQLite. `serde(default)` keeps older rows
/// forward-compatible when new settings are introduced.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub theme: ThemePreference,
    pub send_shortcut: SendShortcut,
    pub prompts: Vec<SavedPrompt>,
    pub system_prompt: String,
    pub active_provider_id: Option<String>,
    pub active_model: Option<String>,
    pub last_conversation_id: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            send_shortcut: SendShortcut::Enter,
            prompts: Vec::new(),
            system_prompt: DEFAULT_SYSTEM_PROMPT.to_string(),
            active_provider_id: None,
            active_model: None,
            last_conversation_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SavedPrompt {
    pub title: String,
    pub body: String,
    pub system: bool,
}
