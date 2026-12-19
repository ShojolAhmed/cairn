import { useRef, useState } from "react";
import { api } from "../../lib/api";
import { useCairn } from "../../store/useCairn";

export function Transfer() {
  const conversations = useCairn((s) => s.conversations);
  const [id, select] = useState(
    useCairn.getState().activeConversationId ?? conversations[0]?.id ?? "",
  );
  const [status, setStatus] = useState("");
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  async function transfer(file: File | null, markdown = false) {
    setBusy(true);
    setStatus(file ? "Importing…" : "Preparing download…");
    try {
      if (file) {
        if (file.size > 32 * 1024 * 1024) throw Error("Choose a JSON file up to 32 MiB.");
        const summary = await api.importChat(await file.text());
        useCairn.setState((s) => ({ conversations: [summary, ...s.conversations] }));
        select(summary.id);
        setStatus("Imported " + summary.title + (summary.archived ? " into Archive" : ""));
        void useCairn.getState().loadDiagnostics();
      } else {
        const data = await api.exportChat(id, markdown);
        const link = document.createElement("a");
        link.href = URL.createObjectURL(
          new Blob([data], { type: markdown ? "text/markdown" : "application/json" }),
        );
        link.download = "cairn-" + id + (markdown ? ".md" : ".json");
        link.click();
        setTimeout(() => URL.revokeObjectURL(link.href), 60000);
        setStatus("Download requested");
      }
    } catch (e) {
      setStatus((e as Error).message ?? "Transfer failed");
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="settings-section">
      <h3 className="settings-section__title">Import and export</h3>
      <p className="settings-section__copy">
        JSON includes messages, reasoning and files. Markdown includes answers and document text.
        Imported chats use your default model.
      </p>
      <select
        className="text-input"
        aria-label="Conversation to export"
        value={id}
        onChange={(e) => select(e.target.value)}
      >
        {!conversations.length && <option value="">No conversations yet</option>}
        {conversations.map((c) => (
          <option key={c.id} value={c.id}>
            {c.title}
          </option>
        ))}
      </select>
      <div className="dialog-actions" style={{ flexWrap: "wrap" }}>
        <input
          type="file"
          hidden
          accept=".json"
          ref={input}
          onChange={(e) => {
            const f = e.target.files?.[0];
            e.target.value = "";
            if (f) void transfer(f);
          }}
        />
        <button
          className="btn btn--secondary"
          disabled={busy}
          onClick={() => input.current?.click()}
        >
          Import JSON
        </button>
        <button
          className="btn btn--secondary"
          disabled={busy || !id}
          onClick={() => void transfer(null, true)}
        >
          Export Markdown
        </button>
        <button
          className="btn btn--secondary"
          disabled={busy || !id}
          onClick={() => void transfer(null)}
        >
          Export JSON
        </button>
      </div>
      <p role="status" className="settings-section__copy">
        {status}
      </p>
    </section>
  );
}
