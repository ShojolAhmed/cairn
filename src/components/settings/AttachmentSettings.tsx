import { useState } from "react";
import { Check, RotateCcw, Save } from "lucide-react";
import { chatSelection, useCairn } from "../../store/useCairn";
import type { AttachmentLimits } from "../../types";
import { Spinner } from "../Primitives";

const fields = [
  ["imageMb", "Per image", "MB"],
  ["documentMb", "Per document", "MB"],
  ["totalMb", "Combined size", "MB"],
  ["maxFiles", "Files per message", ""],
  ["imageSide", "Longest image side", "px"],
] as const;

function values(limits: AttachmentLimits) {
  return {
    imageMb: String(limits.imageMb),
    documentMb: String(limits.documentMb),
    totalMb: String(limits.totalMb),
    maxFiles: String(limits.maxFiles),
    imageSide: String(limits.imageSide),
  };
}

export function AttachmentSettings() {
  const policy = useCairn((s) => s.attachmentPolicy);
  const limits = useCairn((s) => s.settings.attachmentLimits);
  const provider = useCairn((s) => chatSelection(s)?.provider);
  const update = useCairn((s) => s.updateSettings);
  const [draft, setDraft] = useState(() => values(limits));
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  if (!policy) return null;

  const { attachmentDefaults, attachmentMax, imageBudgets } = policy;
  const budget = provider && imageBudgets[provider.format];
  const next = { ...limits };
  for (const [key] of fields) next[key] = Number(draft[key]);
  const invalid = fields.find(([key]) =>
    !Number.isInteger(next[key]) || next[key] < 1 || next[key] > attachmentMax[key],
  );
  const error = invalid
    ? `${invalid[1]} must be a whole number from 1 to ${attachmentMax[invalid[0]]}.`
    : next.totalMb < Math.max(next.imageMb, next.documentMb)
      ? "Combined size must be at least as large as each individual limit."
      : null;
  const dirty = fields.some(([key]) => draft[key] !== String(limits[key]));

  async function save() {
    if (saving || !dirty || error) return;
    setSaving(true);
    if (await update({ attachmentLimits: next })) {
      setSaved(true);
      setDraft(values(next));
    }
    setSaving(false);
  }

  return (
    <form
      className="settings-section"
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <div className="settings-section__intro settings-section__intro--row">
        <div>
          <h3 className="settings-section__title">Attachment limits</h3>
          <p className="settings-section__copy">Applies to new attachments in all chats.</p>
        </div>
        <button
          type="button"
          className="btn btn--sm btn--ghost"
          disabled={saving || fields.every(([key]) => draft[key] === String(attachmentDefaults[key]))}
          onClick={() => {
            setDraft(values(attachmentDefaults));
            setSaved(false);
          }}
        >
          <RotateCcw size={14} /> Restore defaults
        </button>
      </div>
      <div className="attachment-limits">
        {fields.map(([key, label, unit]) => (
          <div key={key}>
            <label className="field-label" htmlFor={key}>{label}{unit && ` (${unit})`}</label>
            <input
              type="number"
              className="text-input"
              min={1}
              max={attachmentMax[key]}
              id={key}
              value={draft[key]}
              disabled={saving}
              required
              aria-describedby="attachment-guidance"
              aria-invalid={invalid?.[0] === key || (!invalid && !!error && key === "totalMb")}
              onChange={(event) => {
                setDraft({ ...draft, [key]: event.target.value });
                setSaved(false);
              }}
            />
          </div>
        ))}
      </div>
      {error ? (
        <p id="attachment-guidance" role="alert" className="field-error">{error}</p>
      ) : budget && provider ? (
        <p id="attachment-guidance" className="field-hint">
          {provider.name} · Up to {Math.min(next.imageMb, budget.perImageMb)} MB per image and{" "}
          {budget.historyMb} MB of images across the chat. Documents are sent as extracted text.
        </p>
      ) : (
        <p id="attachment-guidance" className="field-hint">Provider limits may reduce image sizes. Documents are sent as extracted text.</p>
      )}
      <div className="prompt-footer">
        <div className="prompt-footer__actions">
          {saved && !dirty && <span className="saved-indicator" role="status"><Check size={14} /> Saved</span>}
          <button type="submit" className="btn btn--primary btn--sm" disabled={!dirty || saving || !!error}>
            {saving ? <Spinner size={14} /> : <Save size={14} />}
            {saving ? "Saving…" : "Save limits"}
          </button>
        </div>
      </div>
    </form>
  );
}
