import { useEffect, useRef, useState } from "react";
import { Check, Monitor, Moon, RotateCcw, Save, Sun } from "lucide-react";
import { cx, modKeyLabel, shortcutLabel } from "../../lib/format";
import { DEFAULT_SYSTEM_PROMPT, MAX_SYSTEM_PROMPT_CHARS } from "../../lib/settings";
import { useCairn } from "../../store/useCairn";
import type { SendShortcut, ThemePreference } from "../../types";
import { AttachmentSettings } from "./AttachmentSettings";
import { Spinner } from "../Primitives";

const THEME_OPTIONS: Array<{
  value: ThemePreference;
  label: string;
  detail: string;
  icon: typeof Monitor;
}> = [
  { value: "system", label: "System", detail: "Follow Windows", icon: Monitor },
  { value: "light", label: "Light", detail: "Warm paper", icon: Sun },
  { value: "dark", label: "Dark", detail: "Deep charcoal", icon: Moon },
];

const SHORTCUT_OPTIONS: Array<{ value: SendShortcut; label: string; detail: string }> = [
  {
    value: "enter",
    label: "Enter",
    detail: "Enter sends · Shift+Enter adds a new line",
  },
  {
    value: "mod_enter",
    label: `${modKeyLabel}+Enter`,
    detail: `${modKeyLabel}+Enter sends · Enter adds a new line`,
  },
];

export function GeneralPanel() {
  const settings = useCairn((state) => state.settings);
  const setTheme = useCairn((state) => state.setTheme);
  const setSendShortcut = useCairn((state) => state.setSendShortcut);
  const saveSystemPrompt = useCairn((state) => state.saveSystemPrompt);

  const [prompt, setPrompt] = useState(settings.systemPrompt);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const persistedRef = useRef(settings.systemPrompt);
  const savedTimer = useRef<number | null>(null);

  useEffect(() => {
    const previous = persistedRef.current;
    persistedRef.current = settings.systemPrompt;
    setPrompt((current) => (current === previous ? settings.systemPrompt : current));
  }, [settings.systemPrompt]);

  useEffect(
    () => () => {
      if (savedTimer.current !== null) window.clearTimeout(savedTimer.current);
    },
    [],
  );

  const dirty = prompt !== settings.systemPrompt;
  const remaining = MAX_SYSTEM_PROMPT_CHARS - prompt.length;

  const onSavePrompt = async () => {
    if (!dirty || saving) return;
    setSaving(true);
    setSaved(false);
    const ok = await saveSystemPrompt(prompt);
    setSaving(false);
    if (ok) {
      setSaved(true);
      if (savedTimer.current !== null) window.clearTimeout(savedTimer.current);
      savedTimer.current = window.setTimeout(() => setSaved(false), 2400);
    }
  };

  return (
    <div className="settings-panel">
      <header className="panel-header">
        <h2 id="settings-heading" className="panel-title">
          General
        </h2>
        <p className="panel-subtitle">Customize appearance, messaging, attachments and the system prompt.</p>
      </header>

      <section className="settings-section">
        <div className="settings-section__intro">
          <h3 className="settings-section__title">Appearance</h3>
          <p className="settings-section__copy">
            Choose a mood for the workspace, or follow your system setting.
          </p>
        </div>
        <div className="theme-options" role="group" aria-label="Theme">
          {THEME_OPTIONS.map(({ value, label, detail, icon: Icon }) => {
            const active = settings.theme === value;
            return (
              <button
                key={value}
                type="button"
                role="radio"
                aria-checked={active}
                className={cx("theme-card", active && "is-active")}
                onClick={() => void setTheme(value)}
              >
                <span className={`theme-preview theme-preview--${value}`} aria-hidden="true">
                  <span className="theme-preview__sidebar" />
                  <span className="theme-preview__main">
                    <span className="theme-preview__line theme-preview__line--wide" />
                    <span className="theme-preview__line" />
                    <span className="theme-preview__bubble" />
                  </span>
                </span>
                <span className="theme-card__meta">
                  <span className="theme-card__label">
                    <Icon size={15} />
                    {label}
                  </span>
                  <span className="theme-card__detail">{detail}</span>
                </span>
                {active && (
                  <span className="theme-card__check" aria-hidden="true">
                    <Check size={12} strokeWidth={3} />
                  </span>
                )}
              </button>
            );
          })}
        </div>
      </section>

      <section className="settings-section">
        <div className="settings-section__intro">
          <h3 className="settings-section__title">Sending messages</h3>
          <p className="settings-section__copy">
            Pick how Enter behaves in the message box.
          </p>
        </div>
        <div className="shortcut-options" role="group" aria-label="Send shortcut">
          {SHORTCUT_OPTIONS.map(({ value, label, detail }) => {
            const active = settings.sendShortcut === value;
            return (
              <button
                key={value}
                type="button"
                role="radio"
                aria-checked={active}
                className={cx("shortcut-option", active && "is-active")}
                onClick={() => void setSendShortcut(value)}
              >
                <span className="shortcut-option__radio" aria-hidden="true">
                  {active && <span />}
                </span>
                <span className="shortcut-option__text">
                  <span className="shortcut-option__label">{label}</span>
                  <span className="shortcut-option__detail">{detail}</span>
                </span>
              </button>
            );
          })}
        </div>
      </section>

      <AttachmentSettings />

      <section className="settings-section">
        <div className="settings-section__intro settings-section__intro--row">
          <div>
            <h3 className="settings-section__title">System prompt</h3>
            <p className="settings-section__copy">
              Sent at the start of every conversation to shape Cairn’s voice. It is never shown
              inside the chat.
            </p>
          </div>
          <button
            type="button"
            className="btn btn--sm btn--ghost"
            onClick={() => setPrompt(DEFAULT_SYSTEM_PROMPT)}
            disabled={prompt === DEFAULT_SYSTEM_PROMPT || saving}
          >
            <RotateCcw size={14} />
            Restore default
          </button>
        </div>
        <label className="sr-only" htmlFor="system-prompt">
          System prompt
        </label>
        <textarea
          id="system-prompt"
          className={cx("text-area text-area--prompt", dirty && "is-dirty")}
          value={prompt}
          onChange={(event) => {
            setPrompt(event.target.value);
            if (saved) setSaved(false);
          }}
          rows={6}
          maxLength={MAX_SYSTEM_PROMPT_CHARS}
          placeholder="Describe how you’d like Cairn to respond. Leave empty for no system prompt."
          spellCheck
        />
        <div className="prompt-footer">
          <span className={cx("prompt-count", remaining < 500 && "is-low")}>
            {prompt.length.toLocaleString()} / {MAX_SYSTEM_PROMPT_CHARS.toLocaleString()}
          </span>
          <div className="prompt-footer__actions">
            {saved && !dirty && (
              <span className="saved-indicator" role="status">
                <Check size={14} /> Saved
              </span>
            )}
            <button
              type="button"
              className="btn btn--primary btn--sm"
              onClick={() => void onSavePrompt()}
              disabled={!dirty || saving}
            >
              {saving ? <Spinner size={14} /> : <Save size={14} />}
              {saving ? "Saving…" : "Save prompt"}
            </button>
          </div>
        </div>
        <p className="field-hint">
          Tip: press <span className="hint-kbd">{shortcutLabel("Mod+Enter")}</span> in the message
          box to send when using either shortcut.
        </p>
      </section>
    </div>
  );
}
