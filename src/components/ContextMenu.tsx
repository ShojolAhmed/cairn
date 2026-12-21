import { useEffect, useMemo, useRef } from "react";
import { Pin, PinOff, Pencil, Trash2 } from "lucide-react";
import { useCairn } from "../store/useCairn";

export function ContextMenu() {
  const contextMenu = useCairn((state) => state.contextMenu);
  const conversations = useCairn((state) => state.conversations);
  const closeContextMenu = useCairn((state) => state.closeContextMenu);
  const togglePinned = useCairn((state) => state.togglePinned);
  const openRename = useCairn((state) => state.openRename);
  const deleteConversation = useCairn((state) => state.deleteConversation);
  const requestConfirm = useCairn((state) => state.requestConfirm);

  const menuRef = useRef<HTMLDivElement>(null);
  const item = useMemo(
    () => conversations.find((conversation) => conversation.id === contextMenu?.conversationId),
    [conversations, contextMenu],
  );

  useEffect(() => {
    if (!contextMenu) return undefined;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        closeContextMenu();
      }
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        const buttons = Array.from(
          menuRef.current?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? [],
        );
        if (buttons.length === 0) return;
        const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
        const delta = event.key === "ArrowDown" ? 1 : -1;
        const next = (current + delta + buttons.length) % buttons.length;
        buttons[next].focus();
      }
    };
    const onDismiss = () => closeContextMenu();
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("resize", onDismiss);
    window.addEventListener("blur", onDismiss);
    const timer = window.setTimeout(() => {
      menuRef.current?.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus();
    }, 10);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", onDismiss);
      window.removeEventListener("blur", onDismiss);
      window.clearTimeout(timer);
    };
  }, [contextMenu, closeContextMenu]);

  if (!contextMenu || !item) return null;

  const width = 196;
  const height = 148;
  const left = Math.max(8, Math.min(contextMenu.x, window.innerWidth - width - 8));
  const top = Math.max(8, Math.min(contextMenu.y, window.innerHeight - height - 8));

  return (
    <>
      <div
        className="context-backdrop"
        onMouseDown={closeContextMenu}
        onContextMenu={(event) => {
          event.preventDefault();
          closeContextMenu();
        }}
      />
      <div
        ref={menuRef}
        className="context-menu"
        role="menu"
        aria-label={`Actions for ${item.title}`}
        style={{ left, top, width }}
      >
        <button
          type="button"
          role="menuitem"
          className="context-menu__item"
          onClick={() => void togglePinned(item.id)}
        >
          {item.pinned ? <PinOff size={15} /> : <Pin size={15} />}
          <span>{item.pinned ? "Unpin from top" : "Pin to top"}</span>
        </button>
        <button
          type="button"
          role="menuitem"
          className="context-menu__item"
          onClick={() => openRename(item.id)}
        >
          <Pencil size={15} />
          <span>Rename & organize</span>
        </button>
        <div className="context-menu__separator" role="separator" />
        <button
          type="button"
          role="menuitem"
          className="context-menu__item context-menu__item--danger"
          onClick={() => {
            closeContextMenu();
            requestConfirm({
              title: "Delete this conversation?",
              body: `“${item.title}” and its messages will be permanently removed from this device. This cannot be undone.`,
              confirmLabel: "Delete conversation",
              tone: "danger",
              onConfirm: async () => {
                await deleteConversation(item.id);
              },
            });
          }}
        >
          <Trash2 size={15} />
          <span>Delete</span>
        </button>
      </div>
    </>
  );
}
