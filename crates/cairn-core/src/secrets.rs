//! API-key storage abstraction.
//!
//! Production builds store credentials in the operating system's credential
//! vault (Windows Credential Manager, macOS Keychain, Secret Service on Linux).
//! Tests use an in-memory implementation. API keys never enter SQLite or logs.

use async_trait::async_trait;

use crate::error::{AppError, AppResult};

#[async_trait]
pub trait SecretStore: Send + Sync {
    async fn get(&self, key: &str) -> AppResult<Option<String>>;
    async fn set(&self, key: &str, value: &str) -> AppResult<()>;
    async fn delete(&self, key: &str) -> AppResult<()>;
}

/// Keyring-backed store. Each provider gets one credential entry.
pub struct KeyringSecretStore {
    service: String,
}

impl KeyringSecretStore {
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }
}

#[async_trait]
impl SecretStore for KeyringSecretStore {
    async fn get(&self, key: &str) -> AppResult<Option<String>> {
        let service = self.service.clone();
        let key = key.to_string();
        tokio::task::spawn_blocking(move || {
            let entry = keyring::Entry::new(&service, &key)
                .map_err(|e| AppError::Secrets(e.to_string()))?;
            match entry.get_password() {
                Ok(value) => Ok(Some(value)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(error) => Err(AppError::Secrets(error.to_string())),
            }
        })
        .await
        .map_err(|e| AppError::Secrets(format!("credential task failed: {e}")))?
    }

    async fn set(&self, key: &str, value: &str) -> AppResult<()> {
        let service = self.service.clone();
        let key = key.to_string();
        let value = value.to_string();
        tokio::task::spawn_blocking(move || {
            let entry = keyring::Entry::new(&service, &key)
                .map_err(|e| AppError::Secrets(e.to_string()))?;
            entry
                .set_password(&value)
                .map_err(|e| AppError::Secrets(e.to_string()))
        })
        .await
        .map_err(|e| AppError::Secrets(format!("credential task failed: {e}")))?
    }

    async fn delete(&self, key: &str) -> AppResult<()> {
        let service = self.service.clone();
        let key = key.to_string();
        tokio::task::spawn_blocking(move || {
            let entry = keyring::Entry::new(&service, &key)
                .map_err(|e| AppError::Secrets(e.to_string()))?;
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(error) => Err(AppError::Secrets(error.to_string())),
            }
        })
        .await
        .map_err(|e| AppError::Secrets(format!("credential task failed: {e}")))?
    }
}

/// Credential key used for a provider record.
pub fn provider_secret_key(provider_id: &str) -> String {
    format!("provider:{provider_id}")
}

#[cfg(test)]
pub struct MemorySecretStore {
    values: std::sync::Mutex<std::collections::HashMap<String, String>>,
}

#[cfg(test)]
impl Default for MemorySecretStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
impl MemorySecretStore {
    pub fn new() -> Self {
        Self {
            values: std::sync::Mutex::new(std::collections::HashMap::new()),
        }
    }
}

#[cfg(test)]
#[async_trait]
impl SecretStore for MemorySecretStore {
    async fn get(&self, key: &str) -> AppResult<Option<String>> {
        Ok(self.values.lock().unwrap().get(key).cloned())
    }

    async fn set(&self, key: &str, value: &str) -> AppResult<()> {
        self.values
            .lock()
            .unwrap()
            .insert(key.to_string(), value.to_string());
        Ok(())
    }

    async fn delete(&self, key: &str) -> AppResult<()> {
        self.values.lock().unwrap().remove(key);
        Ok(())
    }
}
