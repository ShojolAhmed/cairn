# Roadmap

Phase 1 is complete. The phases below are directional, not commitments; each
one builds on `cairn-core` so new capabilities work across every transport.

## Architectural guardrails

These extend the decisions in [DECISIONS.md](DECISIONS.md) and
[ARCHITECTURE.md](ARCHITECTURE.md) and apply to every phase:

- Domain logic and state stay in `cairn-core` (`AppService` plus focused
  service modules). Tauri commands and the future Axum handlers stay thin:
  validate input, call core, map `AppError` to `ErrorPayload`, and forward
  events.
- New streaming and approval flows use transport-neutral core types so desktop
  IPC and the Web UI's SSE stream behave identically. Long-running work (tools,
  indexing, generation, automation) is cancellable and bounded, and database
  work stays behind the existing async wrappers.
- Schema changes are additive SQLite migrations. Attachments, extracted text,
  indexes, and generated files live in the app data directory with metadata in
  SQLite; provider, embedding, and MCP credentials stay in the OS vault.
- Tools never run in the webview. Filesystem, terminal, script, and MCP
  execution lives in Rust behind explicit per-tool permissions, scoped roots,
  approval prompts, timeouts, output limits, and redacted logs.
- Provider wire differences stay inside adapters. Attachments, tool calls, and
  tool results join the normalised provider request/stream types without
  leaking vendor formats into core or the UI.
- Phase dependencies: Phase 2 extraction and full-text search feed project
  collections and RAG; Phase 3's tool registry and permission checks are reused
  by MCP, projects, automation, and remote clients; Phase 4's remote permission
  model must cover the tools and projects added in later phases.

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

## Phase 2 — Richer conversations (implemented, manual Windows checks pending)

- [x] Drag images and documents into chat or select multiple files with the
  paperclip. Both paths share cancellable previews and attachment limits.
- [x] Configurable image and document sizes, image dimensions, file count
  and combined size. Check the encoded request including history against
  endpoint and model restrictions and a local memory budget. JSON transfer
  has a separate 256 MiB budget and preserves original files.
- [x] PNG, JPEG and WebP attachments with model checks, size limits and
  protocol-specific encoding. Custom vision model recognition is limited.
- [x] Preview and extract UTF-8 text, Markdown, PDF and Word DOCX body text.
  Scans require external OCR. Encrypted or unreadable files return errors.
- [x] Per-chat model/provider overrides and independent branches through a reply.
- [x] Archive, tags, confirmed archive cleanup, pin, rename and delete.
- [x] Markdown and JSON export, validated Cairn JSON import.
- [x] SQLite FTS5 over titles, tags, message content, model/provider IDs,
  filenames and extracted text.
- [x] Reusable composer prompts and global system-prompt presets.
- [x] Incremental reply estimates and provider-reported usage where available.

Verified streaming vision and usage on one live Anthropic-compatible gateway.
Windows WebView2 tests exercised file inputs, invalid and valid imports, and
separate JSON and Markdown downloads checked on disk. Both JSON directions
enforce the same 1–10,000 message range.

Manual checks remain for the native file dialogs, consecutive export clicks,
Explorer drag-and-drop and mixed-DPI monitor transitions. See the
[Phase 2 checklist](PHASE2.md#manual-checks-still-needed).

## Phase 3 — Tools & integrations (planned)

- Local tool-calling framework with explicit per-tool permissions and approval
  UI before any side effect
- Practical filesystem tools within user-approved roots: list, read, search,
  and optional gated write/edit, with path-traversal protection and clear
  capability scopes
- Directory searching across approved folders (filename and content search
  with ignore rules, bounded results, and path filters)
- Terminal execution with explicit working directory, environment, streaming
  output, cancellation, timeouts, and approval for commands
- Script execution for workspace/user scripts (for example Node, Python, or
  shell scripts) with captured stdout/stderr/exit status, cancellation, and the
  same approval and permission boundaries
- MCP client integration for stdio and HTTP MCP servers: discover tools,
  resources, and prompts, expose tools through the same registry and approval
  layer, manage server lifecycle and timeouts, and keep MCP credentials in the
  OS vault
- Plugin/adapter API for community provider formats

## Phase 4 — Local-network Web UI (planned)

- Axum HTTP + SSE server exposing the same `AppService` and
  `ChatStreamEvent` stream, plus transport-neutral tool/approval events as
  those land
- Pairing flow and session authentication, local-only binding by default, and
  optional TLS for LAN access
- Shared conversation history between desktop and browser clients with
  conflict-safe stream ownership
- Fine-grained permission model for remote clients, covering conversations,
  projects, tools, and settings, with explicit revocation

## Phase 5 — Projects & knowledge management (planned)

- Project workspaces grouping conversations, instructions, files/folders, and
  defaults (provider/model and system prompt)
- Project-specific context injected into chats: project instructions, selected
  files/folders, and notes, with visibility into what context was included
- Document collections per project: add or sync files/folders, track extraction
  and indexing status, re-index or remove sources, and keep links to originals
- Optional retrieval (RAG) over user-selected local folders and project
  document collections with a local embedding provider and transparent
  citations back to source files
- Project-aware search across conversations, attachments, and knowledge
  collections, building on Phase 2 extraction/FTS5 and Phase 3 file tools
- Project-scoped tool permissions, approved roots, and optional default MCP
  servers

## Phase 6 — Document generation, agentic workflows & automation (future)

- Document generation for PDF, DOCX, PPTX, and XLSX from structured chat
  output and reusable templates, with preview and save into an approved
  workspace location
- Agentic workflows over Phase 3 tools and Phase 5 project knowledge:
  multi-step plans with visible steps, approval pauses before side effects,
  cancellation/resume, and step or budget limits
- Reusable workflow definitions binding prompts, models, project context, and
  allowed tools
- Automation with scheduled or templated prompts and workflow runs, including
  permission checks, run history, failure reporting, and approval rules for any
  side effects

## Ongoing

- Provider catalog updates (new models and presets) as vendors ship them
- Additional protocol adapters driven by demand (for example native OpenAI
  Responses API)
- Automated UI and end-to-end tests on Windows, macOS, and Linux
- Signed installers and auto-update channel
- Security and permission regression tests for tools, MCP servers, projects,
  and remote access
- Performance checks for long conversations, indexing, and large projects
