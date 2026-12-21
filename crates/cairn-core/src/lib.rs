//! Cairn core: domain models, SQLite persistence, provider adapters, credential
//! storage, and chat orchestration.
//!
//! This crate has no dependency on Tauri. The desktop shell calls [`AppService`]
//! through thin commands, and the future local-network Web UI can expose the
//! same service through an HTTP/SSE transport without duplicating logic.

pub mod error;
pub mod logging;
pub mod models;
pub mod paths;
pub mod providers;
pub mod secrets;
pub mod service;
pub mod store;

pub use error::{
    AppError, AppResult, ErrorCode, ErrorDiagnostics, ErrorPayload, ProviderErrorKind,
};
pub use logging::{init_logging, LogGuard};
pub use models::*;
pub use paths::AppPaths;
pub use secrets::{KeyringSecretStore, SecretStore};
pub use service::AppService;

mod media;

// Count the same compact JSON bytes as reqwest without allocating a second buffer.
fn json_size(value: &impl serde::Serialize) -> AppResult<usize> {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 += buf.len();
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Counter(0);
    serde_json::to_writer(&mut count, value).map_err(|e| AppError::Storage(e.to_string()))?;
    Ok(count.0)
}
