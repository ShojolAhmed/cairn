use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::error::{AppError, AppResult, ErrorPayload};
use crate::models::{ConversationDetail, ConversationSummary, Message, MessageStatus, Role};

use super::Database;

const SUMMARY_SELECT: &str = r#"
    SELECT c.id, c.title, c.created_at, c.updated_at, c.pinned,
           (SELECT COUNT(*) FROM messages m WHERE m.conversation_id = c.id),
           COALESCE((
               SELECT m.content FROM messages m
               WHERE m.conversation_id = c.id
               ORDER BY m.created_at DESC, m.rowid DESC
               LIMIT 1
           ), ''), c.override_provider, c.override_model,c.archived,c.tags
    FROM conversations c
"#;

const MESSAGE_SELECT: &str = r#"
    SELECT id, conversation_id, role, content, reasoning, status,
           provider_id, model_id, error_json, created_at, updated_at, attachments, usage_json
    FROM messages
"#;

impl Database {
    pub async fn list_conversations(&self) -> AppResult<Vec<ConversationSummary>> {
        self.run(|conn| {
            let sql =
                format!("{SUMMARY_SELECT} ORDER BY c.pinned DESC, c.updated_at DESC, c.rowid DESC");
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([], summary_from_row)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
        .await
    }

    pub async fn get_conversation(&self, id: String) -> AppResult<ConversationDetail> {
        self.run(move |conn| {
            let summary = fetch_summary(conn, &id)?
                .ok_or_else(|| AppError::NotFound("Conversation not found.".into()))?;
            let messages = fetch_messages(conn, &id)?;
            Ok(ConversationDetail {
                conversation: summary,
                messages,
            })
        })
        .await
    }

    pub async fn get_summary(&self, id: String) -> AppResult<ConversationSummary> {
        self.run(move |conn| {
            fetch_summary(conn, &id)?
                .ok_or_else(|| AppError::NotFound("Conversation not found.".into()))
        })
        .await
    }

    pub async fn branch(&self, source: String, anchor: String) -> AppResult<ConversationSummary> {
        self.run(move |conn| {
            let tx = conn.transaction()?;
            let id = crate::models::new_id();
            let now = crate::models::now_iso();
            let mut history = fetch_messages(&tx, &source)?;
            let end = history
                .iter()
                .position(|m| m.id == anchor && m.status != MessageStatus::Streaming)
                .ok_or_else(|| AppError::Validation("Choose a saved message.".into()))?;
            history.truncate(end + 1);
            tx.execute(
                "INSERT INTO conversations(id,title,created_at,updated_at,
                    override_provider,override_model,tags)
                 SELECT ?1,substr('Branch · '||title,1,120),?2,?2,override_provider,
                    override_model,tags FROM conversations WHERE id=?3",
                params![id, now, source],
            )?;
            for mut message in history {
                message.id = crate::models::new_id();
                message.conversation_id = id.clone();
                insert_message_row(&tx, &message)?;
            }
            let result = fetch_summary(&tx, &id)?
                .ok_or_else(|| AppError::NotFound("Branch missing.".into()))?;
            tx.commit()?;
            Ok(result)
        })
        .await
    }
    pub async fn set_model_override(
        &self,
        id: String,
        choice: Option<(String, String)>,
    ) -> AppResult<ConversationSummary> {
        self.run(move |conn| {
            let (provider, model) = choice.unzip();
            conn.execute(
                "UPDATE conversations SET override_provider=?,override_model=? WHERE id=?",
                params![provider, model, id],
            )?;
            fetch_summary(conn, &id)?
                .ok_or_else(|| AppError::NotFound("Conversation not found.".into()))
        })
        .await
    }
    pub(crate) async fn import_detail(
        &self,
        detail: ConversationDetail,
    ) -> AppResult<ConversationSummary> {
        self.run(move |conn| {
            let tx = conn.transaction()?;
            let c = detail.conversation;
            tx.execute(
                "INSERT INTO conversations (id,title,created_at,updated_at,pinned,archived,tags)
                 VALUES (?,?,?,?,?,?,?)",
                params![
                    c.id,
                    c.title,
                    c.created_at,
                    c.updated_at,
                    c.pinned,
                    c.archived,
                    c.tags
                ],
            )?;
            for message in detail.messages {
                insert_message_row(&tx, &message)?;
            }
            let result = fetch_summary(&tx, &c.id)?
                .ok_or_else(|| AppError::NotFound("Import missing.".into()))?;
            tx.commit()?;
            Ok(result)
        })
        .await
    }
    pub async fn search_history(&self, query: String) -> AppResult<Vec<String>> {
        let terms = query
            .split_whitespace()
            .take(12)
            .map(|s| format!("\"{}\"*", s.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" AND ");
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        self.run(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT DISTINCT conversation_id FROM history_fts
 WHERE history_fts MATCH ?1 LIMIT 500",
            )?;
            let hits = stmt
                .query_map([terms], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(hits)
        })
        .await
    }
    pub async fn organize(
        &self,
        id: String,
        title: String,
        tags: String,
        archived: bool,
    ) -> AppResult<ConversationSummary> {
        self.run(move |conn| {
            conn.execute(
                "UPDATE conversations SET title=?,tags=?,archived=? WHERE id=?",
                params![title, tags, archived, id],
            )?;
            fetch_summary(conn, &id)?
                .ok_or_else(|| AppError::NotFound("Conversation not found.".into()))
        })
        .await
    }
    pub async fn rename_conversation(
        &self,
        id: String,
        title: String,
    ) -> AppResult<ConversationSummary> {
        self.run(move |conn| {
            let changed = conn.execute(
                "UPDATE conversations SET title = ?1 WHERE id = ?2",
                params![title, id],
            )?;
            if changed == 0 {
                return Err(AppError::NotFound("Conversation not found.".into()));
            }
            fetch_summary(conn, &id)?
                .ok_or_else(|| AppError::NotFound("Conversation not found.".into()))
        })
        .await
    }

    pub async fn set_conversation_pinned(
        &self,
        id: String,
        pinned: bool,
    ) -> AppResult<ConversationSummary> {
        self.run(move |conn| {
            let changed = conn.execute(
                "UPDATE conversations SET pinned = ?1 WHERE id = ?2",
                params![i64::from(pinned), id],
            )?;
            if changed == 0 {
                return Err(AppError::NotFound("Conversation not found.".into()));
            }
            fetch_summary(conn, &id)?
                .ok_or_else(|| AppError::NotFound("Conversation not found.".into()))
        })
        .await
    }

    pub async fn delete_conversation(&self, id: String) -> AppResult<()> {
        self.run(move |conn| {
            let changed = conn.execute("DELETE FROM conversations WHERE id = ?1", params![id])?;
            if changed == 0 {
                return Err(AppError::NotFound("Conversation not found.".into()));
            }
            Ok(())
        })
        .await
    }

    pub async fn clear_conversations(&self) -> AppResult<()> {
        self.run(|conn| {
            conn.execute("DELETE FROM conversations", [])?;
            Ok(())
        })
        .await
    }

    /// Messages left in `streaming` state by a previous process are marked
    /// interrupted so the UI can offer a retry instead of showing a spinner.
    pub async fn recover_interrupted_messages(&self, now: String) -> AppResult<u64> {
        self.run(move |conn| {
            let changed = conn.execute(
                "UPDATE messages SET status = 'interrupted', updated_at = ?1 WHERE status = 'streaming'",
                params![now],
            )?;
            Ok(changed as u64)
        })
        .await
    }

    /// Atomically create a conversation with its first user/assistant pair.
    pub async fn create_conversation_with_messages(
        &self,
        id: String,
        title: String,
        user: Message,
        assistant: Message,
    ) -> AppResult<ConversationSummary> {
        self.run(move |conn| {
            let tx = conn.transaction()?;
            tx.execute(
                "INSERT INTO conversations (id, title, created_at, updated_at, pinned)
                 VALUES (?1, ?2, ?3, ?4, 0)",
                params![id, title, user.created_at, assistant.created_at],
            )?;
            insert_message_row(&tx, &user)?;
            insert_message_row(&tx, &assistant)?;
            tx.commit()?;
            fetch_summary(conn, &id)?
                .ok_or_else(|| AppError::NotFound("Conversation not found.".into()))
        })
        .await
    }

    /// Atomically append a user message and an assistant placeholder.
    pub async fn append_turn(
        &self,
        conversation_id: String,
        user: Message,
        assistant: Message,
    ) -> AppResult<ConversationSummary> {
        self.run(move |conn| {
            let tx = conn.transaction()?;
            let updated = tx.execute(
                "UPDATE conversations SET updated_at = ?1 WHERE id = ?2",
                params![assistant.created_at, conversation_id],
            )?;
            if updated == 0 {
                return Err(AppError::NotFound("Conversation not found.".into()));
            }
            insert_message_row(&tx, &user)?;
            insert_message_row(&tx, &assistant)?;
            tx.commit()?;
            fetch_summary(conn, &conversation_id)?
                .ok_or_else(|| AppError::NotFound("Conversation not found.".into()))
        })
        .await
    }

    /// Replace an existing user message's text, drop everything after it, and
    /// append a fresh assistant placeholder.
    ///
    /// `retitle` carries `(expected_current_title, new_title)`. The title is
    /// only rewritten while it still equals the expected value, so editing the
    /// opening message refreshes an auto-generated title without overwriting a
    /// title the user chose themselves.
    pub async fn replace_user_and_append(
        &self,
        conversation_id: String,
        user_message_id: String,
        new_content: String,
        assistant: Message,
        retitle: Option<(String, String)>,
    ) -> AppResult<(Message, ConversationSummary)> {
        self.run(move |conn| {
            let tx = conn.transaction()?;
            let found: Option<(String, i64)> = tx
                .query_row(
                    "SELECT role, rowid FROM messages WHERE id = ?1 AND conversation_id = ?2",
                    params![user_message_id, conversation_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let (role, rowid) = found.ok_or_else(|| AppError::NotFound("Message not found.".into()))?;
            if role != "user" {
                return Err(AppError::Validation(
                    "Only your own messages can be edited.".into(),
                ));
            }
            let now = assistant.created_at.clone();
            tx.execute(
                "UPDATE messages
                 SET content = ?1, reasoning = '', status = 'complete', error_json = NULL, updated_at = ?2
                 WHERE id = ?3",
                params![new_content, now, user_message_id],
            )?;
            tx.execute(
                "DELETE FROM messages WHERE conversation_id = ?1 AND rowid > ?2",
                params![conversation_id, rowid],
            )?;
            insert_message_row(&tx, &assistant)?;
            tx.execute(
                "UPDATE conversations SET updated_at = ?1 WHERE id = ?2",
                params![now, conversation_id],
            )?;
            if let Some((expected_title, new_title)) = retitle {
                tx.execute(
                    "UPDATE conversations SET title = ?1 WHERE id = ?2 AND title = ?3",
                    params![new_title, conversation_id, expected_title],
                )?;
            }
            tx.commit()?;

            let user = fetch_message(conn, &user_message_id)?
                .ok_or_else(|| AppError::NotFound("Message not found.".into()))?;
            let summary = fetch_summary(conn, &conversation_id)?
                .ok_or_else(|| AppError::NotFound("Conversation not found.".into()))?;
            Ok((user, summary))
        })
        .await
    }

    /// Replace an assistant message and everything after it with a fresh
    /// assistant placeholder (used by Regenerate / Retry).
    pub async fn replace_assistant(
        &self,
        conversation_id: String,
        old_assistant_id: String,
        assistant: Message,
    ) -> AppResult<ConversationSummary> {
        self.run(move |conn| {
            let tx = conn.transaction()?;
            let found: Option<(String, i64)> = tx
                .query_row(
                    "SELECT role, rowid FROM messages WHERE id = ?1 AND conversation_id = ?2",
                    params![old_assistant_id, conversation_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let (role, rowid) =
                found.ok_or_else(|| AppError::NotFound("Message not found.".into()))?;
            if role != "assistant" {
                return Err(AppError::Validation(
                    "Only assistant messages can be regenerated.".into(),
                ));
            }
            tx.execute(
                "DELETE FROM messages WHERE conversation_id = ?1 AND rowid >= ?2",
                params![conversation_id, rowid],
            )?;
            insert_message_row(&tx, &assistant)?;
            tx.execute(
                "UPDATE conversations SET updated_at = ?1 WHERE id = ?2",
                params![assistant.created_at, conversation_id],
            )?;
            tx.commit()?;
            fetch_summary(conn, &conversation_id)?
                .ok_or_else(|| AppError::NotFound("Conversation not found.".into()))
        })
        .await
    }

    /// Periodic snapshot while streaming. Missing rows (for example because the
    /// conversation was deleted mid-stream) are ignored.
    pub async fn update_message_content(
        &self,
        message_id: String,
        content: String,
        reasoning: String,
        usage: crate::Usage,
        updated_at: String,
    ) -> AppResult<()> {
        self.run(move |conn| {
            conn.execute(
                "UPDATE messages SET content = ?1, reasoning = ?2, updated_at = ?3, usage_json=?5 WHERE id = ?4",
                params![content, reasoning, updated_at, message_id,serde_json::to_string(&usage).map_err(|e|AppError::Storage(e.to_string()))?],
            )?;
            Ok(())
        })
        .await
    }

    /// Persist the terminal state of an assistant message and bump the
    /// conversation's recency timestamp.
    pub async fn finalize_message(&self, message: Message) -> AppResult<()> {
        self.run(move |conn| {
            let error_json = message
                .error
                .as_ref()
                .map(serde_json::to_string)
                .transpose()
                .map_err(|e| AppError::Storage(format!("cannot serialise message error: {e}")))?;
            let changed = conn.execute(
                "UPDATE messages
                 SET content = ?1, reasoning = ?2, status = ?3, provider_id = ?4,
                     model_id = ?5, error_json = ?6, updated_at = ?7, usage_json=?9
                 WHERE id = ?8",
                params![
                    message.content,
                    message.reasoning,
                    message.status.as_str(),
                    message.provider_id,
                    message.model_id,
                    error_json,
                    message.updated_at,
                    message.id,
                    serde_json::to_string(&message.usage)
                        .map_err(|e| AppError::Storage(e.to_string()))?,
                ],
            )?;
            if changed > 0 {
                conn.execute(
                    "UPDATE conversations SET updated_at = ?1 WHERE id = ?2",
                    params![message.updated_at, message.conversation_id],
                )?;
            }
            Ok(())
        })
        .await
    }
}

pub(crate) fn insert_message_row(conn: &Connection, message: &Message) -> AppResult<()> {
    let error_json = message
        .error
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| AppError::Storage(format!("cannot serialise message error: {e}")))?;
    conn.execute(
        "INSERT INTO messages (
             id, conversation_id, role, content, reasoning, status,
             provider_id, model_id, error_json, created_at, updated_at, attachments, usage_json
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            message.id,
            message.conversation_id,
            message.role.as_str(),
            message.content,
            message.reasoning,
            message.status.as_str(),
            message.provider_id,
            message.model_id,
            error_json,
            message.created_at,
            message.updated_at,
            serde_json::to_string(&message.attachments)
                .map_err(|e| AppError::Storage(e.to_string()))?,
            serde_json::to_string(&message.usage).map_err(|e| AppError::Storage(e.to_string()))?,
        ],
    )?;
    Ok(())
}

pub(crate) fn fetch_summary(
    conn: &Connection,
    conversation_id: &str,
) -> AppResult<Option<ConversationSummary>> {
    let sql = format!("{SUMMARY_SELECT} WHERE c.id = ?1");
    let summary = conn
        .query_row(&sql, params![conversation_id], summary_from_row)
        .optional()?;
    Ok(summary)
}

fn fetch_messages(conn: &Connection, conversation_id: &str) -> AppResult<Vec<Message>> {
    let sql =
        format!("{MESSAGE_SELECT} WHERE conversation_id = ?1 ORDER BY created_at ASC, rowid ASC");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![conversation_id], message_from_row)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

fn fetch_message(conn: &Connection, message_id: &str) -> AppResult<Option<Message>> {
    let sql = format!("{MESSAGE_SELECT} WHERE id = ?1");
    let message = conn
        .query_row(&sql, params![message_id], message_from_row)
        .optional()?;
    Ok(message)
}

fn summary_from_row(row: &Row<'_>) -> rusqlite::Result<ConversationSummary> {
    let preview: String = row.get(6)?;
    Ok(ConversationSummary {
        id: row.get(0)?,
        title: row.get(1)?,
        created_at: row.get(2)?,
        updated_at: row.get(3)?,
        model_override: row.get::<_, Option<String>>(7)?.zip(row.get(8)?),
        archived: row.get(9)?,
        tags: row.get(10)?,
        pinned: row.get::<_, i64>(4)? != 0,
        message_count: row.get::<_, i64>(5)?.max(0) as u64,
        preview: make_preview(&preview),
    })
}

fn message_from_row(row: &Row<'_>) -> rusqlite::Result<Message> {
    let role_raw: String = row.get(2)?;
    let role = Role::parse(&role_raw).ok_or_else(|| {
        rusqlite::Error::InvalidColumnType(2, "role".into(), rusqlite::types::Type::Text)
    })?;
    let status_raw: String = row.get(5)?;
    let status = MessageStatus::parse(&status_raw).ok_or_else(|| {
        rusqlite::Error::InvalidColumnType(5, "status".into(), rusqlite::types::Type::Text)
    })?;
    let error_json: Option<String> = row.get(8)?;
    let error = error_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<ErrorPayload>(raw).ok());
    Ok(Message {
        usage: serde_json::from_str(&row.get::<_, String>(12)?).unwrap_or_default(),
        attachments: serde_json::from_str(&row.get::<_, String>(11)?).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(11, rusqlite::types::Type::Text, Box::new(e))
        })?,
        id: row.get(0)?,
        conversation_id: row.get(1)?,
        role,
        content: row.get(3)?,
        reasoning: row.get(4)?,
        status,
        provider_id: row.get(6)?,
        model_id: row.get(7)?,
        error,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

/// Collapse whitespace and trim a preview to 140 characters on a char boundary.
pub fn make_preview(raw: &str) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let preview: String = chars.by_ref().take(140).collect();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{new_id, now_iso};

    fn message(conversation_id: &str, role: Role, content: &str, status: MessageStatus) -> Message {
        let now = now_iso();
        Message {
            usage: Default::default(),
            attachments: vec![],
            id: new_id(),
            conversation_id: conversation_id.to_string(),
            role,
            content: content.to_string(),
            reasoning: String::new(),
            status,
            provider_id: (role == Role::Assistant).then(|| "openai".to_string()),
            model_id: (role == Role::Assistant).then(|| "gpt-test".to_string()),
            error: None,
            created_at: now.clone(),
            updated_at: now,
        }
    }

    #[tokio::test]
    async fn conversation_lifecycle_and_truncation() {
        let db = Database::open_in_memory().await.unwrap();
        let cid = new_id();
        let first = message(&cid, Role::User, "Hello there", MessageStatus::Complete);
        let reply = message(&cid, Role::Assistant, "Hi!", MessageStatus::Complete);
        let summary = db
            .create_conversation_with_messages(
                cid.clone(),
                "Hello there".into(),
                first.clone(),
                reply.clone(),
            )
            .await
            .unwrap();
        assert!(summary.model_override.is_none());
        for provider in crate::providers::builtin::builtin_providers() {
            db.save_provider(provider, 0).await.unwrap();
        }
        let choice = Some(("openai".to_string(), "test".to_string()));
        db.set_model_override(cid.clone(), choice.clone())
            .await
            .unwrap();
        assert_eq!(
            db.get_summary(cid.clone()).await.unwrap().model_override,
            choice
        );
        assert!(db
            .set_model_override(cid.clone(), None)
            .await
            .unwrap()
            .model_override
            .is_none());
        assert_eq!(
            db.search_history("Hi".into()).await.unwrap(),
            vec![cid.clone()]
        );
        assert_eq!(summary.message_count, 2);
        assert_eq!(summary.preview, "Hi!");
        assert_eq!(db.list_conversations().await.unwrap().len(), 1);

        // Append a second turn.
        let user2 = message(&cid, Role::User, "Second question", MessageStatus::Complete);
        let reply2 = message(
            &cid,
            Role::Assistant,
            "Second answer",
            MessageStatus::Complete,
        );
        db.append_turn(cid.clone(), user2.clone(), reply2.clone())
            .await
            .unwrap();
        let detail = db.get_conversation(cid.clone()).await.unwrap();
        assert_eq!(detail.messages.len(), 4);

        // Edit the first user message: everything after it is replaced by placeholder.
        let placeholder = message(&cid, Role::Assistant, "", MessageStatus::Streaming);
        let (edited, summary) = db
            .replace_user_and_append(
                cid.clone(),
                first.id.clone(),
                "Edited hello".into(),
                placeholder.clone(),
                Some(("Hello there".into(), "Edited hello".into())),
            )
            .await
            .unwrap();
        assert_eq!(edited.content, "Edited hello");
        assert_eq!(summary.title, "Edited hello");
        let detail = db.get_conversation(cid.clone()).await.unwrap();
        assert_eq!(detail.messages.len(), 2);
        assert_eq!(detail.messages[0].content, "Edited hello");
        assert_eq!(detail.messages[1].id, placeholder.id);

        // A manually chosen title is not replaced when the expected title differs.
        let placeholder_again = message(&cid, Role::Assistant, "", MessageStatus::Streaming);
        db.replace_user_and_append(
            cid.clone(),
            first.id.clone(),
            "Edited again".into(),
            placeholder_again.clone(),
            Some(("Hello there".into(), "Stale auto title".into())),
        )
        .await
        .unwrap();
        let detail = db.get_conversation(cid.clone()).await.unwrap();
        assert_eq!(detail.conversation.title, "Edited hello");

        // Regenerate replaces the old assistant message.
        let retry = message(&cid, Role::Assistant, "", MessageStatus::Streaming);
        db.replace_assistant(cid.clone(), placeholder_again.id.clone(), retry.clone())
            .await
            .unwrap();
        let detail = db.get_conversation(cid.clone()).await.unwrap();
        assert_eq!(detail.messages.len(), 2);
        assert_eq!(detail.messages[1].id, retry.id);

        // Finalizing persists content, status, and preview.
        let mut done = retry.clone();
        done.content = "A complete answer.".into();
        done.status = MessageStatus::Complete;
        done.updated_at = now_iso();
        db.finalize_message(done).await.unwrap();
        let detail = db.get_conversation(cid.clone()).await.unwrap();
        assert_eq!(detail.messages[1].content, "A complete answer.");
        assert_eq!(detail.conversation.preview, "A complete answer.");

        // Pinning and renaming.
        let saved = db
            .organize(cid.clone(), "Work".into(), "design,research".into(), true)
            .await
            .unwrap();
        assert_eq!(
            db.search_history("resear".into()).await.unwrap(),
            vec![cid.clone()]
        );
        assert_eq!(
            db.search_history("Work".into()).await.unwrap(),
            vec![cid.clone()]
        );
        assert!(saved.archived);
        assert_eq!(saved.tags, "design,research");
        let before = db.get_conversation(cid.clone()).await.unwrap();
        let fork = db
            .branch(cid.clone(), before.messages[0].id.clone())
            .await
            .unwrap();
        let copy = db.get_conversation(fork.id.clone()).await.unwrap();
        assert_eq!(copy.messages.len(), 1);
        assert_ne!(copy.messages[0].id, before.messages[0].id);
        assert!(db
            .branch(fork.id.clone(), before.messages[0].id.clone())
            .await
            .is_err());
        db.delete_conversation(fork.id).await.unwrap();
        assert_eq!(
            db.get_conversation(cid.clone())
                .await
                .unwrap()
                .messages
                .len(),
            before.messages.len()
        );
        let pinned = db.set_conversation_pinned(cid.clone(), true).await.unwrap();
        assert!(pinned.pinned);
        let renamed = db
            .rename_conversation(cid.clone(), "Renamed".into())
            .await
            .unwrap();
        assert_eq!(renamed.title, "Renamed");

        // Cascade delete removes messages.
        db.delete_conversation(cid.clone()).await.unwrap();
        let err = db.get_conversation(cid).await.unwrap_err();
        assert!(matches!(err, AppError::NotFound(_)));
        assert_eq!(db.stats().await.unwrap().messages, 0);
    }

    #[tokio::test]
    async fn interrupted_messages_are_recovered() {
        let db = Database::open_in_memory().await.unwrap();
        let cid = new_id();
        let user = message(&cid, Role::User, "Hi", MessageStatus::Complete);
        let placeholder = message(&cid, Role::Assistant, "partial", MessageStatus::Streaming);
        db.create_conversation_with_messages(cid.clone(), "Hi".into(), user, placeholder.clone())
            .await
            .unwrap();
        let recovered = db.recover_interrupted_messages(now_iso()).await.unwrap();
        assert_eq!(recovered, 1);
        let detail = db.get_conversation(cid).await.unwrap();
        assert_eq!(detail.messages[1].status, MessageStatus::Interrupted);
        assert_eq!(detail.messages[1].content, "partial");
    }
}
