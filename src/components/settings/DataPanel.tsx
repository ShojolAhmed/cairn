import { useEffect, useRef, useState } from "react";
import {
  Check,
  Copy,
  Database,
  FolderOpen,
  HardDrive,
  MessageSquareText,
  RefreshCw,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { Transfer } from "./Transfer";
import { copyText, cx } from "../../lib/format";
import { useCairn } from "../../store/useCairn";
import { Spinner } from "../Primitives";

function CopyPathButton({ value, label }: { value: string; label: string }) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<number | null>(null);

  useEffect(
    () => () => {
      if (timer.current !== null) window.clearTimeout(timer.current);
    },
    [],
  );

  return (
    <button
      type="button"
      className={cx("icon-btn icon-btn--sm icon-btn--ghost", copied && "is-success")}
      aria-label={copied ? `${label} copied` : `Copy ${label}`}
      title={copied ? "Copied" : `Copy ${label}`}
      onClick={async () => {
        const ok = await copyText(value);
        if (!ok) return;
        setCopied(true);
        if (timer.current !== null) window.clearTimeout(timer.current);
        timer.current = window.setTimeout(() => setCopied(false), 1800);
      }}
    >
      {copied ? <Check size={14} /> : <Copy size={14} />}
    </button>
  );
}

export function DataPanel() {
  const diagnostics = useCairn((state) => state.diagnostics);
  const loading = useCairn((state) => state.diagnosticsLoading);
  const conversationCount = useCairn((state) => state.conversations.length);
  const loadDiagnostics = useCairn((state) => state.loadDiagnostics);
  const openDataFolder = useCairn((state) => state.openDataFolder);
  const clearAllConversations = useCairn((state) => state.clearAllConversations);
  const requestConfirm = useCairn((state) => state.requestConfirm);

  useEffect(() => {
    void loadDiagnostics();
  }, [loadDiagnostics]);

  const confirmClear = () => {
    requestConfirm({
      title: "Delete all conversations?",
      body: "Every conversation and message will be permanently removed from this device. Provider settings and API keys are kept. This cannot be undone.",
      confirmLabel: "Delete all conversations",
      tone: "danger",
      onConfirm: async () => {
        await clearAllConversations();
        await loadDiagnostics();
      },
    });
  };

  return (
    <div className="settings-panel">
      <header className="panel-header panel-header--row">
        <div>
          <h2 id="settings-heading" className="panel-title">
            Data &amp; diagnostics
          </h2>
          <p className="panel-subtitle">
            Everything Cairn stores lives on this device. Here’s where, and how to tidy it up.
          </p>
        </div>
        <button
          type="button"
          className="btn btn--sm btn--secondary"
          onClick={() => void loadDiagnostics()}
          disabled={loading}
        >
          {loading ? <Spinner size={14} /> : <RefreshCw size={14} />}
          Refresh
        </button>
      </header>

      {!diagnostics ? (
        <div className="panel-loading" role="status">
          {loading ? (
            <>
              <Spinner size={18} /> Reading diagnostics…
            </>
          ) : (
            <>
              Diagnostics aren’t available yet.
              <button type="button" className="link-btn" onClick={() => void loadDiagnostics()}>
                Try again
              </button>
            </>
          )}
        </div>
      ) : (
        <>
          <div className="stat-grid">
            <div className="stat-card">
              <span className="stat-card__icon tone-spruce" aria-hidden="true">
                <MessageSquareText size={17} />
              </span>
              <div>
                <div className="stat-card__value">{diagnostics.conversationCount.toLocaleString()}</div>
                <div className="stat-card__label">Conversations</div>
              </div>
            </div>
            <div className="stat-card">
              <span className="stat-card__icon tone-amber" aria-hidden="true">
                <Database size={17} />
              </span>
              <div>
                <div className="stat-card__value">{diagnostics.messageCount.toLocaleString()}</div>
                <div className="stat-card__label">Messages</div>
              </div>
            </div>
            <div className="stat-card">
              <span className="stat-card__icon tone-slate" aria-hidden="true">
                <HardDrive size={17} />
              </span>
              <div>
                <div className="stat-card__value">{diagnostics.providerCount.toLocaleString()}</div>
                <div className="stat-card__label">Providers</div>
              </div>
            </div>
          </div>

          <section className="settings-section">
            <div className="settings-section__intro settings-section__intro--row">
              <div>
                <h3 className="settings-section__title">Local storage</h3>
                <p className="settings-section__copy">
                  Conversations are stored in SQLite. Logs help diagnose connection issues and
                  never include API keys or message contents.
                </p>
              </div>
              <button
                type="button"
                className="btn btn--sm btn--secondary"
                onClick={() => void openDataFolder()}
              >
                <FolderOpen size={14} />
                Open data folder
              </button>
            </div>

            <dl className="path-list">
              <div className="path-row">
                <dt>Application</dt>
                <dd>
                  <span className="path-row__value">
                    Cairn {diagnostics.app.version} · {diagnostics.os}/{diagnostics.arch}
                  </span>
                </dd>
              </div>
              <div className="path-row">
                <dt>Data folder</dt>
                <dd>
                  <code className="path-row__value">{diagnostics.dataDir}</code>
                  <CopyPathButton value={diagnostics.dataDir} label="data folder path" />
                </dd>
              </div>
              <div className="path-row">
                <dt>Database</dt>
                <dd>
                  <code className="path-row__value">{diagnostics.dbPath}</code>
                  <CopyPathButton value={diagnostics.dbPath} label="database path" />
                </dd>
              </div>
              <div className="path-row">
                <dt>Logs</dt>
                <dd>
                  <code className="path-row__value">{diagnostics.logDir}</code>
                  <CopyPathButton value={diagnostics.logDir} label="log folder path" />
                </dd>
              </div>
            </dl>

            <div className="info-callout">
              <ShieldCheck size={16} aria-hidden="true" />
              <p>
                API keys are kept in your operating system’s credential vault, separate from the
                conversation database.
              </p>
            </div>
          </section>

          <Transfer />
          <section className="settings-section settings-section--danger">
            <div className="settings-section__intro settings-section__intro--row">
              <div>
                <h3 className="settings-section__title">Clear conversation history</h3>
                <p className="settings-section__copy">
                  Permanently delete all conversations and their messages from this device.
                  Providers, models, and API keys stay configured.
                </p>
              </div>
              <button
                type="button"
                className="btn btn--sm btn--danger-outline"
                onClick={confirmClear}
                disabled={conversationCount === 0}
              >
                <Trash2 size={14} />
                Delete all conversations
              </button>
            </div>
            {conversationCount === 0 && (
              <p className="field-hint">There are no saved conversations to delete.</p>
            )}
          </section>
        </>
      )}
    </div>
  );
}
