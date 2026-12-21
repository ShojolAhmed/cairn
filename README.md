# Cairn

A calm, extensible AI desktop workspace. Cairn brings OpenAI, Anthropic, Google
Gemini, OpenRouter, Ollama, and any OpenAI-compatible gateway into one focused
window with streaming chat, persistent history, first-class reasoning display,
and privacy-first credential storage.

This branch adds [Phase 2 richer conversations](docs/PHASE2.md) to **Phase 1**: the application shell, themes, provider
configuration (including advanced custom providers), streaming chat,
conversation history, and settings. It is built with Rust (Tauri 2 + a
transport-agnostic core crate) and React 19 / TypeScript / Vite.

---

## Phase 1 at a glance

| Area | What ships |
| --- | --- |
| **Shell** | Custom window chrome, collapsible and resizable sidebar, responsive drawer layout below 900 px, global hotkeys, loading and fatal-error screens, React error boundary |
| **Themes** | Light (warm ivory/sand), dark (deep charcoal + spruce), or follow system; applied before first paint |
| **Providers** | Built-in presets for OpenAI, Anthropic, Gemini, OpenRouter, and Ollama, plus unlimited custom providers |
| **Custom providers** | Name, API format (`openai_chat`, `anthropic_messages`, `gemini`), base URL, API key, models, custom headers, extra request body, generation parameters, reasoning mode/effort/dialect, streaming toggle, connection test, live model fetch |
| **Chat** | Multiple conversations, persistent history, token streaming, Markdown + syntax-highlighted code with copy button, edit & resend, regenerate, stop generation, retry, model picker, collapsible reasoning panel, structured error cards |
| **Reliability** | Normalised error codes, provider-specific error parsing, rate-limit `Retry-After`, invalid-key detection, context-length guidance, mid-stream error and interruption recovery, expandable technical details (endpoint, status, request ID, redacted response excerpt), rotating local logs with secret redaction |
| **Settings** | General (theme, send shortcut, system prompt), Providers, Data & diagnostics, About |

Deliberately **not** in Phase 1: attachments, tool use, RAG/memory, voice,
accounts/sync, and the local-network Web UI. There is no placeholder UI for
those features.

---

## Prerequisites

- **Rust** 1.80+ (developed on 1.100, MSVC toolchain on Windows)
- **Node.js** 20+ (developed on 24) and npm
- **WebView2** runtime (pre-installed on current Windows 10/11; required by Tauri)
- Platform build tools for Tauri 2 (on Windows: MSVC Build Tools + Windows SDK)

## Quick start

```powershell
npm install
npm run tauri dev
```

The first Rust build compiles the Tauri workspace and can take several minutes.

Other commands:

| Command | Purpose |
| --- | --- |
| `npm run dev` | Vite dev server only (browser UI without Tauri IPC) |
| `npm run build` | Type-check (`tsc --noEmit`) and build the frontend into `dist/` |
| `npm run tauri build` | Produce the release desktop bundle |
| `cargo test --workspace` | Run all Rust tests, including mock HTTP/SSE chat tests |
| `cargo clippy --workspace --all-targets -- -D warnings` | Lint the Rust workspace |
| `cargo fmt --all -- --check` | Verify Rust formatting |

> **Port note:** Vite and the Tauri `devUrl` use port **5173** because port
> 1420 commonly falls inside a Windows excluded port range (1375–1474).

## First run

1. Cairn opens on an empty workspace. Open **Settings → Providers** (sidebar, or
   `Ctrl+,`).
2. Pick a built-in provider (OpenAI, Anthropic, Google Gemini, OpenRouter, or
   Ollama) or choose **Add custom provider**.
3. Enter an API key where required (Ollama needs none), adjust models if you
   like, and use **Test connection** to verify.
4. Close settings, pick a model from the composer's model picker, and start
   chatting.

API keys are stored in the operating system's credential vault — on Windows the
Credential Manager, on macOS the Keychain, on Linux Secret Service. They are
never written to the SQLite database, logs, or returned to the frontend.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl/Cmd + N` | New conversation |
| `Ctrl/Cmd + K` | Focus history search |
| `Ctrl/Cmd + B` | Collapse or expand the sidebar |
| `Ctrl/Cmd + ,` | Open settings |
| `Enter` | Send message (default; can be switched to `Ctrl/Cmd + Enter` in Settings → General) |
| `Shift + Enter` | Insert a newline |
| `Esc` | Close the topmost menu, dialog, or settings |

`Ctrl/Cmd` is `Ctrl` on Windows/Linux and `Cmd` on macOS.

## Data & privacy

Cairn keeps everything on your machine:

| Item | Location |
| --- | --- |
| SQLite database (conversations, messages, provider settings, preferences) | `<app data dir>/cairn.db` |
| Rotating logs | `<app data dir>/logs/cairn.log` |
| API keys | OS credential vault, service `dev.cairn.desktop`, entry `provider:<provider id>` |

On Windows the app data directory is `%APPDATA%\dev.cairn.desktop`. The exact
paths are shown in **Settings → Data & diagnostics**, which also has a button to
open the folder. Requests go directly from your machine to the provider you
configured; Cairn has no backend service of its own.

## Repository layout

```
crates/cairn-core/      Pure Rust domain: storage, providers, chat orchestration, errors
src-tauri/              Tauri 2 desktop shell: thin IPC commands + window config
src/                    React 19 + TypeScript frontend
  components/           Shell, chat, and settings UI
  components/settings/  Settings panels and the provider editor
  lib/                  Typed IPC wrappers, error copy, formatting, theme helpers
  store/                Zustand application store
  styles/               Design tokens and component styles
docs/                   Architecture, provider protocols, decisions, roadmap
```

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Provider protocols & reasoning matrix](docs/PROVIDER_PROTOCOLS.md)
- [Design decisions](docs/DECISIONS.md)
- [Roadmap](docs/ROADMAP.md)

## Status

The following checks describe the original Phase 1 baseline. See the
[Phase 2 notes](docs/PHASE2.md) for current coverage.

- `cargo test --workspace` — 45 tests passing (core unit tests, mock HTTP/SSE
  streaming chat, stop/regenerate/edit flows, provider validation, storage)
- `cargo clippy --workspace --all-targets -- -D warnings` — clean
- `cargo fmt --all -- --check` — clean
- `npm run build` — type-check and production bundle succeed
- Desktop smoke run against a local mock OpenAI-compatible gateway —
  streaming with reasoning and highlighted code, stop/edit-resend/regenerate,
  history persistence, structured errors (mid-stream, 429, context length,
  dropped connection, bad key), provider test/fetch/save/delete, theme
  switching, sidebar collapse/resize, and global hotkeys all verified

Provider adapters for OpenAI, Anthropic, and Gemini are covered by unit tests
against recorded request/response shapes, but live calls to the external
provider endpoints (OpenAI, Anthropic, Gemini, OpenRouter, Ollama) were not
exercised during this verification pass; only the local mock gateway was.

See [docs/DECISIONS.md](docs/DECISIONS.md) for trade-offs and
[docs/ROADMAP.md](docs/ROADMAP.md) for what comes after Phase 1.
