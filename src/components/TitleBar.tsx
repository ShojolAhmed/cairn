import { useEffect, useState, type MouseEvent } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { PanelLeft, PanelLeftClose } from "lucide-react";
import { cx, modKeyLabel } from "../lib/format";
import { useCairn } from "../store/useCairn";
import { IconButton } from "./Primitives";

function MinimizeGlyph() {
  return (
    <svg width="11" height="11" viewBox="0 0 11 11" aria-hidden="true">
      <path d="M1.5 5.5h8" stroke="currentColor" strokeWidth="1.1" strokeLinecap="round" />
    </svg>
  );
}

function MaximizeGlyph({ restored }: { restored: boolean }) {
  return restored ? (
    <svg width="11" height="11" viewBox="0 0 11 11" fill="none" aria-hidden="true">
      <rect x="1.5" y="3.2" width="6.2" height="6.2" rx="0.8" stroke="currentColor" strokeWidth="1" />
      <path d="M3.6 3V2.2c0-.5.3-.8.8-.8h4.2c.5 0 .8.3.8.8v4.2c0 .5-.3.8-.8.8h-.8" stroke="currentColor" strokeWidth="1" />
    </svg>
  ) : (
    <svg width="11" height="11" viewBox="0 0 11 11" fill="none" aria-hidden="true">
      <rect x="1.6" y="1.6" width="7.8" height="7.8" rx="1" stroke="currentColor" strokeWidth="1.05" />
    </svg>
  );
}

function CloseGlyph() {
  return (
    <svg width="11" height="11" viewBox="0 0 11 11" aria-hidden="true">
      <path d="M1.8 1.8l7.4 7.4M9.2 1.8L1.8 9.2" stroke="currentColor" strokeWidth="1.1" strokeLinecap="round" />
    </svg>
  );
}

export function TitleBar() {
  const [maximized, setMaximized] = useState(false);
  const sidebarCollapsed = useCairn((state) => state.sidebarCollapsed);
  const mobileOpen = useCairn((state) => state.mobileSidebarOpen);
  const activeId = useCairn((state) => state.activeConversationId);
  const conversations = useCairn((state) => state.conversations);
  const details = useCairn((state) => state.details);
  const toggleSidebar = useCairn((state) => state.toggleSidebar);

  const title = activeId
    ? details[activeId]?.conversation.title ??
      conversations.find((item) => item.id === activeId)?.title ??
      "Conversation"
    : null;

  useEffect(() => {
    const win = getCurrentWindow();
    let disposed = false;
    let unlisten: (() => void) | undefined;

    const sync = () => {
      win
        .isMaximized()
        .then((value) => {
          if (!disposed) setMaximized(value);
        })
        .catch(() => undefined);
    };
    sync();

    win
      .onResized(sync)
      .then((off) => {
        if (disposed) off();
        else unlisten = off;
      })
      .catch(() => undefined);

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const minimize = () => {
    getCurrentWindow().minimize().catch(() => undefined);
  };
  const toggleMaximize = () => {
    getCurrentWindow().toggleMaximize().catch(() => undefined);
  };
  const close = () => {
    getCurrentWindow().close().catch(() => undefined);
  };

  const onTitlebarDoubleClick = (event: MouseEvent<HTMLElement>) => {
    if ((event.target as HTMLElement).closest("button")) return;
    toggleMaximize();
  };

  const sidebarShown = !sidebarCollapsed || mobileOpen;
  const toggleLabel = `${sidebarShown ? "Hide" : "Show"} sidebar (${modKeyLabel}+B)`;

  return (
    <header className="titlebar" data-tauri-drag-region onDoubleClick={onTitlebarDoubleClick}>
      <div className="titlebar__left">
        <IconButton
          label={toggleLabel}
          className="titlebar__toggle"
          onClick={toggleSidebar}
          aria-pressed={sidebarShown}
        >
          {sidebarShown ? <PanelLeftClose size={17} /> : <PanelLeft size={17} />}
        </IconButton>
        {title ? (
          <div className="titlebar__title" data-tauri-drag-region>
            <span className="titlebar__crumb" data-tauri-drag-region>
              {title}
            </span>
          </div>
        ) : (
          <span className="titlebar__brand" data-tauri-drag-region>
            Cairn
          </span>
        )}
      </div>

      <div className="titlebar__drag" data-tauri-drag-region />

      <div className="window-controls" role="group" aria-label="Window controls">
        <button type="button" className="window-control" aria-label="Minimize" title="Minimize" onClick={minimize}>
          <MinimizeGlyph />
        </button>
        <button
          type="button"
          className="window-control"
          aria-label={maximized ? "Restore down" : "Maximize"}
          title={maximized ? "Restore down" : "Maximize"}
          onClick={toggleMaximize}
        >
          <MaximizeGlyph restored={maximized} />
        </button>
        <button
          type="button"
          className={cx("window-control", "window-control--close")}
          aria-label="Close Cairn"
          title="Close"
          onClick={close}
        >
          <CloseGlyph />
        </button>
      </div>
    </header>
  );
}
