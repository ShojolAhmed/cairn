import { useEffect, type ComponentType } from "react";
import {
  Database,
  Info,
  PlugZap,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { cx } from "../../lib/format";
import { useCairn } from "../../store/useCairn";
import type { SettingsTab } from "../../types";
import { CairnMark } from "../Brand";
import { Modal } from "../Modal";
import { AboutPanel } from "./AboutPanel";
import { DataPanel } from "./DataPanel";
import { GeneralPanel } from "./GeneralPanel";
import { ProvidersPanel } from "./ProvidersPanel";

const TABS: Array<{ id: SettingsTab; label: string; icon: ComponentType<{ size?: number }> }> = [
  { id: "general", label: "General", icon: SlidersHorizontal },
  { id: "providers", label: "Providers", icon: PlugZap },
  { id: "data", label: "Data & diagnostics", icon: Database },
  { id: "about", label: "About", icon: Info },
];

export function SettingsModal() {
  const open = useCairn((state) => state.settingsOpen);
  const tab = useCairn((state) => state.settingsTab);
  const app = useCairn((state) => state.app);
  const dirty = useCairn((state) => state.providerEditorDirty);

  const closeSettings = useCairn((state) => state.closeSettings);
  const setSettingsTab = useCairn((state) => state.setSettingsTab);
  const setProviderEditorDirty = useCairn((state) => state.setProviderEditorDirty);
  const requestConfirm = useCairn((state) => state.requestConfirm);

  // Reset stale provider-editor dirty flags if the modal is closed elsewhere.
  useEffect(() => {
    if (!open) setProviderEditorDirty(false);
  }, [open, setProviderEditorDirty]);

  if (!open) return null;

  const guard = (action: () => void) => {
    if (tab === "providers" && dirty) {
      requestConfirm({
        title: "Discard unsaved changes?",
        body: "Your edits to this provider haven’t been saved. Leaving this page will discard them.",
        confirmLabel: "Discard changes",
        tone: "danger",
        onConfirm: () => {
          setProviderEditorDirty(false);
          action();
        },
      });
    } else {
      action();
    }
  };

  const attemptClose = () => guard(closeSettings);
  const selectTab = (next: SettingsTab) => {
    if (next === tab) return;
    guard(() => setSettingsTab(next));
  };

  return (
    <Modal
      open={open}
      onClose={attemptClose}
      labelledBy="settings-heading"
      className="settings-modal"
      backdropClassName="settings-backdrop"
    >
      <div className="settings">
        <aside className="settings__nav">
          <div className="settings__brand">
            <CairnMark size={26} />
            <span>Settings</span>
          </div>
          <nav className="settings__tabs" aria-label="Settings sections">
            {TABS.map(({ id, label, icon: Icon }) => (
              <button
                key={id}
                type="button"
                className={cx("settings-tab", tab === id && "is-active")}
                aria-current={tab === id ? "page" : undefined}
                onClick={() => selectTab(id)}
              >
                <Icon size={17} />
                <span>{label}</span>
              </button>
            ))}
          </nav>
          <div className="settings__nav-foot">
            <span className="settings__version">Cairn {app?.version ?? ""}</span>
            <span className="settings__nav-tag">Quietly yours.</span>
          </div>
        </aside>

        <div className="settings__main">
          {/* The close control lives in its own slim chrome bar above every
              panel, so it can never overlap panel headers, status pills, or
              scrolled content and sits in the same spot on every tab. */}
          <div className="settings__topbar">
            <button
              type="button"
              className="icon-btn icon-btn--md icon-btn--ghost settings__close"
              aria-label="Close settings"
              title="Close settings (Esc)"
              onClick={attemptClose}
            >
              <X size={18} />
            </button>
          </div>
          {tab === "general" && <GeneralPanel />}
          {tab === "providers" && <ProvidersPanel />}
          {tab === "data" && <DataPanel />}
          {tab === "about" && <AboutPanel />}
        </div>
      </div>
    </Modal>
  );
}
