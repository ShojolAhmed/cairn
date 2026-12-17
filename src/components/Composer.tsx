import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { ArrowUp, Square } from "lucide-react";
import { modKeyLabel } from "../lib/format";
import { NEW_KEY, useCairn } from "../store/useCairn";
import { ModelPicker } from "./ModelPicker";
import { Kbd, Spinner } from "./Primitives";

interface ComposerProps {
  onOwnMessage: () => void;
}

export function Composer({ onOwnMessage }: ComposerProps) {
  const activeConversationId = useCairn((state) => state.activeConversationId);
  const draftKey = activeConversationId ?? NEW_KEY;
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
  const canSend = draft.trim().length > 0 && !isStreaming && !starting && !isLoadingConversation;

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
      <p className="composer__disclaimer">
        Cairn can make mistakes. Check important information.
      </p>
    </div>
  );
}
