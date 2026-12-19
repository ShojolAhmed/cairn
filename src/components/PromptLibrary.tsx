import { useState } from "react";
import { BookOpen } from "lucide-react";
import { useCairn } from "../store/useCairn";
import { Modal } from "./Modal";

const empty = { title: "", body: "", system: false };

export function PromptLibrary({ draft }: { draft: string }) {
  const prompts = useCairn((s) => s.settings.prompts);
  const [open, setOpen] = useState(false);
  const [index, setIndex] = useState(-1);
  const [entry, setEntry] = useState(empty);
  const [busy, setBusy] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const select = (i: number) => {
    setIndex(i);
    setDeleting(false);
    setEntry(prompts[i] ?? { ...empty, body: draft });
  };
  async function save(remove = false) {
    const next = prompts.slice();
    if (remove) next.splice(index, 1);
    else next[index < 0 ? next.length : index] = entry;
    setBusy(true);
    const state = useCairn.getState();
    if (await state.updateSettings({ prompts: next })) {
      state.pushToast({ tone: "info", title: remove ? "Prompt removed" : "Prompt saved" });
      setOpen(false);
    }
    setBusy(false);
  }
  async function apply() {
    const state = useCairn.getState();
    if (entry.system) {
      setBusy(true);
      const ok = await state.saveSystemPrompt(entry.body);
      setBusy(false);
      if (!ok) return;
      state.pushToast({ tone: "info", title: "System prompt updated for all chats" });
    } else {
      state.setDraft([draft, entry.body].filter(Boolean).join("\n"));
    }
    setOpen(false);
    state.requestComposerFocus();
  }
  return (
    <>
      <button
        className="icon-btn icon-btn--ghost"
        title="Prompt library"
        aria-label="Prompt library"
        onClick={() => {
          select(-1);
          setOpen(true);
        }}
      >
        <BookOpen size={16} />
      </button>
      <Modal
        open={open}
        onClose={() => !busy && setOpen(false)}
        className="rename-dialog prompt-library"
        ariaLabel="Prompt library"
      >
        <h2 className="dialog-title">Prompt library</h2>
        <select
          className="text-input"
          value={index}
          aria-label="Saved prompts"
          onChange={(e) => select(Number(e.target.value))}
        >
          <option value={-1}>{prompts.length ? "New prompt" : "Create your first prompt"}</option>
          {prompts.map((p, i) => (
            <option key={i} value={i}>
              {p.system ? "System · " : ""}
              {p.title}
            </option>
          ))}
        </select>
        <label className="field-label">
          Title
          <input
            className="text-input"
            maxLength={80}
            value={entry.title}
            onChange={(e) => setEntry({ ...entry, title: e.target.value })}
          />
        </label>
        <textarea
          aria-label="Prompt text"
          className="text-input"
          style={{ height: "min(24vh,180px)", resize: "vertical" }}
          maxLength={12000}
          value={entry.body}
          onChange={(e) => setEntry({ ...entry, body: e.target.value })}
        />
        <label className="field-label">
          <input
            type="checkbox"
            checked={entry.system}
            onChange={(e) => setEntry({ ...entry, system: e.target.checked })}
          />{" "}
          System preset for all chats
        </label>
        <div className="dialog-actions" style={{ flexWrap: "wrap" }}>
          <button className="btn btn--secondary" disabled={busy} onClick={() => setOpen(false)}>
            Close
          </button>
          {index >= 0 && (
            <button
              className="btn btn--secondary"
              disabled={busy}
              onClick={() => (deleting ? void save(true) : setDeleting(true))}
            >
              {deleting ? "Confirm delete" : "Delete"}
            </button>
          )}
          <button
            className="btn btn--secondary"
            disabled={busy || !entry.title.trim() || !entry.body.trim()}
            onClick={() => void save()}
          >
            {busy ? "Saving…" : "Save"}
          </button>
          <button
            className="btn btn--primary"
            disabled={busy || !entry.body.trim()}
            onClick={apply}
          >
            {entry.system ? "Apply globally" : "Insert"}
          </button>
        </div>
      </Modal>
    </>
  );
}
