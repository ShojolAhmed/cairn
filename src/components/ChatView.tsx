import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { ArrowDown, Files } from "lucide-react";
import { cx } from "../lib/format";
import { useCairn } from "../store/useCairn";
import { useAttachments } from "./useAttachments";
import { Composer } from "./Composer";
import { EmptyState } from "./EmptyState";
import { MessageList } from "./MessageList";
import { Spinner } from "./Primitives";

export function ChatView() {
  const activeConversationId = useCairn((state) => state.activeConversationId);
  const detail = useCairn((state) =>
    state.activeConversationId ? state.details[state.activeConversationId] : undefined,
  );
  const loadingConversationId = useCairn((state) => state.loadingConversationId);
  const streaming = useCairn((state) =>
    state.activeConversationId ? Boolean(state.activeStreams[state.activeConversationId]) : false,
  );

  const chatRef = useRef<HTMLElement>(null);
  const attachments = useAttachments(chatRef);
  const scrollRef = useRef<HTMLDivElement>(null);
  const atBottomRef = useRef(true);
  const [atBottom, setAtBottom] = useState(true);

  const scrollToLatest = useCallback((smooth = false) => {
    atBottomRef.current = true;
    setAtBottom(true);
    const element = scrollRef.current;
    if (!element) return;
    if (smooth) {
      element.scrollTo({ top: element.scrollHeight, behavior: "smooth" });
    } else {
      element.scrollTop = element.scrollHeight;
    }
  }, []);

  // Jump to the newest message whenever a different conversation is opened.
  useLayoutEffect(() => {
    atBottomRef.current = true;
    setAtBottom(true);
    const element = scrollRef.current;
    if (element) element.scrollTop = element.scrollHeight;
  }, [activeConversationId]);

  // Follow streaming output only while the reader is already at the bottom;
  // scrolling up to read earlier turns is never interrupted by new tokens.
  useLayoutEffect(() => {
    if (!atBottomRef.current) return;
    const element = scrollRef.current;
    if (element) element.scrollTop = element.scrollHeight;
  }, [detail, loadingConversationId]);

  const onScroll = () => {
    const element = scrollRef.current;
    if (!element) return;
    const distance = element.scrollHeight - element.scrollTop - element.clientHeight;
    const bottom = distance < 72;
    atBottomRef.current = bottom;
    setAtBottom(bottom);
  };

  const hasConversation = Boolean(activeConversationId);
  const showJump = Boolean(detail) && !atBottom;

  return (
    <section ref={chatRef} className="chat-view" aria-label="Conversation">
      {attachments.dragging && (
        <div className="file-drop" role="status">
          <div className="file-drop__card">
            <Files size={26} aria-hidden="true" />
            <strong>{attachments.blocked ?? "Drop files to attach"}</strong>
            {!attachments.blocked && (
              <span>
                Images or documents · Up to {attachments.maxFiles}{" "}
                {attachments.maxFiles === 1 ? "file" : "files"} per message
              </span>
            )}
          </div>
        </div>
      )}
      <div
        className={cx("chat-scroll-frame", !hasConversation && "chat-scroll-frame--empty")}
      >
        <div
          ref={scrollRef}
          className={cx("chat-scroll", !hasConversation && "chat-scroll--empty")}
          onScroll={onScroll}
        >
          {!hasConversation ? (
            <EmptyState />
          ) : detail ? (
            <MessageList />
          ) : (
            <div className="chat-loading" role="status">
              <Spinner size={20} />
              <span>
                {loadingConversationId === activeConversationId
                  ? "Opening conversation…"
                  : "Loading conversation…"}
              </span>
            </div>
          )}
        </div>
      </div>

      <div className="composer-area">
        {showJump && (
          <button
            type="button"
            className={cx("jump-latest", streaming && "is-live")}
            onClick={() => scrollToLatest(true)}
          >
            {streaming && <span className="jump-latest__dot" aria-hidden="true" />}
            <ArrowDown size={14} aria-hidden="true" />
            <span>{streaming ? "New reply arriving · Jump to latest" : "Jump to latest"}</span>
          </button>
        )}
        <Composer attachments={attachments} onOwnMessage={() => scrollToLatest(false)} />
      </div>
    </section>
  );
}
