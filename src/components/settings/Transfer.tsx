import { useRef, useState } from "react";
import { Download, MessageSquareText, Upload } from "lucide-react";
import { Segmented, Select, Spinner } from "../Primitives";
import { api } from "../../lib/api";
import { useCairn } from "../../store/useCairn";

export function Transfer() {
  const archiveBytes = useCairn((s) => s.attachmentPolicy?.archiveBytes);
  const conversations = useCairn((s) => s.conversations);
  const [id, select] = useState(
    useCairn.getState().activeConversationId ?? conversations[0]?.id ?? "",
  );
  const [status, setStatus] = useState("");
  const [format, setFormat] = useState("json");
  const [action, setAction] = useState<"import" | "export" | null>(null);
  const [failed, setFailed] = useState(false);
  const busy = action !== null;
  const conversation = conversations.find((c) => c.id === id) ?? conversations[0];
  const selected = conversation?.id ?? "";
  const input = useRef<HTMLInputElement>(null);
  async function transfer(file: File | null, markdown = false) {
    setFailed(false);
    setAction(file ? "import" : "export");
    setStatus(file ? "Importing…" : "Preparing download…");
    try {
      if (file) {
        if (archiveBytes && file.size > archiveBytes)
          throw Error(`Choose a JSON file up to ${archiveBytes / 1024 ** 2} MiB.`);
        const summary = await api.importChat(await file.text());
        useCairn.setState((s) => ({ conversations: [summary, ...s.conversations] }));
        select(summary.id);
        setStatus("Imported " + summary.title + (summary.archived ? " into Archive" : ""));
        void useCairn.getState().loadDiagnostics();
      } else {
        const data = await api.exportChat(selected, markdown);
        const link = document.createElement("a");
        link.href = URL.createObjectURL(
          new Blob([data], { type: markdown ? "text/markdown" : "application/json" }),
        );
        link.download = "cairn-" + selected + (markdown ? ".md" : ".json");
        link.click();
        setTimeout(() => URL.revokeObjectURL(link.href), 60000);
        setStatus("Download requested");
      }
    } catch (e) {
      setFailed(true);
      setStatus((e as Error).message ?? "Transfer failed");
    } finally {
      setAction(null);
    }
  }
  return (
    <section className="settings-section transfer" aria-busy={busy}>
      <div className="settings-section__intro settings-section__intro--row">
        <div>
          <h3 className="settings-section__title">Import and export</h3>
          <p className="settings-section__copy">
            Import a Cairn JSON file as a new chat using your default model.
          </p>
        </div>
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
          className="btn btn--sm btn--secondary"
          disabled={busy}
          onClick={() => input.current?.click()}
        >
          {action === "import" ? <Spinner size={14} /> : <Upload size={14} />}Import JSON
        </button>
      </div>
      <div className="transfer__export">
        <div className="dialog-field">
          <label className="field-label" htmlFor="export-chat">
            Conversation
          </label>
          <Select
            id="export-chat"
            icon={<MessageSquareText size={15} aria-hidden="true" />}
            disabled={busy || !selected}
            value={selected}
            options={
              conversations.length
                ? conversations.map((chat) => ({ value: chat.id, label: chat.title }))
                : [{ value: "", label: "No conversations yet" }]
            }
            onChange={(value) => {
              select(value);
              setStatus("");
            }}
          />
        </div>
        <div className="dialog-field">
          <span className="field-label">Format</span>
          <Segmented
            label="Export format"
            value={format}
            disabled={busy || !selected}
            options={[
              { value: "json", label: "JSON" },
              { value: "md", label: "Markdown" },
            ]}
            onChange={(value) => {
              setFormat(value);
              setStatus("");
            }}
          />
        </div>
        <button
          className="btn btn--secondary"
          disabled={busy || !selected}
          onClick={() => void transfer(null, format === "md")}
        >
          {action === "export" ? <Spinner size={14} /> : <Download size={14} />}Export
        </button>
      </div>
      <p className="field-hint">
        {!selected
          ? "Save a conversation to enable export."
          : format === "json"
            ? "JSON includes messages, reasoning and attached files."
            : "Markdown includes messages and extracted document text."}
      </p>
      {status && (
        <p role={failed ? "alert" : "status"} className={failed ? "field-error" : "field-hint"}>
          {status}
        </p>
      )}
    </section>
  );
}
