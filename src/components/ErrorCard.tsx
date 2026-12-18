import { CircleAlert, RotateCcw, Settings2, Timer } from "lucide-react";
import { errorDetails, errorHint, errorTitle, suggestsProviderSettings } from "../lib/errors";
import type { ErrorPayload } from "../types";
import { ErrorDiagnosticsPanel } from "./ErrorDiagnostics";

interface ErrorCardProps {
  error: ErrorPayload;
  providerId?: string | null;
  canRetry: boolean;
  retrying?: boolean;
  onRetry: () => void;
  onOpenSettings: (providerId?: string) => void;
}

export function ErrorCard({
  error,
  providerId,
  canRetry,
  retrying = false,
  onRetry,
  onOpenSettings,
}: ErrorCardProps) {
  const hint = errorHint(error);
  const showSettings = suggestsProviderSettings(error) && Boolean(providerId);
  // Retrying only makes sense for transient failures. A context-length or
  // invalid-request error would fail the same way again, so offer settings
  // instead of a misleading retry button.
  const showRetry = canRetry && error.retryable;
  const details = errorDetails(error);

  return (
    <div className="error-card" role="alert">
      <div className="error-card__icon" aria-hidden="true">
        <CircleAlert size={18} />
      </div>
      <div className="error-card__body">
        <div className="error-card__header">
          <h3 className="error-card__title">{errorTitle(error)}</h3>
          {details && <span className="error-card__meta">{details}</span>}
        </div>
        <p className="error-card__message">{error.message}</p>
        {hint && <p className="error-card__hint">{hint}</p>}
        {error.retryAfterSecs ? (
          <p className="error-card__retry-after">
            <Timer size={13} aria-hidden="true" />
            Provider asked to wait about {error.retryAfterSecs} second
            {error.retryAfterSecs === 1 ? "" : "s"}.
          </p>
        ) : null}
        {error.diagnostics && <ErrorDiagnosticsPanel diagnostics={error.diagnostics} />}
        {(showRetry || showSettings) && (
          <div className="error-card__actions">
            {showRetry && (
              <button
                type="button"
                className="btn btn--sm btn--secondary"
                onClick={onRetry}
                disabled={retrying}
              >
                <RotateCcw size={14} className={retrying ? "spin" : undefined} />
                {retrying ? "Retrying…" : "Try again"}
              </button>
            )}
            {showSettings && (
              <button
                type="button"
                className="btn btn--sm btn--ghost"
                onClick={() => onOpenSettings(providerId ?? undefined)}
              >
                <Settings2 size={14} />
                Provider settings
              </button>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
