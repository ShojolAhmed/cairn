import { ChevronRight, FileText } from "lucide-react";
import type { Attachment } from "../types";

export function AttachmentPreview({
  file,
  compact = false,
}: {
  file: Attachment;
  compact?: boolean;
}) {
  if (!file.text)
    return (
      <img
        className={compact ? "attachment-thumb" : "attachment-image"}
        src={"data:" + file.mime + ";base64," + file.data}
        alt={file.name}
        title={file.name}
      />
    );
  return (
    <details className="document-preview">
      <summary title={file.name}>
        <FileText size={16} aria-hidden="true" />
        <span>{file.name}</span>
        <ChevronRight size={14} aria-hidden="true" />
      </summary>
      <pre>{file.text}</pre>
    </details>
  );
}
