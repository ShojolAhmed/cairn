use rusqlite::{params, OptionalExtension};

use crate::error::{AppError, AppResult};
use crate::models::AppSettings;

use super::Database;

const SETTINGS_KEY: &str = "app";

impl Database {
    /// Load preferences, falling back to defaults if the row is missing or
    /// unreadable (a corrupt preferences row must never block app startup).
    pub async fn load_settings(&self) -> AppResult<AppSettings> {
        self.run(|conn| {
            let raw: Option<String> = conn
                .query_row(
                    "SELECT value FROM settings WHERE key = ?1",
                    params![SETTINGS_KEY],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(raw
                .and_then(|value| serde_json::from_str::<AppSettings>(&value).ok())
                .unwrap_or_default())
        })
        .await
    }

    pub async fn save_settings(&self, settings: AppSettings) -> AppResult<()> {
        self.run(move |conn| {
            let value = serde_json::to_string(&settings)
                .map_err(|e| AppError::Storage(format!("cannot serialise settings: {e}")))?;
            conn.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![SETTINGS_KEY, value],
            )?;
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{SendShortcut, ThemePreference};

    #[tokio::test]
    async fn settings_default_and_round_trip() {
        let db = Database::open_in_memory().await.unwrap();
        let defaults = db.load_settings().await.unwrap();
        assert_eq!(defaults.theme, ThemePreference::System);
        assert_eq!(defaults.send_shortcut, SendShortcut::Enter);
        assert!(defaults.active_provider_id.is_none());

        let mut updated = defaults.clone();
        updated.attachment_limits = crate::AttachmentLimits::MAX;
        updated.theme = ThemePreference::Dark;
        updated.send_shortcut = SendShortcut::ModEnter;
        updated.prompts.push(crate::SavedPrompt {
            title: "Test".into(),
            body: "Be brief".into(),
            system: true,
        });
        updated.active_provider_id = Some("openai".into());
        updated.active_model = Some("gpt-test".into());
        db.save_settings(updated.clone()).await.unwrap();
        assert_eq!(db.load_settings().await.unwrap(), updated);
    }
}
