import { useState } from "react";
import { Switch, Spinner } from "./Primitives";
import { BookOpen, X, Trash2, Plus } from "lucide-react";
import { useCairn } from "../store/useCairn";
import { Modal } from "./Modal";

const empty = { title: "", body: "", system: false };

export function PromptLibrary({ draft }: { draft: string }) {
  const prompts = useCairn((s) => s.settings.prompts);
  const [open, setOpen] = useState(false);
  const [index, setIndex] = useState(-1);
  const [entry, setEntry] = useState(empty);
  const [action, setAction] = useState<"save" | "apply" | "delete" | null>(null);
  const busy = action !== null;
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
    setAction(remove ? "delete" : "save");
    const state = useCairn.getState();
    if (await state.updateSettings({ prompts: next })) {
      state.pushToast({ tone: "info", title: remove ? "Prompt removed" : "Prompt saved" });
      setOpen(false);
    }
    setAction(null);
  }
  async function apply() {
    const state = useCairn.getState();
    if (entry.system) {
      setAction("apply");
      const ok = await state.saveSystemPrompt(entry.body);
      setAction(null);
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
        className="icon-btn icon-btn--md icon-btn--ghost"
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
        className="prompt-library"
        labelledBy="prompt-heading"
      >
        <header className="prompt-library__header">
          <h2 className="dialog-title" id="prompt-heading">
            Prompt library
          </h2>
          <button
            className="icon-btn icon-btn--md icon-btn--ghost"
            aria-label="Close prompt library"
            disabled={busy}
            onClick={() => setOpen(false)}
          >
            <X size={17} />
          </button>
        </header>
        <div className="prompt-library__body">
          {prompts.length > 0 && (
            <div className="prompt-library__picker">
              <div className="select-wrap">
                <select
                  className="select-input"
                  value={index}
                  disabled={busy}
                  aria-label="Saved prompts"
                  onChange={(e) => select(Number(e.target.value))}
                >
                  <option value={-1}>Choose a saved prompt</option>
                  {prompts.map((p, i) => (
                    <option key={i} value={i}>
                      {p.system ? "System · " : ""}
                      {p.title}
                    </option>
                  ))}
                </select>
              </div>
              <button
                className="btn btn--secondary"
                disabled={busy || index === -1}
                onClick={() => select(-1)}
              >
                <Plus size={15} />
                New
              </button>
            </div>
          )}
          <div className="dialog-field">
            <label className="field-label" htmlFor="prompt-name">
              Title
            </label>
            <input
              id="prompt-name"
              className="text-input"
              disabled={busy}
              maxLength={80}
              placeholder="Give this prompt a name"
              value={entry.title}
              onChange={(e) => {
                setDeleting(false);
                setEntry({ ...entry, title: e.target.value });
              }}
            />
          </div>
          <div className="dialog-field">
            <div className="field-label-row">
              <label className="field-label" htmlFor="prompt-body">
                Prompt
              </label>
              <span className="field-count">{entry.body.length.toLocaleString()} / 12,000</span>
            </div>
            <textarea
              id="prompt-body"
              className="text-area"
              maxLength={12000}
              disabled={busy}
              placeholder="Write instructions you want to reuse…"
              value={entry.body}
              onChange={(e) => {
                setDeleting(false);
                setEntry({ ...entry, body: e.target.value });
              }}
            />
          </div>
          <div className="dialog-switch">
            <div>
              <label htmlFor="prompt-system" className="field-label">
                System prompt
              </label>
              <p className="field-hint">Apply these instructions to all chats.</p>
            </div>
            <Switch
              id="prompt-system"
              label="System prompt"
              disabled={busy}
              checked={entry.system}
              onChange={(system) => {
                setDeleting(false);
                setEntry({ ...entry, system });
              }}
            />
          </div>
        </div>
        <footer className="prompt-library__footer">
          {index >= 0 && (
            <button
              className="btn btn--sm btn--danger-outline"
              disabled={busy}
              onClick={() => (deleting ? void save(true) : setDeleting(true))}
            >
              {action === "delete" ? <Spinner size={14} /> : <Trash2 size={14} />}
              {deleting ? "Confirm delete" : "Delete"}
            </button>
          )}
          <div className="prompt-library__actions">
            <button
              className="btn btn--secondary"
              disabled={busy || !entry.title.trim() || !entry.body.trim()}
              onClick={() => void save()}
            >
              {action === "save" && <Spinner size={14} />}
              {index < 0 ? "Save prompt" : "Save changes"}
            </button>
            <button
              className="btn btn--primary"
              disabled={busy || !entry.body.trim()}
              onClick={apply}
            >
              {action === "apply" && <Spinner size={14} />}
              {entry.system ? "Apply globally" : "Insert in chat"}
            </button>
          </div>
        </footer>
      </Modal>
    </>
  );
}
