# Richer conversations

## Using the desktop app

- Choose a default model in a new chat. Choosing a model in an existing
  conversation overrides that chat. Use **Use default** in the picker to reset it.
- **Branch** copies history through a reply into a new conversation. Branches
  share no message IDs. Editing or regenerating still replaces later turns in
  the selected conversation.
- Open **Rename & organize** in the conversation menu for the title, comma-separated
  tags and archive flag. The sidebar filters by tag or archive. **Empty** in the
  archive asks before deleting all archived chats, including hidden search results.
- Search matches word prefixes in the title, tags, messages, model/provider
  identifiers, filenames and extracted document text. Results are capped at 500
  conversations before the sidebar filter. Search uses up to 12 terms.
- The book icon opens the prompt library. Insert appends text to the draft.
  Applying a system preset changes the global system prompt. Store up to 100
  entries of 12,000 characters each.
- Under **Settings → Data & diagnostics**, select a chat to export as Markdown
  or JSON. JSON contains attachments, usage and reasoning. Treat exports as
  private. Markdown includes filenames and extracted text, omitting image bytes.
  Import accepts Cairn v1 JSON up to 32 MiB and 10,000 messages. Imports get
  fresh IDs and use local defaults. Provider configuration, vault keys, settings,
  prompt libraries and error diagnostics are outside this format.

## Files and usage

The paperclip accepts four files per turn, 10 MB each and 12 MB combined.
Click the busy preview control to cancel. PDF page and DOCX XML processing check
cancellation between units of work. An active decoder call can finish first.
The app validates files again on send. Documents send extracted text to the
selected provider. Images are sent as image parts, including on history replay.

- PNG, JPEG and WebP have a 4096 pixel limit per side. The Anthropic adapter
  path enforces a 5 MB image limit. Total image data in replayed history is
  capped at 16 MB after base64 encoding. Vision eligibility uses model name
  prefixes, so a custom alias can be rejected and a gateway may still reject a
  recognized name. Provider-specific limits can be lower.
- UTF-8 TXT, Markdown, text PDFs up to 100 pages and DOCX main-body XML up to
  4 MB are supported. Extracted text is limited to 120 KB per file. No OCR,
  spreadsheets, slide decks, legacy binary Office formats or password entry.
- Approximate output counts use one token per four characters of text and
  visible reasoning. Provider counts replace estimates when available. They
  can differ in their treatment of reasoning or cache usage. These are not
  billing records.

## Database upgrades

The app applies numbered migrations transactionally using SQLite user_version.
All payloads remain inside the app data directory. Files are stored as base64
and extracted text in message JSON. Branching copies those bytes, so large
attachments increase database and IPC memory usage.

| Version | Addition |
| --- | --- |
| 2 | Nullable override provider and model, clearing the provider on removal |
| 3 | Archive flag and tags |
| 4 | Attachment JSON on messages |
| 5 | FTS5 index, existing history backfill and maintenance triggers |
| 6 | Usage JSON on messages |
| 7 | Clear overrides when a provider drops a configured model |

## Verification

Run `cargo test --workspace --locked`, `cargo fmt --all -- --check`,
`cargo clippy --workspace --all-targets -- -D warnings`, `npm run build`
and `npm run tauri build -- --debug --no-bundle`.
Tests include mock streaming, protocol fixtures, a populated v1 upgrade,
reopening the migrated database, FTS updates, branches, attachment validation,
DOCX decoding and JSON round trips. An isolated Windows build was inspected
at forced WebView2 scale factors of 1.25 and 1.5 for the sidebar, composer
and prompt library. Live providers, full file-picker/download flows and a
multi-monitor Windows DPI transition remain unverified.
