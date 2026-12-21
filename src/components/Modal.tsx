import { useEffect, useRef, type KeyboardEvent, type ReactNode } from "react";
import { X } from "lucide-react";
import { createPortal } from "react-dom";
import { cx } from "../lib/format";

interface DialogTopbarProps {
  children?: ReactNode;
  label: string;
  onClose: () => void;
  disabled?: boolean;
}

export function DialogTopbar({ children, label, onClose, disabled }: DialogTopbarProps) {
  return (
    <header className={children ? "dialog-header" : "dialog-topbar"}>
      {children}
      <button
        type="button"
        className="icon-btn icon-btn--md icon-btn--ghost"
        aria-label={label}
        title={`${label} (Esc)`}
        disabled={disabled}
        onClick={onClose}
      >
        <X size={18} />
      </button>
    </header>
  );
}

interface ModalProps {
  open: boolean;
  onClose: () => void;
  children: ReactNode;
  labelledBy?: string;
  ariaLabel?: string;
  className?: string;
  backdropClassName?: string;
  closeOnBackdrop?: boolean;
  initialFocus?: "dialog" | "first-input";
}

/**
 * Accessible modal primitive rendered in a portal. It keeps keyboard focus
 * inside the dialog, closes on Escape or backdrop click, and restores focus to
 * the element that opened it when unmounted.
 */
export function Modal({
  open,
  onClose,
  children,
  labelledBy,
  ariaLabel,
  className,
  backdropClassName,
  closeOnBackdrop = true,
  initialFocus = "dialog",
}: ModalProps) {
  const dialogRef = useRef<HTMLDivElement>(null);
  const restoreRef = useRef<HTMLElement | null>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    if (!open) return undefined;
    restoreRef.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const dialog = dialogRef.current;
    if (dialog) {
      if (initialFocus === "first-input") {
        const input = dialog.querySelector<HTMLElement>(
          "input:not([disabled]), textarea:not([disabled]), select:not([disabled])",
        );
        (input ?? dialog).focus();
      } else {
        dialog.focus();
      }
    }
    return () => {
      const previous = restoreRef.current;
      if (previous && document.contains(previous)) {
        window.setTimeout(() => previous.focus(), 0);
      }
    };
  }, [open, initialFocus]);

  if (!open) return null;

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onCloseRef.current();
      return;
    }
    if (event.key !== "Tab") return;
    const dialog = dialogRef.current;
    if (!dialog) return;
    const focusables = Array.from(
      dialog.querySelectorAll<HTMLElement>(
        'a[href], button:not([disabled]), textarea:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])',
      ),
    ).filter((element) => element.offsetParent !== null || element === document.activeElement);
    if (focusables.length === 0) {
      event.preventDefault();
      dialog.focus();
      return;
    }
    const first = focusables[0];
    const last = focusables[focusables.length - 1];
    const active = document.activeElement;
    if (event.shiftKey) {
      if (active === first || active === dialog) {
        event.preventDefault();
        last.focus();
      }
    } else if (active === last) {
      event.preventDefault();
      first.focus();
    }
  };

  return createPortal(
    <div
      className={cx("modal-backdrop", backdropClassName)}
      onMouseDown={(event) => {
        if (closeOnBackdrop && event.target === event.currentTarget) onCloseRef.current();
      }}
    >
      <div
        ref={dialogRef}
        className={cx("modal", className)}
        role="dialog"
        aria-modal="true"
        aria-labelledby={labelledBy}
        aria-label={labelledBy ? undefined : ariaLabel}
        tabIndex={-1}
        onKeyDown={onKeyDown}
      >
        {children}
      </div>
    </div>,
    document.body,
  );
}
