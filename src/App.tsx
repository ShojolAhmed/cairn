import { useEffect } from "react";
import { CircleAlert, FolderOpen, RotateCcw } from "lucide-react";
import { ChatView } from "./components/ChatView";
import { ConfirmDialog } from "./components/ConfirmDialog";
import { ContextMenu } from "./components/ContextMenu";
import { CairnMark } from "./components/Brand";
import { RenameDialog } from "./components/RenameDialog";
import { SettingsModal } from "./components/settings/SettingsModal";
import { Sidebar } from "./components/Sidebar";
import { TitleBar } from "./components/TitleBar";
import { Toasts } from "./components/Toasts";
import { Spinner } from "./components/Primitives";
import { api } from "./lib/api";
import { errorTitle, toErrorPayload } from "./lib/errors";
import { applyTheme, watchSystemTheme } from "./lib/theme";
import { useCairn } from "./store/useCairn";

function BootScreen() {
  return (
    <div className="boot-screen" role="status" aria-live="polite">
      <div className="boot-screen__mark">
        <CairnMark size={64} />
      </div>
      <div className="boot-screen__text">
        <span className="boot-screen__name">Cairn</span>
        <span className="boot-screen__tagline">A quieter way to think with AI.</span>
      </div>
      <div className="boot-screen__progress">
        <Spinner size={15} />
        <span>Opening your workspace…</span>
      </div>
    </div>
  );
}

function FatalScreen() {
  const error = useCairn((state) => state.bootError);
  const bootstrap = useCairn((state) => state.bootstrap);
  const openDataFolder = useCairn((state) => state.openDataFolder);

  return (
    <div className="boot-screen boot-screen--fatal">
      <div className="boot-screen__mark">
        <CairnMark size={64} />
      </div>
      <div className="fatal-card" role="alert">
        <span className="fatal-card__icon" aria-hidden="true">
          <CircleAlert size={20} />
        </span>
        <h1 className="fatal-card__title">
          {error ? errorTitle(error) : "Cairn couldn’t open your workspace"}
        </h1>
        <p className="fatal-card__message">
          {error?.message ??
            "Something went wrong while loading local data. Your conversations are safe on disk."}
        </p>
        {error?.code && error.code !== "internal" && (
          <p className="fatal-card__code">Error code: {error.code}</p>
        )}
        <div className="fatal-card__actions">
          <button type="button" className="btn btn--primary" onClick={() => void bootstrap()}>
            <RotateCcw size={15} />
            Try again
          </button>
          <button
            type="button"
            className="btn btn--secondary"
            onClick={() => void openDataFolder()}
          >
            <FolderOpen size={15} />
            Open data folder
          </button>
        </div>
      </div>
      <p className="fatal-card__hint">
        If this keeps happening, check the log file from the data folder for details. API keys are
        never written to the log.
      </p>
    </div>
  );
}

function ReadyApp() {
  return (
    <div className="app-shell">
      <TitleBar />
      <div className="workspace">
        <Sidebar />
        <main className="main" id="main-content">
          <ChatView />
        </main>
      </div>
      <SettingsModal />
      <ConfirmDialog />
      <RenameDialog />
      <ContextMenu />
      <Toasts />
    </div>
  );
}

export default function App() {
  const phase = useCairn((state) => state.phase);
  const theme = useCairn((state) => state.settings.theme);

  useEffect(() => {
    void useCairn.getState().bootstrap();
  }, []);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;

    api
      .onChatEvent((event) => {
        useCairn.getState().handleStreamEvent(event);
      })
      .then((off) => {
        if (disposed) off();
        else unlisten = off;
      })
      .catch((error) => {
        const payload = toErrorPayload(error);
        useCairn.getState().pushToast({
          tone: "error",
          title: "Couldn’t connect to the chat stream",
          message: payload.message,
        });
      });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    applyTheme(theme);
  }, [theme]);

  useEffect(
    () => watchSystemTheme(() => useCairn.getState().settings.theme),
    [],
  );

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.isComposing) return;
      const state = useCairn.getState();
      if (state.phase !== "ready") return;

      if (event.key === "Escape") {
        if (state.mobileSidebarOpen) state.setMobileSidebarOpen(false);
        return;
      }

      const mod = event.ctrlKey || event.metaKey;
      if (!mod || event.altKey || event.shiftKey) return;
      if (state.settingsOpen || state.confirm || state.renameTargetId || state.contextMenu) {
        return;
      }

      const key = event.key.toLowerCase();
      if (key === "n") {
        event.preventDefault();
        state.newConversation();
      } else if (key === "k") {
        event.preventDefault();
        state.requestSearchFocus();
      } else if (key === "b") {
        event.preventDefault();
        state.toggleSidebar();
      } else if (key === ",") {
        event.preventDefault();
        state.openSettings("general");
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  if (phase === "loading") return <BootScreen />;
  if (phase === "fatal") return <FatalScreen />;
  return <ReadyApp />;
}
