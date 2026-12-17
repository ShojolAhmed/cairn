//! Shared domain models. All types serialise as camelCase for the frontend.

mod app;
mod chat;
mod provider;
mod settings;

pub use app::*;
pub use chat::*;
pub use provider::*;
pub use settings::*;

use chrono::{SecondsFormat, Utc};
use uuid::Uuid;

/// Generate a new opaque identifier for domain records.
pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}

/// Current UTC time in a lexicographically sortable ISO-8601 format.
pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}
