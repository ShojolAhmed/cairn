import { useEffect, useId, useRef, useState } from "react";
import { Check, ChevronRight, Copy } from "lucide-react";
import {
  diagnosticsRows,
  formatDiagnosticsText,
} from "../lib/errors";
import { copyText, cx } from "../lib/format";
import type { ErrorDiagnostics } from "../types";

interface ErrorDiagnosticsProps {
  diagnostics: ErrorDiagnostics;
  /** Start expanded (used by tests or when the user explicitly asks for detail). */
  defaultOpen?: boolean;
}

/**
 * Collapsible, opt-in wire details for a failed request. Standard users only
 * ever see the friendly error card; advanced users can expand this to inspect
 * the endpoint, status, request ID, content type, and the provider's own
 * (redacted) response body, then copy it for a bug report or support ticket.
 */
export function ErrorDiagnosticsPanel({
  diagnostics,
  defaultOpen = false,
}: ErrorDiagnosticsProps) {
  const [open, setOpen] = useState(defaultOpen);
  const [copyState, setCopyState] = useState<"idle" | "copied" | "failed">("idle");
  const panelId = useId();
  const timer = useRef<number | null>(null);

  useEffect(
    () => () => {
      if (timer.current !== null) window.clearTimeout(timer.current);
    },
    [],
  );

  const rows = diagnosticsRows(diagnostics);
  const hasContent = rows.length > 0 || Boolean(diagnostics.responseBody);
  if (!hasContent) return null;

  const onCopy = async () => {
    const ok = await copyText(formatDiagnosticsText(diagnostics));
    setCopyState(ok ? "copied" : "failed");
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setCopyState("idle"), 1800);
  };

  return (
    <div className={cx("diagnostics", open && "is-open")}>
      <div className="diagnostics__bar">
        <button
          type="button"
          className="diagnostics__toggle"
          aria-expanded={open}
          aria-controls={panelId}
          onClick={() => setOpen((value) => !value)}
        >
          <ChevronRight size={14} className="diagnostics__chevron" aria-hidden="true" />
          <span>Technical details</span>
        </button>
        {open && (
          <button
            type="button"
            className={cx(
              "diagnostics__copy",
              copyState === "copied" && "is-copied",
              copyState === "failed" && "is-failed",
            )}
            onClick={() => void onCopy()}
            aria-label={
              copyState === "copied"
                ? "Technical details copied"
                : copyState === "failed"
                  ? "Copy failed"
                  : "Copy technical details"
            }
          >
            {copyState === "copied" ? (
              <Check size={13} aria-hidden="true" />
            ) : (
              <Copy size={13} aria-hidden="true" />
            )}
            <span>
              {copyState === "copied"
                ? "Copied"
                : copyState === "failed"
                  ? "Copy failed"
                  : "Copy details"}
            </span>
          </button>
        )}
      </div>
      {open && (
        <div className="diagnostics__panel" id={panelId}>
          {rows.length > 0 && (
            <dl className="diagnostics__rows">
              {rows.map((row) => (
                <div className="diagnostics__row" key={row.label}>
                  <dt>{row.label}</dt>
                  <dd>{row.value}</dd>
                </div>
              ))}
            </dl>
          )}
          {diagnostics.responseBody && (
            <div className="diagnostics__body">
              <span className="diagnostics__body-label">Response body</span>
              <pre className="diagnostics__pre">{diagnostics.responseBody}</pre>
            </div>
          )}
          <p className="diagnostics__note">
            API keys and query credentials are redacted automatically. Response bodies can
            still contain account details, so review before sharing.
          </p>
        </div>
      )}
    </div>
  );
}
