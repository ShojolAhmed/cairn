//! Limits for inline chat requests, never inferred from a gateway's wire format.
use super::{anthropic, gemini, openai, ProviderRequest};
use crate::{AppError, AppResult, AttachmentLimits, ProviderFormat};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InlineRule {
    pub host: String,
    pub format: ProviderFormat,
    pub request_mb: usize,
    pub encoded_image_mb: Option<usize>,
}

// See docs/PHASE2.md for the corresponding API references. These are sizes
// of wire data, not raw file bytes. Google Files uploads are a different API.
pub fn rules() -> Vec<InlineRule> {
    use ProviderFormat::*;
    [
        ("api.openai.com", OpenAiChat, 512, None),
        ("api.anthropic.com", AnthropicMessages, 128, Some(10)),
        ("generativelanguage.googleapis.com", Gemini, 20, None),
        ("generativelanguage.googleapis.com", OpenAiChat, 20, None),
    ]
    .into_iter()
    .map(|(host, format, request_mb, encoded_image_mb)| InlineRule {
        host: host.into(),
        format,
        request_mb,
        encoded_image_mb,
    })
    .collect()
}

fn rule(request: &ProviderRequest) -> Option<InlineRule> {
    let url = url::Url::parse(&request.config.base_url).ok()?;
    let host = url.host_str()?.trim_end_matches('.');
    rules()
        .into_iter()
        .find(|r| r.host == host && r.format == request.config.format)
}

fn image_count_limit(host: &str, model: &str) -> Option<usize> {
    match host {
        "api.openai.com" => Some(1500),
        "api.anthropic.com" => {
            // The 200k context variants have a lower image count.
            let small = [
                "claude-3-",
                "claude-haiku-4-5",
                "claude-opus-4-1",
                "claude-opus-4-5",
                "claude-sonnet-4-5",
                "claude-sonnet-4-2025",
                "claude-opus-4-2025",
            ]
            .iter()
            .any(|prefix| model.starts_with(prefix))
                || matches!(model, "claude-opus-4" | "claude-sonnet-4");
            Some(if small { 100 } else { 600 })
        }
        "generativelanguage.googleapis.com" if model.starts_with("gemini-3") => Some(3000),
        "generativelanguage.googleapis.com" if model.starts_with("gemini-2.5-") => Some(3000),
        "generativelanguage.googleapis.com"
            if model.starts_with("gemini-2.0-") || model.starts_with("gemini-1.5-") =>
        {
            Some(3600)
        }
        _ => None,
    }
}

// Reject known text-only models, without blocking arbitrary local vision aliases.
fn text_only(model: &str) -> bool {
    let name = model.rsplit('/').next().unwrap_or(model);
    matches!(
        name.split(':').next(),
        Some("deepseek-r1" | "qwen2.5-coder")
    ) || matches!(
        name,
        "gpt-4" | "gpt-4-0613" | "o1-preview" | "llama3.2" | "llama3.1" | "llama3"
    ) || [
        "o3-mini",
        "o1-mini",
        "gpt-3.5-",
        "claude-2",
        "claude-instant",
        "llama3.2:",
        "llama3.1:",
        "llama3:",
        "text-embedding-",
        "gemini-embedding-",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
}

pub(crate) fn validate(request: &ProviderRequest) -> AppResult<()> {
    let images: Vec<_> = request
        .messages
        .iter()
        .flat_map(|m| &m.attachments)
        .filter(|a| a.mime.starts_with("image/"))
        .collect();
    let model = request.model.to_ascii_lowercase();
    if !images.is_empty() && text_only(&model) {
        return Err(AppError::Validation(format!(
            "{} does not accept images. Choose a vision model or start a chat without images.",
            request.model
        )));
    }
    let rule = rule(request)
        .filter(|r| !images.is_empty() || r.host != "generativelanguage.googleapis.com");
    let encoded: usize = images.iter().map(|a| a.data.len()).sum();
    if let Some(rule) = &rule {
        if let Some(count) = image_count_limit(&rule.host, model.trim_start_matches("models/")) {
            if images.len() > count {
                return Err(AppError::Validation(format!(
                    "{} accepts up to {count} images including chat history.",
                    request.model
                )));
            }
        }
        if let Some(mb) = rule.encoded_image_mb {
            for image in &images {
                if image.data.len() > mb * 1_000_000 {
                    return Err(AppError::Validation(format!(
                        "{} exceeds the {mb} MB Base64 image limit for {}.",
                        image.name, rule.host
                    )));
                }
                if images.len() > 20 && crate::media::longest_side(image)? > 3000 {
                    return Err(AppError::Validation("For chats with over 20 Claude images, keep each side within 3000 pixels or start a new chat.".into()));
                }
            }
        }
    }

    // Reject oversized histories before building a second representation.
    let minimum = encoded
        + request.system.len()
        + request
            .messages
            .iter()
            .map(|m| m.content.len())
            .sum::<usize>();
    let check = |size| {
        if let Some(r) = &rule {
            if size > r.request_mb * 1_000_000 {
                return Err(AppError::Validation(format!(
                    "{} limits the full inline request to {} MB including encoded images, instructions and history. Use smaller files or start a new chat.",
                    r.host, r.request_mb)));
            }
        }
        if size > AttachmentLimits::ENCODED_BYTES {
            return Err(AppError::Validation("This request exceeds the local 128 MiB memory budget for inline data. Use smaller files or start a new chat.".into()));
        }
        Ok(())
    };
    check(minimum)?;
    let body = match request.config.format {
        ProviderFormat::OpenAiChat => openai::build_body(request),
        ProviderFormat::AnthropicMessages => anthropic::build_body(request)?,
        ProviderFormat::Gemini => gemini::build_body(request),
    };
    check(crate::json_size(&body)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Attachment, ProviderMessage, ProviderRole};

    fn request(index: usize, model: &str, encoded: usize) -> ProviderRequest {
        ProviderRequest {
            config: super::super::builtin::builtin_providers().remove(index),
            model: model.into(),
            system: String::new(),
            api_key: None,
            stream: true,
            messages: vec![ProviderMessage {
                role: ProviderRole::User,
                content: "Describe".into(),
                attachments: vec![Attachment {
                    name: "image.png".into(),
                    mime: "image/png".into(),
                    text: None,
                    data: "A".repeat(encoded),
                }],
            }],
        }
    }

    #[test]
    fn checks_encoded_claude_limit_and_actual_host() {
        let mut req = request(1, "claude-haiku-4-5", 10_000_000);
        validate(&req).unwrap();
        req.messages[0].attachments[0].data.push_str("AAAA");
        assert!(validate(&req).is_err());
        req.config.base_url = "https://api.anthropic.com.gateway.example/v1".into();
        validate(&req).unwrap();
    }

    #[test]
    fn gemini_counts_json_overhead_and_all_turns() {
        let mut req = request(2, "gemini-2.5-flash", 9_999_980);
        validate(&req).unwrap();
        req.messages.push(req.messages[0].clone());
        assert!(validate(&req).unwrap_err().to_string().contains("20 MB"));
        req.config = super::super::builtin::builtin_providers().remove(0);
        req.model = "gpt-4o".into();
        // 25.5 MB raw across two turns, above both former local caps.
        req.messages[0].attachments[0].data = "A".repeat(28_000_000);
        req.messages[1].attachments[0].data = "A".repeat(6_000_000);
        validate(&req).unwrap();
        req.model = "o3-mini".into();
        assert!(validate(&req).is_err());
    }

    #[test]
    fn model_counts_and_unknown_gateway_aliases() {
        let mut req = request(1, "claude-haiku-4-5", 4);
        req.messages = vec![req.messages[0].clone(); 101];
        assert!(validate(&req)
            .unwrap_err()
            .to_string()
            .contains("100 images"));
        assert_eq!(
            image_count_limit("api.anthropic.com", "claude-opus-4-6"),
            Some(600)
        );
        req.config = super::super::builtin::builtin_providers().remove(4);
        req.model = "local-vision".into();
        validate(&req).unwrap();
        req.model = "llama3.2".into();
        assert!(validate(&req).is_err());
    }
}
