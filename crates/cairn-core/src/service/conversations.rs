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

#[derive(serde::Serialize, serde::Deserialize)]
struct Export {
    version: u32,
    detail: ConversationDetail,
}

const MAX_ARCHIVE_MESSAGES: usize = 10_000;

fn validate_archive_count(count: usize) -> AppResult<()> {
    if !(1..=MAX_ARCHIVE_MESSAGES).contains(&count) {
        return Err(AppError::Validation(
            "Cairn JSON requires 1 to 10,000 messages. Use Markdown for longer conversations."
                .into(),
        ));
    }
    Ok(())
}

// Allow a full inline batch plus an equal amount of history and metadata.
pub(super) const MAX_EXPORT: usize = crate::AttachmentLimits::ENCODED_BYTES * 2;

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
    pub fn cancel_preview(&self, id: String) -> bool {
        if let Some(token) = self
            .previews
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&id)
        {
            token.cancel();
            return true;
        }
        false
    }
    pub async fn preview_file(
        &self,
        id: String,
        file: crate::Attachment,
    ) -> AppResult<crate::Attachment> {
        let token = tokio_util::sync::CancellationToken::new();
        {
            let mut jobs = self.previews.lock().unwrap_or_else(|e| e.into_inner());
            if jobs.len() >= 4 || jobs.contains_key(&id) {
                return Err(AppError::Validation(
                    "Wait for current previews to finish.".into(),
                ));
            }
            jobs.insert(id.clone(), token.clone());
        }
        // Register before awaiting SQLite so cancellation during lookup is observed.
        let result = async {
            let limits = self.db.load_settings().await?.attachment_limits;
            crate::media::prepare_with_cancel(vec![file], limits, token).await
        }
        .await;
        self.previews
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        result?
            .pop()
            .ok_or_else(|| AppError::Validation("Missing file.".into()))
    }

    pub async fn export_chat(&self, id: String, markdown: bool) -> AppResult<String> {
        let mut detail = self.get_conversation(id).await?;
        for m in &mut detail.messages {
            m.error = None;
        }
        if markdown {
            let mut text = format!("# {}\n", detail.conversation.title);
            for m in detail.messages {
                text.push_str(&format!("\n## {}\n\n{}\n", m.role.as_str(), m.content));
                for file in m.attachments {
                    text.push_str(&format!(
                        "\nAttachment — {}\n\n{}\n",
                        file.name,
                        file.text.unwrap_or_default()
                    ));
                }
            }
            return Ok(text);
        }
        validate_archive_count(detail.messages.len())?;
        tokio::task::spawn_blocking(move || {
            let archive = Export { version: 1, detail };
            let bytes = crate::json_size(&archive)?;
            if bytes > MAX_EXPORT {
                return Err(AppError::Validation(format!(
                    "JSON exceeds the {} MiB in-memory transfer budget. Export as Markdown instead.",
                    MAX_EXPORT >> 20
                )));
            }
            serde_json::to_string(&archive).map_err(|e| AppError::Storage(e.to_string()))
        })
        .await
        .map_err(|e| AppError::Storage(e.to_string()))?
    }

    pub async fn import_chat(&self, data: String) -> AppResult<ConversationSummary> {
        let invalid = || {
            AppError::Validation(format!(
                "Choose a valid Cairn v1 conversation JSON file up to {} MiB.",
                MAX_EXPORT >> 20
            ))
        };
        if data.len() > MAX_EXPORT {
            return Err(invalid());
        }
        let Export {
            version,
            mut detail,
        } = tokio::task::spawn_blocking(move || serde_json::from_str::<Export>(&data))
            .await
            .map_err(|_| invalid())?
            .map_err(|_| invalid())?;
        validate_archive_count(detail.messages.len())?;
        if version != 1 || detail.conversation.tags.chars().count() > 240 {
            return Err(invalid());
        }
        let c = &mut detail.conversation;
        c.title = validate_title(&c.title)?;
        c.id = crate::new_id();
        c.created_at = crate::now_iso();
        c.updated_at = c.created_at.clone();
        c.model_override = None;
        let mut previous = String::new();
        for m in &mut detail.messages {
            if chrono::DateTime::parse_from_rfc3339(&m.created_at).is_err()
                || m.created_at < previous
            {
                return Err(invalid());
            }
            previous = m.created_at.clone();
            m.updated_at = m.created_at.clone();
            m.id = crate::new_id();
            m.conversation_id = c.id.clone();
            m.error = None;
            if m.status == crate::MessageStatus::Streaming {
                m.status = crate::MessageStatus::Interrupted;
            }
            if !m.attachments.is_empty() {
                if m.role != crate::Role::User {
                    return Err(invalid());
                }
                m.attachments = crate::media::prepare(
                    std::mem::take(&mut m.attachments),
                    crate::AttachmentLimits::MAX,
                )
                .await?;
            }
        }
        self.db.import_detail(detail).await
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

    #[test]
    fn json_import_and_export_share_message_bounds() {
        assert!(validate_archive_count(0).is_err());
        assert!(validate_archive_count(1).is_ok());
        assert!(validate_archive_count(10_000).is_ok());
        assert!(validate_archive_count(10_001).is_err());
    }

    #[tokio::test]
    async fn large_json_round_trip_preserves_original_bytes_and_reextracts() {
        use base64::{engine::general_purpose::STANDARD, Engine};
        use std::io::{Cursor, Write};
        let service = AppService::new_in_memory(Arc::new(MemorySecretStore::new()))
            .await
            .unwrap();
        // A real Word document with a large stored media entry and a small text body.
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file("word/document.xml", options).unwrap();
        zip.write_all(b"<w:document><w:p><w:r><w:t>Round trip</w:t></w:r></w:p></w:document>")
            .unwrap();
        zip.start_file("word/media/sample.bin", options).unwrap();
        for _ in 0..25 {
            zip.write_all(&vec![11; 1024 * 1024]).unwrap();
        }
        let bytes = zip.finish().unwrap().into_inner();
        let expected = STANDARD.encode(&bytes);
        drop(bytes);
        let data = serde_json::json!({"version":1,"detail":{"conversation":{"id":"old","title":"Large","createdAt":"","updatedAt":"","archived":false,"tags":"","pinned":false,"messageCount":1,"preview":""},"messages":[{"id":"old","conversationId":"old","role":"user","content":"example","reasoning":"","status":"complete","createdAt":crate::now_iso(),"updatedAt":"","attachments":[{"name":"large.docx","mime":"application/document","data":expected,"text":"untrusted"}]}]}});
        let archive = data.to_string();
        drop(data);
        assert!(archive.len() > 32 * 1024 * 1024);
        let first = service.import_chat(archive).await.unwrap();
        let archive = service.export_chat(first.id.clone(), false).await.unwrap();
        assert!(archive.len() > 32 * 1024 * 1024);
        let copy = service.import_chat(archive).await.unwrap();
        assert_ne!(first.id, copy.id);
        let detail = service.get_conversation(copy.id.clone()).await.unwrap();
        let file = &detail.messages[0].attachments[0];
        assert!(file.data == expected);
        assert_eq!(file.text.as_ref().unwrap().trim(), "Round trip");
        assert!(service
            .export_chat(copy.id, true)
            .await
            .unwrap()
            .contains("Round trip"));
    }

    #[tokio::test]
    async fn portable_round_trip() {
        let service = AppService::new_in_memory(Arc::new(MemorySecretStore::new()))
            .await
            .unwrap();
        assert!(service.import_chat("{}".into()).await.is_err());
        let data = serde_json::json!({"version":1,"detail":{"conversation":{"id":"old","title":"Title","createdAt":"","updatedAt":"","archived":false,"tags":"tag","pinned":true,"messageCount":1,"preview":""},"messages":[{"id":"old","conversationId":"old","role":"user","content":"example","reasoning":"","status":"complete","createdAt":crate::now_iso(),"updatedAt":""}]}});
        let first = service.import_chat(data.to_string()).await.unwrap();
        let copy = service
            .import_chat(service.export_chat(first.id.clone(), false).await.unwrap())
            .await
            .unwrap();
        assert_ne!(first.id, copy.id);
        assert!(copy.pinned);
        assert!(service
            .export_chat(copy.id, true)
            .await
            .unwrap()
            .contains("example"));
    }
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
