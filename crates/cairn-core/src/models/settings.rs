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

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AttachmentLimits {
    pub image_mb: usize,
    pub document_mb: usize,
    pub total_mb: usize,
    pub max_files: usize,
    pub image_side: u32,
}

impl Default for AttachmentLimits {
    fn default() -> Self {
        Self {
            image_mb: 10,
            document_mb: 10,
            total_mb: 12,
            max_files: 4,
            image_side: 4096,
        }
    }
}

impl AttachmentLimits {
    // Bound allocations and keep a single encoded turn below the 32 MiB import ceiling.
    pub const MAX: Self = Self {
        image_mb: 20,
        document_mb: 20,
        total_mb: 24,
        max_files: 8,
        image_side: 4096,
    };

    pub fn validate(&self) -> crate::error::AppResult<()> {
        let max = Self::MAX;
        if !(1..=max.image_mb).contains(&self.image_mb)
            || !(1..=max.document_mb).contains(&self.document_mb)
            || !(1..=max.total_mb).contains(&self.total_mb)
            || !(1..=max.max_files).contains(&self.max_files)
            || !(1..=max.image_side).contains(&self.image_side)
            || self.total_mb < self.document_mb.max(self.image_mb)
        {
            return Err(crate::error::AppError::Validation(
                "Check the attachment limits. The combined limit must cover either file type."
                    .into(),
            ));
        }
        Ok(())
    }
}

/// Conservative inline image budgets for each adapter, including compatible endpoints.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageBudget {
    pub per_image_mb: usize,
    pub history_mb: usize,
}

impl super::ProviderFormat {
    pub fn image_budget(self) -> ImageBudget {
        let (per_image_mb, history_mb) = match self {
            Self::AnthropicMessages => (5, 24),
            Self::Gemini => (12, 12),
            Self::OpenAiChat => (20, 24),
        };
        ImageBudget {
            per_image_mb,
            history_mb,
        }
    }
}

/// User preferences persisted in SQLite. `serde(default)` keeps older rows
/// forward-compatible when new settings are introduced.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub theme: ThemePreference,
    pub send_shortcut: SendShortcut,
    pub attachment_limits: AttachmentLimits,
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
            attachment_limits: AttachmentLimits::default(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_settings_and_partial_limits_get_defaults() {
        for json in [r#"{}"#, r#"{"attachmentLimits":{"maxFiles":4}}"#] {
            let settings: AppSettings = serde_json::from_str(json).unwrap();
            assert_eq!(settings.attachment_limits, AttachmentLimits::default());
        }
        assert!(AttachmentLimits::MAX.validate().is_ok());
        for limits in [
            AttachmentLimits {
                max_files: 0,
                ..Default::default()
            },
            AttachmentLimits {
                image_side: 4097,
                ..Default::default()
            },
            AttachmentLimits {
                total_mb: 9,
                ..Default::default()
            },
            AttachmentLimits {
                document_mb: 21,
                ..AttachmentLimits::MAX
            },
        ] {
            assert!(limits.validate().is_err());
        }
    }
}
