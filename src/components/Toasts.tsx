import { CheckCircle2, CircleAlert, Info, X } from "lucide-react";
import { cx } from "../lib/format";
import { useCairn } from "../store/useCairn";

export function Toasts() {
  const toasts = useCairn((state) => state.toasts);
  const dismissToast = useCairn((state) => state.dismissToast);

  return (
    <div className="toasts" aria-live="polite" aria-relevant="additions">
      {toasts.map((toast) => {
        const Icon =
          toast.tone === "success" ? CheckCircle2 : toast.tone === "error" ? CircleAlert : Info;
        return (
          <div
            key={toast.id}
            className={cx("toast", `toast--${toast.tone}`)}
            role={toast.tone === "error" ? "alert" : "status"}
          >
            <span className="toast__icon" aria-hidden="true">
              <Icon size={18} />
            </span>
            <div className="toast__content">
              <p className="toast__title">{toast.title}</p>
              {toast.message && <p className="toast__message">{toast.message}</p>}
              {toast.action && (
                <button
                  type="button"
                  className="toast__action"
                  onClick={() => {
                    toast.action?.onClick();
                    dismissToast(toast.id);
                  }}
                >
                  {toast.action.label}
                </button>
              )}
            </div>
            <button
              type="button"
              className="toast__close"
              aria-label="Dismiss notification"
              onClick={() => dismissToast(toast.id)}
            >
              <X size={14} />
            </button>
          </div>
        );
      })}
    </div>
  );
}
