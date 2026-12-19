import { useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { Check, CircleStop, Copy, Pencil, GitBranch, RotateCcw, Send, Unplug } from "lucide-react";
import { copyText, cx } from "../lib/format";
import { api } from "../lib/api";
import { toErrorPayload } from "../lib/errors";
import { useCairn } from "../store/useCairn";
import type { Message, ProviderConfig } from "../types";
import { ErrorCard } from "./ErrorCard";
import { Markdown } from "./Markdown";
import { ProviderMark, Spinner } from "./Primitives";
import { ReasoningPanel } from "./ReasoningPanel";

function BranchAction({ message, busy }: { message: Message; busy: boolean }) {
  const [pending, setPending] = useState(false);
  async function branch() {
    setPending(true);
    try {
      const summary = await api.branch(message.conversationId, message.id);
      useCairn.setState((state) => ({ conversations: [summary, ...state.conversations] }));
      await useCairn.getState().selectConversation(summary.id);
    } catch (error) {
      useCairn
        .getState()
        .pushToast({
          tone: "error",
          title: "Could not branch",
          message: toErrorPayload(error).message,
        });
    } finally {
      setPending(false);
    }
  }
  return (
    <button
      className="msg-action"
      disabled={busy || pending}
      onClick={branch}
      title="Copy this conversation through this reply"
    >
      <GitBranch size={14} />
      <span>{pending ? "Branching…" : "Branch"}</span>
    </button>
  );
}

function CopyAction({ text, className }: { text: string; className?: string }) {
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  const timer = useRef<number | null>(null);

  useEffect(
    () => () => {
      if (timer.current !== null) window.clearTimeout(timer.current);
    },
    [],
  );

  const onCopy = async () => {
    const ok = await copyText(text);
    setState(ok ? "copied" : "failed");
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setState("idle"), 1800);
  };

  return (
    <button
      type="button"
      className={cx("msg-action", state === "copied" && "is-done", className)}
      onClick={() => void onCopy()}
      aria-label={state === "copied" ? "Copied to clipboard" : "Copy message"}
    >
      {state === "copied" ? <Check size={14} /> : <Copy size={14} />}
      <span>{state === "copied" ? "Copied" : state === "failed" ? "Copy failed" : "Copy"}</span>
    </button>
  );
}

interface UserMessageProps {
  message: Message;
  hasLaterMessages: boolean;
  canEdit: boolean;
}

function UserMessage({ message, hasLaterMessages, canEdit }: UserMessageProps) {
  const editAndResend = useCairn((state) => state.editAndResend);
  const requestConfirm = useCairn((state) => state.requestConfirm);

  const [editing, setEditing] = useState(false);
  const [text, setText] = useState(message.content);
  const [submitting, setSubmitting] = useState(false);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const submittingRef = useRef(false);

  useEffect(() => {
    if (!editing) return;
    const area = textareaRef.current;
    if (!area) return;
    area.focus();
    area.setSelectionRange(area.value.length, area.value.length);
  }, [editing]);

  useEffect(() => {
    const area = textareaRef.current;
    if (!area || !editing) return;
    area.style.height = "auto";
    area.style.height = `${Math.min(area.scrollHeight, 260)}px`;
  }, [text, editing]);

  const startEditing = () => {
    if (!canEdit) return;
    setText(message.content);
    setEditing(true);
  };

  const cancelEditing = () => {
    if (submittingRef.current) return;
    setEditing(false);
    setText(message.content);
  };

  const runEdit = async () => {
    if (submittingRef.current) return;
    submittingRef.current = true;
    setSubmitting(true);
    const ok = await editAndResend(message.id, text);
    submittingRef.current = false;
    setSubmitting(false);
    if (ok) setEditing(false);
  };

  const submit = () => {
    const trimmed = text.trim();
    if (!trimmed || submittingRef.current) return;
    if (trimmed === message.content.trim() && !hasLaterMessages) {
      setEditing(false);
      return;
    }
    if (hasLaterMessages) {
      requestConfirm({
        title: "Edit this message?",
        body: "Saving your edit replaces this message’s reply and everything after it with a fresh response.",
        confirmLabel: "Save & resend",
        onConfirm: runEdit,
      });
      return;
    }
    void runEdit();
  };

  const onKeyDown = (event: ReactKeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      cancelEditing();
      return;
    }
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      submit();
    }
  };

  if (editing) {
    return (
      <article className="message message--user message--editing" aria-label="Edit your message">
        <div className="user-edit">
          <textarea
            ref={textareaRef}
            className="user-edit__input"
            value={text}
            onChange={(event) => setText(event.target.value)}
            onKeyDown={onKeyDown}
            aria-label="Edit message"
            rows={1}
            disabled={submitting}
          />
          <div className="user-edit__footer">
            <span className="user-edit__hint">
              {hasLaterMessages
                ? "Saving replaces this reply and all later messages."
                : "Esc to cancel · Ctrl+Enter to resend"}
            </span>
            <div className="user-edit__actions">
              <button
                type="button"
                className="btn btn--sm btn--ghost"
                onClick={cancelEditing}
                disabled={submitting}
              >
                Cancel
              </button>
              <button
                type="button"
                className="btn btn--sm btn--primary"
                onClick={submit}
                disabled={submitting || !text.trim()}
              >
                {submitting ? <Spinner size={14} /> : <Send size={14} />}
                {submitting ? "Sending…" : "Save & resend"}
              </button>
            </div>
          </div>
        </div>
      </article>
    );
  }

  return (
    <article className="message message--user" aria-label="Your message">
      <div className="user-bubble">
        {message.attachments.map((f, i) =>
          f.text ? (
            <details key={i}>
              <summary>{f.name}</summary>
              <pre style={{ whiteSpace: "pre-wrap", maxHeight: 240, overflow: "auto" }}>
                {f.text}
              </pre>
            </details>
          ) : (
            <img
              key={i}
              alt={f.name}
              style={{ maxWidth: "100%", maxHeight: 220, borderRadius: 10 }}
              src={"data:" + f.mime + ";base64," + f.data}
            />
          ),
        )}
        <p>{message.content}</p>
      </div>
      <div className="message-actions message-actions--user">
        <CopyAction text={message.content} />
        <button
          type="button"
          className="msg-action"
          onClick={startEditing}
          disabled={!canEdit}
          title={
            canEdit ? "Edit and resend" : "Wait for the current reply to finish before editing"
          }
          aria-label="Edit message"
        >
          <Pencil size={14} />
          <span>Edit</span>
        </button>
      </div>
    </article>
  );
}

interface AssistantMessageProps {
  message: Message;
  index: number;
  total: number;
  provider?: ProviderConfig;
  busy: boolean;
  retrying: boolean;
  onRegenerate: () => void;
  onOpenProviderSettings: (providerId?: string) => void;
}

function AssistantMessage({
  message,
  index,
  total,
  provider,
  busy,
  retrying,
  onRegenerate,
  onOpenProviderSettings,
}: AssistantMessageProps) {
  const streaming = message.status === "streaming";
  const hasContent = message.content.trim().length > 0;
  const hasReasoning = message.reasoning.trim().length > 0;
  const providerName = provider?.name ?? "Cairn";
  const modelLabel = message.modelId ?? provider?.models[0] ?? "";
  const isLast = index === total - 1;

  return (
    <article
      className={cx("message message--assistant", streaming && "is-streaming")}
      aria-label={`${providerName} reply`}
    >
      <header className="assistant-head">
        <ProviderMark provider={provider} fallbackName="Cairn" size="sm" />
        <span className="assistant-head__name">{providerName}</span>
        {modelLabel && (
          <span className="assistant-head__model" title={`Model: ${modelLabel}`}>
            {modelLabel}
          </span>
        )}
      </header>

      {(hasReasoning || (streaming && !hasContent)) && (
        <div className="assistant-thinking">
          {hasReasoning && (
            <ReasoningPanel
              reasoning={message.reasoning}
              streaming={streaming}
              hasAnswer={hasContent}
            />
          )}
          {streaming && !hasContent && (
            <div className="thinking-indicator" role="status" aria-live="polite">
              <span className="thinking-dots" aria-hidden="true">
                <span />
                <span />
                <span />
              </span>
              <span>{hasReasoning ? "Composing the answer…" : "Thinking…"}</span>
            </div>
          )}
        </div>
      )}

      {hasContent && (
        <div className="assistant-content">
          <Markdown content={message.content} streaming={streaming} />
        </div>
      )}

      {!streaming && message.status === "stopped" && (
        <div className="assistant-note">
          <CircleStop size={14} aria-hidden="true" />
          <span>
            {hasContent
              ? "Generation stopped. Partial reply kept."
              : "Generation stopped before a reply arrived."}
          </span>
        </div>
      )}
      {!streaming && message.status === "interrupted" && (
        <div className="assistant-note">
          <Unplug size={14} aria-hidden="true" />
          <span>
            {hasContent
              ? "Interrupted when Cairn closed. Partial reply kept."
              : "Interrupted when Cairn closed before a reply arrived."}
          </span>
        </div>
      )}

      {message.error && (
        <ErrorCard
          error={message.error}
          providerId={message.providerId ?? provider?.id}
          canRetry={!busy}
          retrying={retrying && isLast}
          onRetry={onRegenerate}
          onOpenSettings={onOpenProviderSettings}
        />
      )}

      {(message.usage.output !== null || message.usage.estimate > 0) && (
        <small
          className="message-usage"
          title="Approximate counts use four characters per token. Provider counts replace estimates when available."
        >
          {message.usage.input !== null && message.usage.input + " input · "}
          {message.usage.output ?? "≈" + message.usage.estimate} output tokens
        </small>
      )}
      {!streaming && (
        <div className="message-actions message-actions--assistant">
          {hasContent && <BranchAction message={message} busy={busy} />}
          {hasContent && <CopyAction text={message.content} />}
          <button
            type="button"
            className="msg-action"
            onClick={onRegenerate}
            disabled={busy}
            title="Regenerate this reply"
            aria-label="Regenerate this reply"
          >
            <RotateCcw size={14} />
            <span>Regenerate</span>
          </button>
        </div>
      )}
    </article>
  );
}

export function MessageList() {
  const activeConversationId = useCairn((state) => state.activeConversationId);
  const detail = useCairn((state) =>
    state.activeConversationId ? state.details[state.activeConversationId] : undefined,
  );
  const providers = useCairn((state) => state.providers);
  const activeStream = useCairn((state) =>
    state.activeConversationId ? state.activeStreams[state.activeConversationId] : undefined,
  );
  const starting = useCairn((state) => state.starting);
  const regenerateMessage = useCairn((state) => state.regenerateMessage);
  const requestConfirm = useCairn((state) => state.requestConfirm);
  const openSettings = useCairn((state) => state.openSettings);

  if (!activeConversationId || !detail) return null;

  const messages = detail.messages;
  const busy = Boolean(activeStream) || starting;

  const handleRegenerate = (message: Message, index: number) => {
    if (busy) return;
    const hasLaterMessages = index < messages.length - 1;
    if (hasLaterMessages) {
      requestConfirm({
        title: "Regenerate from here?",
        body: "This replaces the selected reply and everything after it with a fresh response.",
        confirmLabel: "Regenerate",
        onConfirm: async () => {
          await regenerateMessage(message.id);
        },
      });
      return;
    }
    void regenerateMessage(message.id);
  };

  return (
    <div className="message-list">
      {messages.map((message, index) => {
        if (message.role === "user") {
          return (
            <UserMessage
              key={message.id}
              message={message}
              hasLaterMessages={index + 2 < messages.length}
              canEdit={!busy}
            />
          );
        }
        const provider = message.providerId
          ? providers.find((item) => item.id === message.providerId)
          : undefined;
        return (
          <AssistantMessage
            key={message.id}
            message={message}
            index={index}
            total={messages.length}
            provider={provider}
            busy={busy}
            retrying={starting}
            onRegenerate={() => handleRegenerate(message, index)}
            onOpenProviderSettings={(providerId) =>
              openSettings("providers", providerId ?? message.providerId ?? null)
            }
          />
        );
      })}
      <div className="message-list__tail" aria-hidden="true" />
    </div>
  );
}
