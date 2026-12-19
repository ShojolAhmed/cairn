//! SQLite persistence. A single connection guarded by a mutex is enough for a
//! desktop assistant; every operation runs on Tokio's blocking pool so network
//! streaming tasks never block on disk I/O.

mod conversations;
mod providers;
mod settings;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::Connection;

use crate::error::{AppError, AppResult};

const MIGRATIONS: &[(u32, &str)] = &[
    (1, include_str!("../../migrations/0001_init.sql")),
    (2, include_str!("../../migrations/0002_model.sql")),
    (3, include_str!("../../migrations/0003_organization.sql")),
    (4, include_str!("../../migrations/0004_attachments.sql")),
    (5, include_str!("../../migrations/0005_search.sql")),
    (6, include_str!("../../migrations/0006_usage.sql")),
];

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

#[derive(Debug, Clone, Default)]
pub struct DatabaseStats {
    pub conversations: u64,
    pub messages: u64,
    pub providers: u64,
}

impl Database {
    /// Open (or create) the database file, configure it, and run migrations.
    pub async fn open(path: &Path) -> AppResult<Self> {
        let path = path.to_path_buf();
        let conn = tokio::task::spawn_blocking(move || -> AppResult<Connection> {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| AppError::Storage(format!("cannot create data directory: {e}")))?;
            }
            let mut conn = Connection::open(&path)?;
            configure(&conn, true)?;
            migrate(&mut conn)?;
            Ok(conn)
        })
        .await
        .map_err(|e| AppError::Storage(format!("database open task failed: {e}")))??;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// In-memory database used by tests.
    #[cfg(test)]
    pub async fn open_in_memory() -> AppResult<Self> {
        let mut conn = Connection::open_in_memory()?;
        configure(&conn, false)?;
        migrate(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Run a closure with exclusive access on Tokio's blocking pool.
    pub(crate) async fn run<T, F>(&self, operation: F) -> AppResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> AppResult<T> + Send + 'static,
    {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || {
            let mut guard = conn
                .lock()
                .map_err(|_| AppError::Storage("database lock was poisoned".into()))?;
            operation(&mut guard)
        })
        .await
        .map_err(|e| AppError::Storage(format!("database task failed: {e}")))?
    }

    /// Aggregate counts for the diagnostics screen.
    pub async fn stats(&self) -> AppResult<DatabaseStats> {
        self.run(|conn| {
            let count = |table: &str| -> AppResult<u64> {
                let sql = format!("SELECT COUNT(*) FROM {table}");
                let value: i64 = conn.query_row(&sql, [], |row| row.get(0))?;
                Ok(value.max(0) as u64)
            };
            Ok(DatabaseStats {
                conversations: count("conversations")?,
                messages: count("messages")?,
                providers: count("providers")?,
            })
        })
        .await
    }
}

fn configure(conn: &Connection, on_disk: bool) -> AppResult<()> {
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    if on_disk {
        // WAL improves resilience and lets reads proceed while a write commits.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
    }
    Ok(())
}

fn migrate(conn: &mut Connection) -> AppResult<()> {
    let current: u32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    for (version, sql) in MIGRATIONS {
        if current < *version {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", *version)?;
            tx.commit()?;
            tracing::info!(version, "applied database migration");
        }
    }
    Ok(())
}
