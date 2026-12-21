import type { Attachment, AttachmentLimits, InlineRule, ProviderConfig } from "../types";

export function inlineRule(provider?: ProviderConfig, rules?: InlineRule[]) {
  if (!provider || !rules) return undefined;
  try {
    const host = new URL(provider.baseUrl).hostname.replace(/\.$/, "");
    return rules.find((rule) => rule.host === host && rule.format === provider.format);
  } catch {
    return undefined;
  }
}

// Check the raw byte budget before reading any file. Core verifies the bytes
// and formats during preview and revalidates the complete message on send.
export async function prepareBatch(
  files: File[],
  existing: Attachment[],
  limits: AttachmentLimits,
  rule: InlineRule | undefined,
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
      const encoded = Math.ceil(bytes / 3) * 4;
      images += encoded;
      if (rule?.encodedImageMb && encoded > rule.encodedImageMb * 1_000_000)
        throw Error(`${rule.host} allows up to ${rule.encodedImageMb} MB per Base64 image.`);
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
  // Lower bound only. Core measures the actual adapter body including prior turns.
  if (rule && images >= rule.requestMb * 1_000_000)
    throw Error(`Encoded images leave no room in the ${rule.requestMb} MB request for ${rule.host}.`);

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
