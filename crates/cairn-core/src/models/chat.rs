use serde::{Deserialize, Serialize};

use crate::error::ErrorPayload;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "user" => Some(Self::User),
            "assistant" => Some(Self::Assistant),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MessageStatus {
    Complete,
    Streaming,
    Stopped,
    Error,
    Interrupted,
}

impl MessageStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Streaming => "streaming",
            Self::Stopped => "stopped",
            Self::Error => "error",
            Self::Interrupted => "interrupted",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "complete" => Some(Self::Complete),
            "streaming" => Some(Self::Streaming),
            "stopped" => Some(Self::Stopped),
            "error" => Some(Self::Error),
            "interrupted" => Some(Self::Interrupted),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    #[serde(default)]
    pub usage: Usage,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    pub id: String,
    pub conversation_id: String,
    pub role: Role,
    pub content: String,
    pub reasoning: String,
    pub status: MessageStatus,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub error: Option<ErrorPayload>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSummary {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub model_override: Option<(String, String)>,
    pub archived: bool,
    pub tags: String,
    pub pinned: bool,
    pub message_count: u64,
    /// Short plain-text preview of the newest message, if any.
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConversationDetail {
    pub conversation: ConversationSummary,
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartChatInput {
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub conversation_id: Option<String>,
    pub content: String,
    pub provider_id: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditAndResendInput {
    pub conversation_id: String,
    pub user_message_id: String,
    pub content: String,
    pub provider_id: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegenerateInput {
    pub conversation_id: String,
    pub assistant_message_id: String,
    pub provider_id: String,
    pub model: String,
}

/// Returned immediately when a generation is accepted.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatStartResult {
    pub request_id: String,
    pub conversation_id: String,
    /// The newly created user message (`None` when regenerating).
    pub user_message: Option<Message>,
    /// The assistant placeholder that incremental events will fill in.
    pub assistant_message: Message,
    pub conversation: ConversationSummary,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeltaChannel {
    Text,
    Reasoning,
}

/// Transport-neutral stream event. A Tauri command forwards these as
/// `chat:event`; a future HTTP server can forward the same payloads as SSE.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatStreamEvent {
    pub request_id: String,
    pub conversation_id: String,
    pub message_id: String,
    #[serde(flatten)]
    pub payload: ChatEventPayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatEventPayload {
    Delta {
        usage: Usage,
        channel: DeltaChannel,
        delta: String,
    },
    Done {
        message: Message,
        conversation: ConversationSummary,
    },
    Error {
        error: ErrorPayload,
        message: Message,
        conversation: ConversationSummary,
    },
}

/// In-process handle returned by the chat service. The caller owns the event
/// receiver and forwards events to its own transport.
pub struct ChatStreamHandle {
    pub start: ChatStartResult,
    pub events: tokio::sync::mpsc::Receiver<ChatStreamEvent>,
    pub cancel: tokio_util::sync::CancellationToken,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    #[serde(default)]
    pub text: Option<String>,
    pub name: String,
    pub mime: String,
    pub data: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub estimate: u64,
}
