import { useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { ArrowUp, Square, Paperclip } from "lucide-react";
import { api } from "../lib/api";
import { modKeyLabel } from "../lib/format";
import { NEW_KEY, useCairn } from "../store/useCairn";
import { PromptLibrary } from "./PromptLibrary";
import { ModelPicker } from "./ModelPicker";
import { Kbd, Spinner } from "./Primitives";

interface ComposerProps {
  onOwnMessage: () => void;
}

export function Composer({ onOwnMessage }: ComposerProps) {
  const activeConversationId = useCairn((state) => state.activeConversationId);
  const draftKey = activeConversationId ?? NEW_KEY;
  const files = useCairn((s) => s.files[draftKey]);
  const [reading, setReading] = useState(false);
  const job = useRef<string | null>(null);
  const picker = useRef<HTMLInputElement>(null);
  async function attach(file: File) {
    const id = crypto.randomUUID();
    job.current = id;
    setReading(true);
    try {
      if ((files?.length ?? 0) >= 4 || file.size > 10000000)
        throw Error("Choose up to four files, each under 10 MB.");
      const data = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result).split(",")[1]);
        reader.onerror = () => reject(Error("Cannot read file."));
        reader.readAsDataURL(file);
      });
      if (job.current !== id) return;
      if (data.length + (files ?? []).reduce((n, f) => n + f.data.length, 0) > 16000000)
        throw Error("Keep combined files within 12 MB.");
      const prepared = await api.previewFile(id, { name: file.name, mime: file.type, data });
      if (job.current !== id) return;
      useCairn.setState((s) => ({
        files: { ...s.files, [draftKey]: [...(s.files[draftKey] ?? []), prepared] },
      }));
    } catch (error) {
      if (job.current !== id) return;
      useCairn.getState().pushToast({
        tone: "error",
        title: "Could not attach",
        message: (error as Error).message ?? String(error),
      });
    } finally {
      if (job.current === id) {
        job.current = null;
        setReading(false);
      }
    }
  }
  const draft = useCairn((state) => state.drafts[draftKey] ?? "");
  const loadingConversationId = useCairn((state) => state.loadingConversationId);
  const activeStream = useCairn((state) =>
    state.activeConversationId ? state.activeStreams[state.activeConversationId] : undefined,
  );
  const starting = useCairn((state) => state.starting);
  const sendShortcut = useCairn((state) => state.settings.sendShortcut);
  const composerFocusTick = useCairn((state) => state.composerFocusTick);

  const setDraft = useCairn((state) => state.setDraft);
  const sendMessage = useCairn((state) => state.sendMessage);
  const stopGeneration = useCairn((state) => state.stopGeneration);

  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const [stopping, setStopping] = useState(false);

  const isStreaming = Boolean(activeStream);
  const isLoadingConversation =
    activeConversationId !== null && loadingConversationId === activeConversationId;
  const canSend =
    !reading &&
    (draft.trim().length > 0 || !!files?.length) &&
    !isStreaming &&
    !starting &&
    !isLoadingConversation;

  useEffect(() => {
    if (!isStreaming) setStopping(false);
  }, [isStreaming]);

  useEffect(() => {
    const area = textareaRef.current;
    if (!area) return;
    area.style.height = "auto";
    const next = Math.min(Math.max(area.scrollHeight, 24), 200);
    area.style.height = `${next}px`;
  }, [draft, activeConversationId]);

  useEffect(() => {
    if (composerFocusTick === 0) return;
    const area = textareaRef.current;
    if (!area) return;
    const timer = window.setTimeout(() => {
      area.focus();
      const end = area.value.length;
      area.setSelectionRange(end, end);
    }, 20);
    return () => window.clearTimeout(timer);
  }, [composerFocusTick]);

  const submit = () => {
    if (!canSend) return;
    onOwnMessage();
    void sendMessage();
  };

  const onKeyDown = (event: ReactKeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
    const mod = event.ctrlKey || event.metaKey;
    const shouldSend =
      sendShortcut === "enter" ? !event.shiftKey && !event.altKey : mod && !event.shiftKey;
    if (!shouldSend) return;
    event.preventDefault();
    if (isStreaming || starting) return;
    submit();
  };

  const onStop = async () => {
    if (stopping) return;
    setStopping(true);
    await stopGeneration();
    textareaRef.current?.focus();
  };

  const placeholder = isStreaming
    ? "Cairn is replying…"
    : starting
      ? "Sending…"
      : activeConversationId
        ? "Message Cairn…"
        : "Ask Cairn anything…";

  const hintTitle =
    sendShortcut === "enter"
      ? "Enter sends · Shift+Enter adds a new line"
      : `${modKeyLabel}+Enter sends · Enter adds a new line`;

  return (
    <div className="composer">
      <div className="composer__box">
        <input
          hidden
          ref={picker}
          type="file"
          accept="image/png,image/jpeg,image/webp,.docx,.pdf,.txt,.md,.markdown"
          onChange={(e) => {
            const file = e.target.files?.[0];
            e.target.value = "";
            if (file) void attach(file);
          }}
        />
        {!!files?.length && (
          <div className="attachment-list">
            {files.map((f, i) => (
              <div key={i} style={{ maxWidth: "100%" }}>
                {f.text && (
                  <details>
                    <summary>{f.name}</summary>
                    <pre style={{ maxHeight: 140, overflow: "auto", whiteSpace: "pre-wrap" }}>
                      {f.text}
                    </pre>
                  </details>
                )}
                <button
                  className="btn btn--secondary"
                  title={"Remove " + f.name}
                  disabled={starting || reading}
                  onClick={() =>
                    useCairn.setState((s) => ({
                      files: { ...s.files, [draftKey]: files.filter((_, j) => i !== j) },
                    }))
                  }
                >
                  {!f.text && (
                    <img
                      width={36}
                      height={36}
                      style={{ objectFit: "cover" }}
                      src={"data:" + f.mime + ";base64," + f.data}
                      alt={f.name}
                    />
                  )}{" "}
                  ×
                </button>
              </div>
            ))}
          </div>
        )}
        <textarea
          ref={textareaRef}
          className="composer__input"
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          onKeyDown={onKeyDown}
          placeholder={placeholder}
          aria-label="Message Cairn"
          rows={1}
          maxLength={200_000}
          spellCheck
          autoCapitalize="sentences"
        />
        <div className="composer__footer">
          <ModelPicker />
          <div className="composer__controls">
            <PromptLibrary draft={draft} />
            <button
              type="button"
              className="icon-btn icon-btn--ghost"
              title={reading ? "Cancel preview" : "Attach image or document"}
              aria-label={reading ? "Cancel preview" : "Attach image or document"}
              disabled={starting}
              onClick={() => {
                if (job.current) {
                  void api.cancelPreview(job.current).catch(() => undefined);
                  job.current = null;
                  setReading(false);
                } else picker.current?.click();
              }}
            >
              {reading ? <Spinner size={15} /> : <Paperclip size={16} />}
            </button>
            {!isStreaming && (
              <span className="composer__hint" title={hintTitle}>
                {sendShortcut === "enter" ? (
                  <>
                    <Kbd>Enter</Kbd> to send
                  </>
                ) : (
                  <>
                    <Kbd>{modKeyLabel}</Kbd>
                    <Kbd>Enter</Kbd> to send
                  </>
                )}
              </span>
            )}
            {isStreaming ? (
              <button
                type="button"
                className="send-btn send-btn--stop"
                onClick={() => void onStop()}
                disabled={stopping}
                title="Stop generating"
                aria-label="Stop generating"
              >
                {stopping ? <Spinner size={15} /> : <Square size={12} fill="currentColor" />}
                <span>{stopping ? "Stopping…" : "Stop"}</span>
              </button>
            ) : (
              <button
                type="button"
                className="send-btn"
                onClick={submit}
                disabled={!canSend}
                title={canSend ? hintTitle : "Write a message to send"}
                aria-label="Send message"
              >
                {starting ? <Spinner size={16} /> : <ArrowUp size={18} strokeWidth={2.4} />}
              </button>
            )}
          </div>
        </div>
      </div>
      <p className="composer__disclaimer">Cairn can make mistakes. Check important information.</p>
    </div>
  );
}
