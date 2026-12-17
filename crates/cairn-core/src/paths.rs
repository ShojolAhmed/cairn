//! Filesystem locations used by the shared backend.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub log_dir: PathBuf,
}

impl AppPaths {
    /// Build all paths from the platform-specific application data directory.
    pub fn from_data_dir(data_dir: PathBuf) -> Self {
        let db_path = data_dir.join("cairn.db");
        let log_dir = data_dir.join("logs");
        Self {
            data_dir,
            db_path,
            log_dir,
        }
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(&self.log_dir)?;
        Ok(())
    }

    pub fn log_dir(&self) -> &Path {
        &self.log_dir
    }
}
