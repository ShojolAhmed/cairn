import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { api } from "../lib/api";
import { prepareBatch } from "../lib/attachmentBatch";
import { chatSelection, NEW_KEY, useCairn } from "../store/useCairn";

export function useAttachments(chat: RefObject<HTMLElement | null>) {
  const key = useCairn((s) => s.activeConversationId ?? NEW_KEY);
  const files = useCairn((s) => s.files[key]);
  const limits = useCairn((s) => s.settings.attachmentLimits);
  const starting = useCairn((s) => s.starting);
  const loading = useCairn((s) => s.loadingConversationId === key);
  const [reading, setReading] = useState(false);
  const [dragging, setDragging] = useState(false);
  const job = useRef<AbortController | null>(null);
  const blocked = reading
    ? "Preparing attachments…"
    : starting
      ? "Sending message…"
      : loading
        ? "Opening conversation…"
        : files?.length >= limits.maxFiles
          ? "Remove a file to attach another"
          : null;

  const cancel = useCallback(() => {
    job.current?.abort();
    job.current = null;
    setReading(false);
  }, []);

  useEffect(() => cancel, [key, cancel]);

  const attach = useCallback(async (selected: File[]) => {
    if (!selected.length || job.current) return;
    const controller = new AbortController();
    const { signal } = controller;
    job.current = controller;
    setReading(true);
    try {
      if (blocked) throw Error(blocked);
      const state = useCairn.getState();
      const provider = chatSelection(state)?.provider;
      const budget = provider && state.attachmentPolicy
        ? { name: provider.name, ...state.attachmentPolicy.imageBudgets[provider.format] }
        : undefined;
      const prepared = await prepareBatch(selected, files ?? [], limits, budget, async (file) => {
        const id = crypto.randomUUID();
        const stop = () => void api.cancelPreview(id).catch(() => undefined);
        signal.addEventListener("abort", stop);
        try {
          return await api.previewFile(id, file);
        } finally {
          signal.removeEventListener("abort", stop);
        }
      }, signal);
      if (signal.aborted || (useCairn.getState().activeConversationId ?? NEW_KEY) !== key) return;
      useCairn.setState((s) => ({
        files: { ...s.files, [key]: [...(s.files[key] ?? []), ...prepared] },
      }));
    } catch (error) {
      if (signal.aborted) return;
      useCairn.getState().pushToast({
        tone: "error",
        title: "Could not attach files",
        message: (error as Error).message ?? String(error),
      });
    } finally {
      if (job.current === controller) {
        job.current = null;
        setReading(false);
      }
    }
  }, [blocked, files, key, limits]);

  useEffect(() => {
    const clear = () => setDragging(false);
    // Suppress file navigation throughout the window, but leave text drags alone.
    function handle(event: DragEvent) {
      const transfer = event.dataTransfer;
      if (!transfer?.types.includes("Files")) return;
      event.preventDefault();
      const inside =
        event.target instanceof Node &&
        !!chat.current?.contains(event.target) &&
        !document.querySelector('[aria-modal="true"]');
      if (event.type === "drop") {
        clear();
        if (inside) void attach(Array.from(transfer.files));
        return;
      }
      transfer.dropEffect = inside && !blocked ? "copy" : "none";
      setDragging(inside);
    }
    function leave(event: DragEvent) {
      if (!(event.relatedTarget instanceof Node) || !chat.current?.contains(event.relatedTarget)) {
        clear();
      }
    }
    document.addEventListener("dragenter", handle, true);
    document.addEventListener("dragover", handle, true);
    document.addEventListener("drop", handle, true);
    document.addEventListener("dragleave", leave, true);
    window.addEventListener("dragend", clear);
    window.addEventListener("blur", clear);
    return () => {
      document.removeEventListener("dragenter", handle, true);
      document.removeEventListener("dragover", handle, true);
      document.removeEventListener("drop", handle, true);
      document.removeEventListener("dragleave", leave, true);
      window.removeEventListener("dragend", clear);
      window.removeEventListener("blur", clear);
    };
  }, [chat, attach, blocked]);

  return { files, reading, attach, cancel, dragging, blocked, maxFiles: limits.maxFiles };
}
