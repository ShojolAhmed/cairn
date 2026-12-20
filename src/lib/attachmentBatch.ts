import type { Attachment } from "../types";

// Check the encoded budget before reading any file. Core verifies the bytes
// and formats during preview and revalidates the complete message on send.
export async function prepareBatch(
  files: File[],
  existing: Attachment[],
  preview: (file: Attachment) => Promise<Attachment>,
  signal: AbortSignal,
) {
  if (existing.length + files.length > 4) throw Error("Attach up to four files per message.");
  let size = existing.reduce((total, file) => total + file.data.length, 0);
  for (const file of files) {
    if (!file.size) throw Error("Choose non-empty files instead of folders or empty files.");
    if (file.size > 10_000_000) throw Error("Each file must be 10 MB or smaller.");
    size += 4 * Math.ceil(file.size / 3);
  }
  if (size > 16_000_000) throw Error("Keep combined files within 12 MB.");

  const results: Attachment[] = [];
  for (const file of files) {
    signal.throwIfAborted();
    const data = await readFile(file, signal);
    signal.throwIfAborted();
    results.push(await preview({ name: file.name, mime: file.type, data }));
    signal.throwIfAborted();
  }
  return results;
}

function readFile(file: File, signal: AbortSignal) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    const abort = () => reader.abort();
    reader.onload = () => resolve(String(reader.result).split(",")[1]);
    reader.onerror = () => reject(Error("Cannot read " + file.name + "."));
    reader.onabort = () => reject(signal.reason);
    reader.onloadend = () => signal.removeEventListener("abort", abort);
    signal.addEventListener("abort", abort, { once: true });
    reader.readAsDataURL(file);
  });
}
