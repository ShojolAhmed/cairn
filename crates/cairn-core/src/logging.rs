//! Logging setup. Logs go to a daily rolling file in the app data directory
//! (and to stderr in debug builds). Callers must never log credentials,
//! request headers, or raw request bodies.

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::filter::EnvFilter;
use tracing_subscriber::prelude::*;

use crate::error::{AppError, AppResult};

/// Keeps the non-blocking log writer alive for the lifetime of the app.
pub struct LogGuard {
    _guard: WorkerGuard,
}

pub fn init_logging(log_dir: &Path, debug_stderr: bool) -> AppResult<LogGuard> {
    std::fs::create_dir_all(log_dir)
        .map_err(|e| AppError::Internal(format!("cannot create log directory: {e}")))?;

    let file_appender = tracing_appender::rolling::daily(log_dir, "cairn.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("cairn_core=info,cairn_lib=info,warn"));

    let file_layer = tracing_subscriber::fmt::layer()
        .with_writer(non_blocking)
        .with_ansi(false)
        .with_target(false);

    // Only one global subscriber may be installed per process (tests may call
    // the app initialiser more than once in the same binary).
    let result = if debug_stderr {
        tracing_subscriber::registry()
            .with(filter)
            .with(file_layer)
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(std::io::stderr)
                    .with_target(false),
            )
            .try_init()
    } else {
        tracing_subscriber::registry()
            .with(filter)
            .with(file_layer)
            .try_init()
    };

    if let Err(error) = result {
        tracing::debug!(%error, "global tracing subscriber was already installed");
    }

    Ok(LogGuard { _guard: guard })
}
