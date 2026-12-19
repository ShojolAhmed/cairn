# Design decisions

Short architecture decision records. Each entry states the context, the choice,
and the consequences accepted.

---

## D1. Pure-Rust core crate separate from the desktop shell

**Context.** Cairn must eventually offer a local-network Web UI (and possibly
other transports) without duplicating chat, provider, or storage logic.

**Decision.** All domain logic lives in `crates/cairn-core` (`AppService`).
`src-tauri` is a thin transport that converts `AppError` into `ErrorPayload`
and forwards `ChatStreamEvent`s. Core has no Tauri imports.

**Consequences.** A future Axum server can reuse `AppService` and stream the
same events over SSE. The desktop shell stays small. Slight extra ceremony for
new commands (service method + command wrapper).

## D2. Tauri 2 + React/TypeScript/Vite, no UI framework

**Context.** Commercial-quality UI, smooth animation, a custom design language,
and a small dependency budget.

**Decision.** Tauri 2 for the native shell and WebView2; React 19, strict
TypeScript, and Vite 8 on the frontend. Styling is hand-written CSS driven by
design tokens (`styles/tokens.css`); state is a single Zustand store. Markdown
uses `react-markdown` + `remark-gfm` + `rehype-highlight`.

**Consequences.** Full control over the visual language and small runtime
surface. Components and CSS are ours to maintain. Vite 8 no longer bundles
esbuild, so minification uses the default Oxc minifier.

## D3. SQLite via bundled `rusqlite`

**Decision.** Local SQLite file (`cairn.db`), WAL mode, foreign keys, schema
migrations keyed on `PRAGMA user_version`. One `Mutex<Connection>` accessed
through `spawn_blocking` async wrappers.

**Consequences.** Zero external services; the whole workspace is one portable
folder. A single connection serialises writes, which is ample for a
single-user desktop app. Streaming writes are throttled (snapshots every
700 ms) rather than written per token.

## D4. API keys in the OS credential vault only

**Decision.** Keys live in the platform vault through `keyring`
(Windows Credential Manager, macOS Keychain, Linux Secret Service), keyed
`provider:{id}` under service `dev.cairn.desktop`. The database stores a
boolean `has_api_key` mirror. Keys are read only for outbound requests and are
excluded from logs, diagnostics, errors, and IPC return values.

**Consequences.** Backups of `cairn.db` contain no secrets. Users must re-enter
keys after moving machines. If the vault is unavailable, saving a key surfaces
a clear error instead of falling back to plaintext.

## D5. Provider = configuration + one of three protocol adapters

**Decision.** Model a provider as data (`format`, base URL, models, params,
reasoning, headers, extra body) plus one adapter for `openai_chat`,
`anthropic_messages`, or `gemini`. Built-ins are ordinary rows seeded at first
run; custom providers use the same editor and adapters. Adapters stream
normalised `Text`/`Reasoning` chunks.

**Consequences.** New OpenAI-compatible gateways are pure configuration. A
new wire format requires a new adapter module and small frontend enum/label
additions. Provider quirks are contained in adapters.

## D6. Reasoning as three orthogonal controls

**Decision.** `mode` (default/enabled/disabled), `effort`
(low/medium/high), and `dialect` (native/effort/openrouter) describe intent;
each adapter maps them to its protocol. Anthropic/Gemini translate effort into
token budgets; OpenAI-compatible providers choose between `reasoning_effort`
and OpenRouter's `reasoning` object; "native" sends nothing and leaves
gateway-specific switches to `extraBody`.

**Consequences.** One UI works across providers, and advanced users can still
send arbitrary fields. Anthropic's constraint (`max_tokens` must exceed the
thinking budget) is validated in the service and warned about in the editor.
If a gateway uses a new reasoning dialect, users can fall back to `native` +
extra body without waiting for an app update.

## D7. Token-limit field selection

**Decision.** Some OpenAI models reject `max_tokens` in favour of
`max_completion_tokens`, while most compatible gateways expect `max_tokens`.
`maxTokensField: auto` sends `max_completion_tokens` only for the built-in
OpenAI provider and `max_tokens` for everything else; users can override the
field per provider.

**Consequences.** Sensible defaults without a model-capability database, and an
escape hatch for gateways that follow the newer convention.

## D8. Service-owned chat lifecycle, transport-neutral events

**Decision.** `ChatService` persists the turn and placeholder before calling
the provider, emits `delta` / snapshot / terminal events over a channel, and
owns cancellation and finalisation. Transports only forward events. Mid-stream
failures keep partial text and attach a structured error; stopped generations
are kept as `stopped`; an empty successful reply is treated as an error.
On startup, stale `streaming` messages become `interrupted`.

**Consequences.** Consistent behaviour across transports and robust recovery
from crashes or network drops. Clients must tolerate snapshot events and
out-of-order arrival relative to the start response. The frontend buffers early
events by message id until the start call resolves. Editing the opening message
refreshes the auto-generated title in the same transaction, but only while the
title still matches the previous heuristic value, so a manual rename is never
overwritten.

## D9. History normalisation before every request

**Decision.** Build provider history by dropping empty assistant placeholders,
merging consecutive same-role messages with blank lines, dropping leading
assistant messages, and sending only final assistant text (never reasoning).

**Consequences.** Failed/stopped turns and consecutive user turns do not create
invalid message sequences (Anthropic is strict about role alternation and empty
content). History remains provider-portable. Reasoning is kept for display in
the UI and database, not replayed to the model.

## D10. Central error model

**Decision.** One `AppError` enum in core; `ErrorPayload` with a stable
`code`, human `message`, `retryable`, optional `retryAfterSecs`, `providerId`,
HTTP `status`, and optional redacted `diagnostics`. Provider adapters classify
failures into `ProviderErrorKind`; HTTP bodies are parsed per format, redacted,
and mapped to actionable copy. The frontend adds titles, hints, and action
buttons by code.

**Consequences.** Errors always cross IPC as data, so the UI can offer retry,
open settings, or edit the message instead of showing raw text. **Try again**
is shown only when `retryable` is true (rate limit, unavailable, stream, plus
network/timeout), so a context-length failure points to Provider settings
rather than inviting a retry that would fail identically. New error kinds
require touching the enum and the copy map.

Advanced troubleshooting uses progressive disclosure rather than a second
error model. The friendly card remains the default; a collapsed **Technical
details** section exposes the resolved endpoint, status, request ID, content
type, transport cause, and a redacted response excerpt, with a copy button.
This was chosen over logging raw responses (privacy) or showing a debug pane
unconditionally (noise). Endpoint credentials and secret-like tokens are
redacted before the payload leaves the HTTP layer; excerpts are capped at
2,000 characters; diagnostics are persisted with failed messages so reloading
a conversation does not lose the explanation.

Transient toasts sit top-centre rather than top-right: in the settings modal
the top-right corner holds the close button, and a "Provider removed" toast
must not intercept clicks meant for it. Bottom placement was rejected because
it would cover the composer and the modal's save button.

## D11. Custom window chrome with tight capabilities

**Decision.** `decorations: false`; a React title bar calls only window
drag/minimize/maximize/close/is-maximized. No shell, fs, or opener plugins.
External links go through `open_external_url`, which accepts only `http`,
`https`, and `mailto` URLs without whitespace/control characters. Remote
Markdown images are blocked and shown as a note.

**Consequences.** A native-feeling, fully themed window with a minimal attack
surface. Title bar stays usable while modals are open (modals start below the
44 px bar). Links open in the system browser rather than inside the app.

## D12. Frontend state: one store, explicit reconciliation

**Decision.** A single Zustand store holds bootstrap data, conversation
detail, active streams, settings UI state, confirm/rename/context overlays, and
toasts. Provider/model selection reconciles to the first ready provider when
the current choice is invalid. Provider editor dirty state is mirrored into the
store so switching providers, creating a new provider, changing tabs with
pending saves, or closing settings can prompt for confirmation.

**Consequences.** Predictable state transitions and guards against losing edits
or closing over a half-configured provider. The store is larger than a split
store would be, but the data flow remains easy to trace for a Phase 1 app.

## D13. Phase 1 scope discipline

**Decision.** Ship only what is real and working: no attachment buttons, tool
callers, memory toggles, or placeholder menus. Deferred features are listed in
the roadmap instead of mocked in the UI.

**Consequences.** Every visible control does something. Later phases can add
capabilities without first removing fake affordances.

## D14. Dev server port 5173

**Context.** The conventional Tauri port 1420 failed with `EACCES` because
Windows reserves 1375–1474 in its default excluded port ranges on many
machines.

**Decision.** Use port 5173 (HMR 5174 for LAN host mode) in Vite, Tauri's
`devUrl`, and the dev CSP.

**Consequences.** `npm run tauri dev` works without administrator changes or
`netsh` port reservations. The CSP `connect-src` allows only the dev origin in
development; production uses the stricter CSP.

## D15. Settings close control lives in a chrome bar

**Context.** The settings close button was absolutely positioned over the
panel. It reserved space only in the standard panel header, so on the
Providers tab it overlapped the editor header/format pill, and on other tabs
it floated oddly above unrelated content.

**Decision.** Give `.settings__main` a column layout with a slim, fixed
`.settings__topbar` above the active panel; the close control sits at its
right edge and panels flex below it. The providers panel uses flex sizing
instead of `height: 100%`, and panel headers no longer reserve a right-hand
gutter for the overlay.

**Consequences.** One consistent close position on every tab, no overlap with
provider status pills or scrolled content, and no per-panel padding hacks.
The top bar costs a small amount of vertical space, reduced on short windows.

## D16. Disable WebView2 GPU acceleration while RTSS is running

**Context.** RivaTuner Statistics Server (RTSS) injects `RTSSHooks64.dll` into
`msedgewebview2.exe`. Its DXGI hook intermittently crashes the WebView2 browser
process on startup with an access violation (`0xC0000005`), leaving the Cairn
window blank while the Rust process stays alive and logs a normal startup.

**Decision.** On Windows, detect `RTSS.exe` / `RTSSHooksLoader` before Tauri
creates the WebView2 environment. When present, append `--disable-gpu` to
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` (preserving any existing arguments) so
the browser process never loads DXGI, and log a warning. Users without RTSS
keep hardware acceleration.

**Consequences.** Cairn starts reliably on machines running RTSS, at the cost
of software-rendered WebView2 on those machines only. To keep that path
smooth, the UI detects software rendering (via WebGL's performance caveat),
skips the full-viewport backdrop blur, and swaps the scroll mask for thin
gradient edge overlays that leave the scrollbar gutter clear. Removing the
need for the workaround still requires an RTSS update or excluding
`msedgewebview2.exe` in RTSS.
