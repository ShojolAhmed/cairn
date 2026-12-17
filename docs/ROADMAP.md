# Roadmap

Phase 1 is complete. The phases below are directional, not commitments; each
one builds on `cairn-core` so new capabilities work across every transport.

## Phase 1 — Foundation (shipped)

- Desktop shell with custom chrome, themes, responsive sidebar, hotkeys
- Provider configuration: OpenAI, Anthropic, Gemini, OpenRouter, Ollama, and
  advanced custom OpenAI-compatible providers (headers, extra body, reasoning
  dialect, token-field override, connection test, model fetch)
- Streaming chat with persistent conversations, Markdown + highlighted code,
  reasoning display, edit/resend, regenerate, stop, retry, structured errors
- Reliability: central error model, timeouts, rate-limit handling, interruption
  recovery, rotating logs with redaction, OS-vault secrets
- Settings: general, providers, data & diagnostics, about

## Phase 2 — Richer conversations (planned)

- Message attachments (images and documents) with provider-specific encoding
  and size limits
- Per-conversation model/provider overrides and conversation branching
- Conversation export (Markdown/JSON) and import
- Prompt library and reusable system-prompt presets
- Full-text search across message bodies (SQLite FTS5)
- Incremental token/usage accounting surfaced per message

## Phase 3 — Tools & memory (planned)

- Local tool calling framework with explicit per-tool permissions and an
  approval UI before any side effect
- Optional retrieval over user-selected local folders with a local embedding
  provider and transparent citations
- Scheduled or templated prompts
- Plugin/adapter API for community provider formats

## Phase 4 — Local-network Web UI (planned)

- Axum HTTP + SSE server exposing the same `AppService` and `ChatStreamEvent`
  stream
- Pairing flow, local-only binding by default, optional TLS for LAN access
- Shared conversation history between desktop and browser clients with
  conflict-safe stream ownership
- Fine-grained permission model for remote clients

## Ongoing

- Provider catalog updates (new models and presets) as vendors ship them
- Additional protocol adapters driven by demand (for example native
  OpenAI Responses API)
- Automated UI and end-to-end tests on Windows, macOS, and Linux
- Signed installers and auto-update channel
