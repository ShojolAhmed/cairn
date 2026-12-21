import type { Attachment, AttachmentLimits, ImageBudget } from "../types";

// Check the raw byte budget before reading any file. Core verifies the bytes
// and formats during preview and revalidates the complete message on send.
export async function prepareBatch(
  files: File[],
  existing: Attachment[],
  limits: AttachmentLimits,
  provider: (ImageBudget & { name: string }) | undefined,
  preview: (file: Attachment) => Promise<Attachment>,
  signal: AbortSignal,
) {
  if (existing.length + files.length > limits.maxFiles)
    throw Error(`The attachment limit is ${limits.maxFiles} per message.`);
  let size = 0;
  let images = 0;
  function add(bytes: number, image: boolean) {
    const max = image ? limits.imageMb : limits.documentMb;
    if (bytes > max * 1_000_000)
      throw Error(`The ${image ? "image" : "document"} limit is ${max} MB.`);
    if (image) {
      images += bytes;
      if (provider && bytes > provider.perImageMb * 1_000_000)
        throw Error(`Cairn allows up to ${provider.perImageMb} MB per image for ${provider.name}.`);
    }
    size += bytes;
  }
  for (const { data, mime } of existing) {
    const padding = data.endsWith("==") ? 2 : data.endsWith("=") ? 1 : 0;
    add(data.length / 4 * 3 - padding, mime.startsWith("image/"));
  }
  for (const file of files) {
    if (!file.size) throw Error("Choose non-empty files instead of folders or empty files.");
    add(file.size, file.type.startsWith("image/"));
  }
  if (size > limits.totalMb * 1_000_000)
    throw Error(`Keep combined files within ${limits.totalMb} MB.`);
  if (provider && images > provider.historyMb * 1_000_000)
    throw Error(`Keep images within ${provider.historyMb} MB for ${provider.name}.`);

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
