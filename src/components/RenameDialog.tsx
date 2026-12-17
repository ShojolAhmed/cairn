import { useEffect, useState, type FormEvent } from "react";
import { useCairn } from "../store/useCairn";
import { Modal } from "./Modal";
import { Spinner } from "./Primitives";

export function RenameDialog() {
  const renameTargetId = useCairn((state) => state.renameTargetId);
  const conversations = useCairn((state) => state.conversations);
  const closeRename = useCairn((state) => state.closeRename);
  const renameConversation = useCairn((state) => state.renameConversation);

  const target = conversations.find((item) => item.id === renameTargetId);
  const [title, setTitle] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (renameTargetId && target) {
      setTitle(target.title);
      setError(null);
      setSaving(false);
    }
    // Only reset when a different conversation is targeted.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [renameTargetId]);

  if (!renameTargetId || !target) return null;

  const close = () => {
    if (saving) return;
    closeRename();
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const cleaned = title.trim().replace(/\s+/g, " ");
    if (!cleaned) {
      setError("Give this conversation a title.");
      return;
    }
    if (cleaned.length > 120) {
      setError("Keep titles under 120 characters.");
      return;
    }
    if (cleaned === target.title) {
      closeRename();
      return;
    }
    setSaving(true);
    setError(null);
    const ok = await renameConversation(target.id, cleaned);
    setSaving(false);
    if (!ok) setError("Cairn couldn’t rename that conversation. Check the log for details.");
  };

  return (
    <Modal
      open
      onClose={close}
      labelledBy="rename-title"
      className="rename-dialog"
      backdropClassName="modal-backdrop--top"
      initialFocus="first-input"
    >
      <form onSubmit={(event) => void submit(event)}>
        <h2 id="rename-title" className="dialog-title">
          Rename conversation
        </h2>
        <p className="dialog-copy">A short, recognizable title makes it easier to find later.</p>
        <label className="field-label" htmlFor="rename-input">
          Title
        </label>
        <input
          id="rename-input"
          className={`text-input ${error ? "has-error" : ""}`}
          type="text"
          value={title}
          maxLength={140}
          onChange={(event) => {
            setTitle(event.target.value);
            if (error) setError(null);
          }}
          aria-invalid={Boolean(error)}
          aria-describedby={error ? "rename-error" : undefined}
        />
        {error && (
          <p id="rename-error" className="field-error" role="alert">
            {error}
          </p>
        )}
        <div className="dialog-actions">
          <button type="button" className="btn btn--secondary" onClick={close} disabled={saving}>
            Cancel
          </button>
          <button type="submit" className="btn btn--primary" disabled={saving || !title.trim()}>
            {saving && <Spinner size={14} />}
            Save title
          </button>
        </div>
      </form>
    </Modal>
  );
}
