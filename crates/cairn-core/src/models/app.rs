use serde::{Deserialize, Serialize};

use super::{AppSettings, ConversationSummary, ProviderConfig};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub tagline: String,
}

/// Everything the UI needs for its first paint, fetched in one IPC call.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapPayload {
    pub app: AppInfo,
    pub attachment_max: super::AttachmentLimits,
    pub attachment_defaults: super::AttachmentLimits,
    pub inline_rules: Vec<crate::providers::limits::InlineRule>,
    pub archive_bytes: usize,
    pub settings: AppSettings,
    pub providers: Vec<ProviderConfig>,
    pub conversations: Vec<ConversationSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    pub app: AppInfo,
    pub os: String,
    pub arch: String,
    pub data_dir: String,
    pub db_path: String,
    pub log_dir: String,
    pub conversation_count: u64,
    pub message_count: u64,
    pub provider_count: u64,
}
