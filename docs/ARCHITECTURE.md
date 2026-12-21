# Architecture

Cairn is split into three layers with a strict dependency direction:

```
src/ (React UI)
   │  Tauri IPC (typed commands + `chat:event`)
   ▼
src-tauri/ (desktop shell — thin transport only)
   │  direct calls
   ▼
crates/cairn-core/ (all domain logic; zero Tauri dependencies)
```

`cairn-core` knows nothing about Tauri, windows, or the frontend. The desktop
shell forwards calls and stream events; a future local Web UI can expose the same
`AppService` over HTTP/SSE without reimplementing chat, provider, or storage
logic.

---

## 1. `cairn-core`

```
crates/cairn-core/src/
  lib.rs            Public re-exports
  error.rs          AppError, ErrorPayload, ErrorCode, ProviderErrorKind
  paths.rs          AppPaths { data_dir, db_path, log_dir }
  logging.rs        tracing subscriber: rotating file + stderr, secret redaction
  secrets.rs        SecretStore trait, KeyringSecretStore, key naming
  models/           Serializable domain types (provider, chat, settings, conversation)
  store/            SQLite access (mod, migrations, providers, conversations, settings)
  providers/        Adapter trait + openai.rs, anthropic.rs, gemini.rs, http.rs, sse.rs, builtin.rs
  service/          AppService facade: providers.rs, conversations.rs, chat.rs
```

### 1.1 Domain models (`models/`)

All IPC payloads use `camelCase` JSON. Key types:

- `ProviderConfig` — persisted provider: id, name, description, `format`, base
  URL, model list, `requiresApiKey`, `builtin`, `hasApiKey` (mirror flag only),
  `params`, `reasoning`, `headers`, `extraBody`, timestamps.
- `ProviderDraft` — editable form payload. `apiKey: Some(...)` sets/replaces the
  key, `clearApiKey: true` removes it, and both absent leaves it untouched.
- `GenerationParams` — `maxTokens`, `temperature`, `topP`, `streaming`,
  `maxTokensField` (`auto | max_tokens | max_completion_tokens`).
- `ReasoningConfig` — `mode` (`default | enabled | disabled`), `effort`
  (`low | medium | high`), `dialect` (`native | effort | openrouter`).
- `ConversationSummary`, `ConversationDetail`, `Message` (with `status`:
  `complete | streaming | stopped | interrupted | error`, and optional
  structured `error`), `Role`.
- `ChatStreamEvent` — `{ requestId, conversationId, messageId, type:
  delta|done|error, ... }` with delta channel `text | reasoning`, plus
  snapshot and terminal payloads.
- `AppSettings` — theme, active provider/model, sidebar width/collapsed,
  `sendShortcut`, system prompt, last conversation id, schema version info.
- `BootstrapPayload` — everything the UI needs at startup: providers, settings,
  conversation summaries.
- `Diagnostics` — version, paths, log directory, counts, platform info.
- `ConnectionTestResult` — latency, resolved model, endpoint, response preview.

### 1.2 Persistence (`store/`)

- SQLite via `rusqlite` (bundled, no system dependency), single
  `Arc<Mutex<Connection>>` guarded by async wrappers that run on
  `spawn_blocking`.
- WAL journal mode, foreign keys on, `PRAGMA user_version` schema migrations.
- Tables: `providers`, `conversations`, `messages`, `settings` (see
  `crates/cairn-core/migrations/` and `store/mod.rs`). Deleting a provider clears references to it in
  settings; deleting a conversation cascades to messages.
- Built-in providers are seeded on first open with `INSERT OR IGNORE`-style
  semantics so user edits survive restarts, and deleting a built-in is blocked
  by the service (they can be reset by editing).
- On startup, any assistant message left in `streaming` state from a crash or
  forced exit is marked `interrupted` with a recoverable error payload.

### 1.3 Secrets (`secrets.rs`)

- `SecretStore` trait (`set`, `get`, `delete`) with `KeyringSecretStore` for the
  OS vault and an in-memory store used in tests.
- Entry naming: service `dev.cairn.desktop`, account `provider:{id}`.
- The database stores only `has_api_key`. Keys are read on demand when a request
  or connection test runs and are never included in logs, errors, diagnostics,
  or IPC responses.
- If the OS vault is unavailable, the service returns a `secrets` error telling
  the user what failed instead of silently storing the key elsewhere.

### 1.4 Logging (`logging.rs`)

- `tracing` with an `EnvFilter` (`cairn_core=info,cairn_lib=info,warn` by
  default, overridable via `RUST_LOG`) writing to daily-rotating files in
  `logs/` and stderr.
- A redaction pass strips credential-like tokens (`sk-…`, `Bearer …`,
  `api_key=…`, etc.) from messages and HTTP error snippets before they reach
  logs or user-facing errors.

### 1.5 Provider adapters (`providers/`)

```
Provider (async_trait)
  ├─ stream(request) -> ProviderStream<AppResult<StreamChunk>>
  ├─ fetch_models(config, api_key) -> Vec<String>
  └─ test_connection(...)  (via a minimal non-streaming request)
```

- `ProviderRequest { config, api_key, model, system, messages, stream }`.
- `StreamChunk` is `Text(String) | Reasoning(String)`; adapters do all
  provider-specific parsing and emit normalised chunks.
- Shared HTTP layer (`http.rs`): timeouts for headers, non-stream totals,
  stream idle gaps, and model fetches; retry-after parsing; status and body
  classification; provider-specific error extraction; credential redaction;
  body size limits.
- SSE parser (`sse.rs`): incrementally handles arbitrary chunk boundaries,
  CRLF, comments, multi-line `data:`, UTF-8 split across packets, and flushes
  an unterminated final event.
- Details and protocol matrix: [PROVIDER_PROTOCOLS.md](PROVIDER_PROTOCOLS.md).

### 1.6 Service facade (`service/`)

`AppService` is `Clone` (cheap, `Arc` inside) and holds the database, paths,
secret store, and an active-generation registry.

**Providers**
- `list_providers`, `save_provider`, `delete_provider`, `test_provider`,
  `fetch_provider_models`.
- Validation and normalisation happen here (`prepare_draft`): name bounds, URL
  shape (http/https, no embedded credentials), forbidden/hop-by-hop headers,
  header name/value validity, extra body must be a JSON object, numeric ranges
  for sampling params, Anthropic thinking budget < max tokens, at least one
  model for save/test (fetch-models accepts an empty list).
- Base URLs are normalised per format so users can paste an endpoint or a root.

**Conversations & settings**
- `bootstrap`, `list_conversations`, `get_conversation`,
  `rename_conversation`, `set_conversation_pinned`, `delete_conversation`,
  `clear_conversations`, `update_settings`, `set_last_conversation`,
  `get_diagnostics`.
- Settings validation blocks oversized system prompts (max 12,000 characters)
  and dangling provider/model/conversation references.

**Chat** (`service/chat.rs`)
- Entry points: `start_chat`, `edit_and_resend`, `regenerate`, `stop_chat`.
- Lifecycle for a turn:
  1. Validate selection (provider exists, model in list, key present if
     required) and content.
  2. Persist the user message and an assistant placeholder with status
     `streaming` (for regeneration the previous assistant turn is replaced; for
     edit, everything after the edited user message is replaced).
  3. Build normalised history: drop empty assistant placeholders, merge
     consecutive same-role messages with blank lines, drop leading assistant
     messages, send only final assistant text.
  4. Resolve API key from the secret store and start the adapter stream.
  5. Emit `delta` events (`text` or `reasoning`) over a bounded channel; snapshot
     partial text/reasoning to SQLite at most every 700 ms.
  6. Finalise: `complete` (non-empty text required; an empty reply is an
     error), `stopped` (user cancellation keeps partial text), or `error`
     (keeps partial text and attaches an `ErrorPayload`).
- Cancellation uses `tokio_util::sync::CancellationToken` per active
  request id. `stop_chat` cancels and waits for the job to finalise.
- Mid-stream interruptions (provider error event, network drop, idle timeout)
  keep whatever was already generated, so the user can retry without losing
  output.
- The service has no transport dependency: events go into an `mpsc` channel
  that the transport pumps.

## 2. `src-tauri` (desktop shell)

- `src/lib.rs` initialises logging, paths (`app_data_dir`), keyring secrets, and
  `AppService`, then exposes Tauri commands that are one-to-one thin wrappers
  over `AppService` methods, converting `AppError` into `ErrorPayload`.
- Stream events from an active chat are forwarded to the webview as a single
  `chat:event` Tauri event.
- Non-service commands:
  - `open_external_url` validates with `url::Url` and allows only `http`,
    `https`, and `mailto`, rejecting whitespace/control characters, then uses
    `open::that_detached`.
  - `open_app_location` opens the app data directory with `open::that_detached`.
  - `log_frontend_event` records a bounded, redacted frontend log line.
- Window: 1380×880 (min 920×620), `decorations: false`, custom title bar.
- Security:
  - CSP restricts scripts/styles/fonts/images/connections; remote Markdown
    images are not loaded (blocked by CSP and rendered as a quiet note).
  - Capabilities (`capabilities/default.json`) grant only `core:default` plus
    window drag/minimize/maximize/close/is-maximized. No shell, filesystem, or
    dialog plugins are exposed to the webview.
  - No `opener` plugin: external links go through the validated Rust command.

## 3. Frontend (`src/`)

- **React 19 + TypeScript (strict, unused checks on) + Vite 8**, no component
  framework. State lives in a single Zustand store (`store/useCairn.ts`).
- **Bootstrap**: `App.tsx` calls `bootstrap`, applies the theme, registers one
  `chat:event` listener, and wires global hotkeys. Loading and fatal states are
  explicit screens. `main.tsx` wraps the app in an error boundary that logs a
  redacted crash line and offers reload.
- **Streaming state**: streams are keyed by conversation id. If a `chat:event`
  arrives before the corresponding `start_*` invoke resolves, events are
  buffered by message id and replayed once the start result arrives, so no
  initial tokens are lost. Snapshot events reconcile persisted partial content.
- **Selection reconciliation**: the active provider/model silently moves to the
  first ready provider when the current one is missing, has no models, or lacks
  a required key. The model picker shows setup guidance for providers that are
  not ready and jumps straight to Settings → Providers.
- **Composer**: auto-growing textarea, send/stop button, model picker popover
  with search and grouped provider list, configurable send shortcut, disabled
  with guidance when no provider is ready.
- **Messages**: user bubbles with edit-in-place and copy; assistant replies in
  an editorial serif prose style with collapsible amber reasoning panel,
  Markdown (GFM) rendered by `react-markdown`, code highlighting via
  `rehype-highlight`, per-block copy buttons, retry/regenerate and copy actions,
  and structured error cards with hints and actions.
- **Sidebar**: brand, new chat, search (`Ctrl+K`), date-grouped history with
  pin/rename/delete via context menu, settings button, drag-to-resize with
  persisted width, collapse mode, and an overlay drawer below 900 px.
- **Settings** (`components/settings/`): modal beneath the title bar with tabs
  General, Providers, Data & diagnostics, About. The Providers tab hosts the
  list + editor with unsaved-change confirmation when switching providers,
  creating a new one, or closing the modal. The editor supports connection
  details, key reveal/replace/remove, model chips and manual entry, fetching
  models with filter/select, sampling params, streaming toggle, max-token field
  override, reasoning controls with a live effective-request summary and
  Anthropic budget warning, header rows, and extra-body JSON validation.
- **Styling**: plain CSS with design tokens (`styles/tokens.css`), tokens keyed
  by `data-theme="light|dark"`. Fonts are self-hosted via `@fontsource-variable`:
  Newsreader (display/prose), Manrope (UI), JetBrains Mono (code). No CSS
  framework; animations are short and respect `prefers-reduced-motion`.
- **Error copy**: `lib/errors.ts` maps `ErrorCode` to friendly titles, hints,
  and actions; backend payloads remain the source of truth for the message.

## 4. Adding another provider format

1. Add a module in `crates/cairn-core/src/providers/` implementing the
   `Provider` trait (body building, stream interpretation, model listing).
2. Extend `ProviderFormat` in `models/provider.rs`, the adapter factory in
   `providers/mod.rs`, URL normalisation and defaults in the frontend
   (`lib/providers.ts`, `types.ts`), and the editor's format labels/hints.
3. Add protocol tests with recorded SSE payloads (see existing adapter tests).

Adding a new preset that speaks an existing format only requires a new entry
in `providers/builtin.rs` and a matching frontend tone mapping if desired.

## Phase 2 extensions

The [conversation guide](PHASE2.md) describes storage versions, limits and
verification. Core validates files on the blocking pool, normalizes document
text into user content, and passes image parts to protocol adapters. Preview
jobs have cancellation tokens. The desktop shell forwards the job ID.
`StreamChunk::Usage` carries optional input and output counts. Delta events
include the running usage snapshot, and terminal messages persist final usage.
The settings JSON stores reusable prompts with serde defaults for older rows.
Search queries are bound parameters using quoted prefix terms. SQLite triggers
maintain the FTS index in the same transaction as edits and deletions.
