use std::collections::BTreeMap;

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::models::{GenerationParams, ProviderConfig, ProviderFormat, ReasoningConfig};

use super::Database;

const PROVIDER_SELECT: &str = r#"
    SELECT id, name, description, format, base_url, models_json, requires_api_key,
           is_builtin, has_api_key, params_json, reasoning_json, headers_json,
           extra_body_json, created_at, updated_at
    FROM providers
"#;

impl Database {
    pub async fn list_providers(&self) -> AppResult<Vec<ProviderConfig>> {
        self.run(|conn| {
            let sql = format!("{PROVIDER_SELECT} ORDER BY sort_order ASC, name COLLATE NOCASE ASC");
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([], provider_from_row)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
        .await
    }

    pub async fn get_provider(&self, id: String) -> AppResult<ProviderConfig> {
        self.run(move |conn| {
            fetch_provider(conn, &id)?
                .ok_or_else(|| AppError::NotFound("Provider not found.".into()))
        })
        .await
    }

    /// Insert a built-in provider only if it does not exist yet. Existing
    /// records are never overwritten, so user edits survive upgrades.
    pub async fn insert_provider_if_missing(
        &self,
        provider: ProviderConfig,
        sort_order: i64,
    ) -> AppResult<bool> {
        self.run(move |conn| {
            let exists: Option<i64> = conn
                .query_row(
                    "SELECT 1 FROM providers WHERE id = ?1",
                    params![provider.id],
                    |row| row.get(0),
                )
                .optional()?;
            if exists.is_some() {
                return Ok(false);
            }
            insert_provider(conn, &provider, sort_order)?;
            Ok(true)
        })
        .await
    }

    /// Insert or update a provider. `sort_order` only applies on insert.
    pub async fn save_provider(&self, provider: ProviderConfig, sort_order: i64) -> AppResult<()> {
        self.run(move |conn| {
            let models = to_json(&provider.models)?;
            let params_json = to_json(&provider.params)?;
            let reasoning_json = to_json(&provider.reasoning)?;
            let headers_json = to_json(&provider.headers)?;
            let extra_body_json = provider
                .extra_body
                .as_ref()
                .map(serde_json::to_string)
                .transpose()
                .map_err(|e| {
                    AppError::Storage(format!("cannot serialise provider settings: {e}"))
                })?;
            conn.execute(
                "INSERT INTO providers (
                     id, name, description, format, base_url, models_json, requires_api_key,
                     is_builtin, has_api_key, params_json, reasoning_json, headers_json,
                     extra_body_json, sort_order, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                 ON CONFLICT(id) DO UPDATE SET
                     name = excluded.name,
                     description = excluded.description,
                     format = excluded.format,
                     base_url = excluded.base_url,
                     models_json = excluded.models_json,
                     requires_api_key = excluded.requires_api_key,
                     has_api_key = excluded.has_api_key,
                     params_json = excluded.params_json,
                     reasoning_json = excluded.reasoning_json,
                     headers_json = excluded.headers_json,
                     extra_body_json = excluded.extra_body_json,
                     updated_at = excluded.updated_at",
                params![
                    provider.id,
                    provider.name,
                    provider.description,
                    provider.format.as_str(),
                    provider.base_url,
                    models,
                    i64::from(provider.requires_api_key),
                    i64::from(provider.builtin),
                    i64::from(provider.has_api_key),
                    params_json,
                    reasoning_json,
                    headers_json,
                    extra_body_json,
                    sort_order,
                    provider.created_at,
                    provider.updated_at,
                ],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn delete_provider(&self, id: String) -> AppResult<()> {
        self.run(move |conn| {
            conn.execute("DELETE FROM providers WHERE id = ?1", params![id])?;
            Ok(())
        })
        .await
    }
}

pub(crate) fn fetch_provider(conn: &Connection, id: &str) -> AppResult<Option<ProviderConfig>> {
    let sql = format!("{PROVIDER_SELECT} WHERE id = ?1");
    let provider = conn
        .query_row(&sql, params![id], provider_from_row)
        .optional()?;
    Ok(provider)
}

fn insert_provider(conn: &Connection, provider: &ProviderConfig, sort_order: i64) -> AppResult<()> {
    let models = to_json(&provider.models)?;
    let params_json = to_json(&provider.params)?;
    let reasoning_json = to_json(&provider.reasoning)?;
    let headers_json = to_json(&provider.headers)?;
    let extra_body_json = provider
        .extra_body
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| AppError::Storage(format!("cannot serialise provider settings: {e}")))?;
    conn.execute(
        "INSERT INTO providers (
             id, name, description, format, base_url, models_json, requires_api_key,
             is_builtin, has_api_key, params_json, reasoning_json, headers_json,
             extra_body_json, sort_order, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        params![
            provider.id,
            provider.name,
            provider.description,
            provider.format.as_str(),
            provider.base_url,
            models,
            i64::from(provider.requires_api_key),
            i64::from(provider.builtin),
            i64::from(provider.has_api_key),
            params_json,
            reasoning_json,
            headers_json,
            extra_body_json,
            sort_order,
            provider.created_at,
            provider.updated_at,
        ],
    )?;
    Ok(())
}

fn to_json<T: serde::Serialize>(value: &T) -> AppResult<String> {
    serde_json::to_string(value)
        .map_err(|e| AppError::Storage(format!("cannot serialise provider settings: {e}")))
}

fn provider_from_row(row: &Row<'_>) -> rusqlite::Result<ProviderConfig> {
    let format_raw: String = row.get(3)?;
    let format = ProviderFormat::parse(&format_raw).ok_or_else(|| {
        rusqlite::Error::InvalidColumnType(3, "format".into(), rusqlite::types::Type::Text)
    })?;
    let models_json: String = row.get(5)?;
    let params_json: String = row.get(9)?;
    let reasoning_json: String = row.get(10)?;
    let headers_json: String = row.get(11)?;
    let extra_body_json: Option<String> = row.get(12)?;

    let models: Vec<String> = serde_json::from_str(&models_json).unwrap_or_default();
    let params: GenerationParams = serde_json::from_str(&params_json).unwrap_or_default();
    let reasoning: ReasoningConfig = serde_json::from_str(&reasoning_json).unwrap_or_default();
    let headers: BTreeMap<String, String> = serde_json::from_str(&headers_json).unwrap_or_default();
    let extra_body: Option<Value> = extra_body_json
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok());

    Ok(ProviderConfig {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        format,
        base_url: row.get(4)?,
        models,
        requires_api_key: row.get::<_, i64>(6)? != 0,
        builtin: row.get::<_, i64>(7)? != 0,
        has_api_key: row.get::<_, i64>(8)? != 0,
        params,
        reasoning,
        headers,
        extra_body,
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        now_iso, MaxTokensField, ReasoningDialect, ReasoningEffort, ReasoningMode,
    };

    fn config(id: &str) -> ProviderConfig {
        let now = now_iso();
        ProviderConfig {
            id: id.into(),
            name: "Test".into(),
            description: "Test provider".into(),
            format: ProviderFormat::OpenAiChat,
            base_url: "https://example.test/v1".into(),
            models: vec!["model-a".into()],
            requires_api_key: true,
            builtin: false,
            has_api_key: false,
            params: GenerationParams {
                max_tokens: Some(2048),
                temperature: Some(0.7),
                top_p: Some(0.9),
                streaming: true,
                max_tokens_field: MaxTokensField::MaxCompletionTokens,
            },
            reasoning: ReasoningConfig {
                mode: ReasoningMode::Enabled,
                effort: ReasoningEffort::High,
                dialect: ReasoningDialect::Effort,
            },
            headers: BTreeMap::from([("X-Test".into(), "yes".into())]),
            extra_body: Some(serde_json::json!({ "enable_thinking": false })),
            created_at: now.clone(),
            updated_at: now,
        }
    }

    #[tokio::test]
    async fn provider_round_trip_and_missing_guard() {
        let db = Database::open_in_memory().await.unwrap();
        let original = config("custom-1");
        assert!(db
            .insert_provider_if_missing(original.clone(), 100)
            .await
            .unwrap());
        let mut edited = original.clone();
        edited.name = "Edited".into();
        edited.has_api_key = true;
        assert!(!db
            .insert_provider_if_missing(edited.clone(), 1)
            .await
            .unwrap());

        db.save_provider(edited.clone(), 100).await.unwrap();
        let loaded = db.get_provider("custom-1".into()).await.unwrap();
        assert_eq!(loaded.name, "Edited");
        assert!(loaded.has_api_key);
        assert_eq!(loaded.reasoning, edited.reasoning);
        assert_eq!(loaded.extra_body, edited.extra_body);
        assert_eq!(
            loaded.headers.get("X-Test").map(String::as_str),
            Some("yes")
        );

        db.delete_provider("custom-1".into()).await.unwrap();
        assert!(matches!(
            db.get_provider("custom-1".into()).await.unwrap_err(),
            AppError::NotFound(_)
        ));
    }
}
