//! Conversation history service.

use crate::error::{AppError, AppResult};
use crate::models::{AppSettings, ConversationDetail, ConversationSummary};

use super::AppService;

const MAX_TITLE_CHARS: usize = 120;

fn validate_title(raw: &str) -> AppResult<String> {
    let title = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return Err(AppError::Validation(
            "A conversation title cannot be empty.".into(),
        ));
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(AppError::Validation(format!(
            "Keep conversation titles under {MAX_TITLE_CHARS} characters."
        )));
    }
    Ok(title)
}

impl AppService {
    pub async fn list_conversations(&self) -> AppResult<Vec<ConversationSummary>> {
        self.db.list_conversations().await
    }

    pub async fn get_conversation(&self, id: String) -> AppResult<ConversationDetail> {
        self.db.get_conversation(id).await
    }

    pub async fn branch(&self, source: String, anchor: String) -> AppResult<ConversationSummary> {
        self.db.branch(source, anchor).await
    }
    pub async fn set_model_override(
        &self,
        id: String,
        choice: Option<(String, String)>,
    ) -> AppResult<ConversationSummary> {
        if let Some((provider, model)) = &choice {
            if !self
                .db
                .get_provider(provider.clone())
                .await?
                .models
                .contains(model)
            {
                return Err(AppError::Validation("Choose a configured model.".into()));
            }
        }
        self.db.set_model_override(id, choice).await
    }
    pub async fn preview_file(&self, file: crate::Attachment) -> AppResult<crate::Attachment> {
        crate::media::prepare(vec![file])
            .await?
            .pop()
            .ok_or_else(|| AppError::Validation("Missing file.".into()))
    }
    pub async fn search_history(&self, query: String) -> AppResult<Vec<String>> {
        if query.len() > 1024 {
            return Err(AppError::Validation("Shorten your search.".into()));
        }
        self.db.search_history(query).await
    }
    pub async fn organize(
        &self,
        id: String,
        title: String,
        tags: String,
        archived: bool,
    ) -> AppResult<ConversationSummary> {
        if tags.chars().count() > 240 {
            return Err(AppError::Validation(
                "Keep tags within 240 characters.".into(),
            ));
        }
        let mut unique = Vec::new();
        for tag in tags.split(',').map(str::trim) {
            if !tag.is_empty() && !unique.contains(&tag) {
                unique.push(tag);
            }
        }
        self.db
            .organize(id, validate_title(&title)?, unique.join(","), archived)
            .await
    }
    pub async fn rename_conversation(
        &self,
        id: String,
        title: String,
    ) -> AppResult<ConversationSummary> {
        let title = validate_title(&title)?;
        self.db.rename_conversation(id, title).await
    }

    pub async fn set_conversation_pinned(
        &self,
        id: String,
        pinned: bool,
    ) -> AppResult<ConversationSummary> {
        self.db.set_conversation_pinned(id, pinned).await
    }

    pub async fn delete_conversation(&self, id: String) -> AppResult<()> {
        self.cancel_conversations(std::slice::from_ref(&id));
        self.db.delete_conversation(id.clone()).await?;
        let mut settings = self.db.load_settings().await?;
        if settings.last_conversation_id.as_deref() == Some(id.as_str()) {
            settings.last_conversation_id = None;
            self.db.save_settings(settings).await?;
        }
        Ok(())
    }

    /// Delete every conversation while leaving provider settings and API keys
    /// untouched. Active generations are cancelled first.
    pub async fn clear_conversations(&self) -> AppResult<()> {
        self.cancel_all();
        self.db.clear_conversations().await?;
        let mut settings = self.db.load_settings().await?;
        if settings.last_conversation_id.is_some() {
            settings.last_conversation_id = None;
            self.db.save_settings(settings).await?;
        }
        Ok(())
    }

    /// Persist the "currently open conversation" pointer without resending
    /// every other preference.
    pub async fn set_last_conversation(
        &self,
        conversation_id: Option<String>,
    ) -> AppResult<AppSettings> {
        let mut settings = self.db.load_settings().await?;
        if let Some(id) = &conversation_id {
            self.db.get_summary(id.clone()).await?;
        }
        settings.last_conversation_id = conversation_id;
        self.db.save_settings(settings.clone()).await?;
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::secrets::MemorySecretStore;

    #[tokio::test]
    async fn settings_validation_blocks_oversized_prompts_and_dangling_pointers() {
        let service = AppService::new_in_memory(Arc::new(MemorySecretStore::new()))
            .await
            .unwrap();
        let mut settings = service.get_settings().await.unwrap();
        settings.theme = crate::models::ThemePreference::Dark;
        service.update_settings(settings).await.unwrap();

        let mut bad = service.get_settings().await.unwrap();
        bad.system_prompt = "x".repeat(20_000);
        assert!(matches!(
            service.update_settings(bad).await.unwrap_err(),
            AppError::Validation(_)
        ));

        let mut with_pointer = service.get_settings().await.unwrap();
        with_pointer.last_conversation_id = Some("missing".into());
        assert!(matches!(
            service.update_settings(with_pointer).await.unwrap_err(),
            AppError::Validation(_)
        ));
    }
}
