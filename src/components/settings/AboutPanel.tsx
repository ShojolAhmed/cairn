import { version } from "../../../package.json";
import { KeyRound, Laptop, Layers, ShieldCheck } from "lucide-react";
import { modKeyLabel } from "../../lib/format";
import { useCairn } from "../../store/useCairn";
import { CairnMark } from "../Brand";
import { Kbd } from "../Primitives";

const SHORTCUTS: Array<{ keys: string[]; label: string }> = [
  { keys: [modKeyLabel, "N"], label: "New conversation" },
  { keys: [modKeyLabel, "K"], label: "Search conversations" },
  { keys: [modKeyLabel, "B"], label: "Show or hide the sidebar" },
  { keys: [modKeyLabel, ","], label: "Open settings" },
  { keys: ["Esc"], label: "Close dialogs, menus, or cancel editing" },
];

const PRIVACY_POINTS = [
  {
    icon: KeyRound,
    title: "Keys in your system vault",
    copy: "API keys live in Windows Credential Manager, macOS Keychain, or Secret Service — never in the database, exports, or logs.",
  },
  {
    icon: Laptop,
    title: "Conversations stay local",
    copy: "History is stored in a local SQLite file. Cairn has no account, no sync service, and no telemetry.",
  },
  {
    icon: Layers,
    title: "Direct to your provider",
    copy: "Requests go straight from this app to the provider you choose, using the models and parameters you configure.",
  },
];

export function AboutPanel() {
  const app = useCairn((state) => state.app);
  const providers = useCairn((state) => state.providers);
  const activeModel = useCairn((state) => state.settings.activeModel);

  return (
    <div className="settings-panel">
      <header className="panel-header panel-header--about">
        <CairnMark size={52} className="about-mark" />
        <div>
          <h2 id="settings-heading" className="panel-title">
            {app?.name ?? "Cairn"}
          </h2>
          <p className="panel-subtitle about-tagline">{app?.tagline ?? "A quieter way to think with AI."}</p>
        </div>
        <span className="version-chip">Version {app?.version ?? version}</span>
      </header>

      <p className="about-lead">
        Cairn is a calm, extensible desktop workspace for thinking with AI. One quiet place for
        the models you already use — with your keys, your parameters, and your history kept close.
      </p>

      <section className="settings-section">
        <div className="settings-section__intro">
          <h3 className="settings-section__title">Private by design</h3>
        </div>
        <ul className="about-points">
          {PRIVACY_POINTS.map(({ icon: Icon, title, copy }) => (
            <li key={title} className="about-point">
              <span className="about-point__icon" aria-hidden="true">
                <Icon size={17} />
              </span>
              <div>
                <p className="about-point__title">{title}</p>
                <p className="about-point__copy">{copy}</p>
              </div>
            </li>
          ))}
        </ul>
      </section>

      <section className="settings-section">
        <div className="settings-section__intro">
          <h3 className="settings-section__title">Keyboard shortcuts</h3>
          <p className="settings-section__copy">A few keys to move around without reaching for the mouse.</p>
        </div>
        <ul className="shortcut-list">
          {SHORTCUTS.map(({ keys, label }) => (
            <li key={label}>
              <span>{label}</span>
              <span className="shortcut-list__keys">
                {keys.map((key) => (
                  <Kbd key={key}>{key}</Kbd>
                ))}
              </span>
            </li>
          ))}
        </ul>
      </section>

      <section className="settings-section">
        <div className="settings-section__intro">
          <h3 className="settings-section__title">Built on open foundations</h3>
          <p className="settings-section__copy">
            Cairn’s core is written in Rust with a shared service layer, a Tauri desktop shell, and
            a React interface. Providers, models, and even interfaces are designed to be extended
            without disturbing what already works.
          </p>
        </div>
        <div className="about-facts">
          <div className="about-fact">
            <ShieldCheck size={15} aria-hidden="true" />
            <span>{providers.length} providers configured</span>
          </div>
          <div className="about-fact">
            <Layers size={15} aria-hidden="true" />
            <span>{activeModel ? `Active model: ${activeModel}` : "No model selected yet"}</span>
          </div>
        </div>
      </section>

      <footer className="about-footer">
        <span>Made for focused work.</span>
        <span>© {new Date().getFullYear()} Cairn</span>
      </footer>
    </div>
  );
}
