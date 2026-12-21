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
  Cairn v1 JSON transfers support up to 256 MiB. Imports accept up to
  10,000 messages and get
  fresh IDs and use local defaults. Provider configuration, vault keys, settings,
  prompt libraries and error diagnostics are outside this format.

## Files and usage

Drop files anywhere in the chat area or select multiple files with the paperclip.
In **Settings → General → Attachment limits**, set the size per image and
per document (1–100 MB each), combined size (1–100 MB), number of files (1–8)
and longest image side (1–4096 pixels). Choose **Save limits** to apply edits
or restored defaults. Defaults are 10 MB per file, 12 MB combined, four files
and 4096 pixels. MB uses 1,000,000 bytes before base64 encoding.
The combined limit must accommodate either individual limit. New settings
apply when attaching and sending. Saved messages remain readable and imports
use the fixed safety ceilings. Settings are stored in the existing SQLite
preferences row. Older rows automatically receive the defaults.
The batch appears after every preview succeeds. Cancelling, switching chats or
a rejected file discards the pending batch and preserves earlier attachments.
Dropping files never sends a message. The sidebar and dialogs ignore file drops.
Click the busy preview control to cancel. PDF page and DOCX XML processing check
cancellation between units of work. An active decoder call can finish first.
The app validates files again on send. Documents send extracted text to the
selected provider. Images are sent as image parts, including on history replay.

- Cairn reserves room for eight working copies in a 1 GiB planning budget
  for in-memory transfers. This gives 128 MiB per encoded request, or 100 MB
  of raw files in whole decimal MB after allowing for Base64 expansion.
  Actual peak memory varies. JSON archives get twice the request budget
  for conversation history. Larger chats can still export to Markdown.
- PNG, JPEG and WebP images are checked again with the selected endpoint
  and model on every send. Cairn measures the full adapter JSON including
  instructions, escaped text and previous turns. The local budget still applies.
  [OpenAI](https://developers.openai.com/api/docs/guides/images-vision)
  allows 512 MB and 1,500 images. [Claude](https://platform.claude.com/docs/en/build-with-claude/vision)
  allows 128 MB per request and 10 MB per Base64 image, with image counts
  depending on the model. For over 20 Claude images Cairn checks a 3,000 px side.
  [Gemini inline images](https://ai.google.dev/gemini-api/docs/image-understanding#inline-image)
  use a 20 MB total request limit. Cairn does not upload to the Files API.
  Known text-only models reject images locally. Custom gateways and unknown
  model aliases can impose additional restrictions at send time.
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
at forced WebView2 scale factors of 1, 1.25 and 1.5 for the sidebar, composer,
prompt library and file drops. Live providers, a physical drag from Explorer,
full file-picker/download flows and a multi-monitor DPI transition remain unverified.

### File drop smoke test

The main webview disables Tauri's native path-based drop handler so Windows
delivers HTML file events. This requires no filesystem permission. The test
uses synthetic drag events with real files, FileReader and Rust previews. It
checks cancellation, rejected batches, mixed PNG and Markdown previews, file
limits, outside drops, text dragging and overlay placement.

Run these commands from the repository root in PowerShell 7. The test script
is included only in a separate build with its own app data. Close the test
window after each run and repeat the last two lines with 1.25 and 1.5.
A passing run displays PASS and a button to inspect the attachment previews.

```powershell
npm run build
node -e "const fs=require('node:fs');fs.cpSync('dist','target/drop-ui',{recursive:true});fs.copyFileSync('tests/file-drop.js','target/drop-ui/file-drop.js');fs.appendFileSync('target/drop-ui/index.html','<script type=module src=/file-drop.js></script>')"
$env:CARGO_TARGET_DIR = "$PWD/target/layout-preview"
npm run tauri build -- --debug --no-bundle --config '{"identifier":"dev.cairn.dropdownpreview","build":{"beforeBuildCommand":"","frontendDist":"../target/drop-ui"}}'
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--disable-gpu --force-device-scale-factor=1'
Start-Process ./target/layout-preview/debug/cairn-desktop.exe
```
