import { TriangleAlert } from "lucide-react";
import { toErrorPayload } from "../lib/errors";
import { useCairn } from "../store/useCairn";
import { DialogTopbar, Modal } from "./Modal";

export function ConfirmDialog() {
  const confirm = useCairn((state) => state.confirm);
  const closeConfirm = useCairn((state) => state.closeConfirm);
  const pushToast = useCairn((state) => state.pushToast);

  if (!confirm) return null;
  const danger = confirm.tone === "danger";

  const run = () => {
    const action = confirm.onConfirm;
    closeConfirm();
    void Promise.resolve()
      .then(action)
      .catch((error) => {
        const payload = toErrorPayload(error);
        pushToast({ tone: "error", title: "That didn’t work", message: payload.message });
      });
  };

  return (
    <Modal
      open
      onClose={closeConfirm}
      labelledBy="confirm-title"
      className="dialog-panel confirm-dialog"
      backdropClassName="modal-backdrop--top"
    >
      <DialogTopbar label="Close confirmation" onClose={closeConfirm} />
      <div className="dialog-body">
        <div className="confirm-dialog__body">
          <span className={`confirm-dialog__icon ${danger ? "is-danger" : ""}`} aria-hidden="true">
            <TriangleAlert size={20} />
          </span>
          <div>
            <h2 id="confirm-title" className="dialog-title">
              {confirm.title}
            </h2>
            <p className="confirm-dialog__copy">{confirm.body}</p>
          </div>
        </div>
      </div>
      <footer className="dialog-footer">
        <button type="button" className="btn btn--secondary" onClick={closeConfirm} autoFocus>
          {confirm.cancelLabel ?? "Cancel"}
        </button>
        <button
          type="button"
          className={`btn ${danger ? "btn--danger" : "btn--primary"}`}
          onClick={run}
        >
          {confirm.confirmLabel}
        </button>
      </footer>
    </Modal>
  );
}
