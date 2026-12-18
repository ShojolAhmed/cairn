import type { ErrorCode, ErrorDiagnostics, ErrorPayload } from "../types";

const KNOWN_CODES: ErrorCode[] = [
  "validation",
  "not_found",
  "conflict",
  "storage",
  "secrets",
  "network",
  "timeout",
  "cancelled",
  "provider_auth",
  "provider_rate_limit",
  "provider_context_length",
  "provider_model_not_found",
  "provider_invalid_request",
  "provider_unavailable",
  "provider_stream",
  "provider_response",
  "provider_blocked",
  "internal",
];

export function isErrorPayload(value: unknown): value is ErrorPayload {
  if (!value || typeof value !== "object") return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.message === "string" &&
    KNOWN_CODES.includes(candidate.code as ErrorCode)
  );
}

/** Tauri rejects commands with the serialized `ErrorPayload`; normalise anything else. */
export function toErrorPayload(error: unknown): ErrorPayload {
  if (isErrorPayload(error)) return error;
  if (typeof error === "string") {
    return { code: "internal", message: error, retryable: false };
  }
  if (error instanceof Error) {
    return { code: "internal", message: error.message, retryable: false };
  }
  return {
    code: "internal",
    message: "Something went wrong inside Cairn. Try again, and check the log if it keeps happening.",
    retryable: false,
  };
}

const TITLES: Record<ErrorCode, string> = {
  validation: "Check your setup",
  not_found: "Not found",
  conflict: "That conflicts with something else",
  storage: "Local storage problem",
  secrets: "Credential vault unavailable",
  network: "Couldn’t reach the provider",
  timeout: "The request timed out",
  cancelled: "Generation cancelled",
  provider_auth: "Authentication failed",
  provider_rate_limit: "Rate limit reached",
  provider_context_length: "This conversation is too long",
  provider_model_not_found: "Model not available",
  provider_invalid_request: "The provider rejected the request",
  provider_unavailable: "The provider is unavailable",
  provider_stream: "The response was interrupted",
  provider_response: "Unexpected response from the provider",
  provider_blocked: "The provider blocked this request",
  internal: "Something went wrong",
};

export function errorTitle(error: ErrorPayload): string {
  return TITLES[error.code] ?? TITLES.internal;
}

/** A short, actionable next step shown under the provider's own message. */
export function errorHint(error: ErrorPayload): string | null {
  switch (error.code) {
    case "provider_auth":
      return "Check the API key and make sure it is active for this provider. You can update it in Settings → Providers.";
    case "provider_rate_limit": {
      const wait = error.retryAfterSecs
        ? ` Try again in about ${error.retryAfterSecs} second${error.retryAfterSecs === 1 ? "" : "s"}.`
        : " Wait a moment and try again.";
      return `The provider is limiting how quickly you can send requests.${wait}`;
    }
    case "provider_context_length":
      return "Start a new conversation, shorten your message, or lower max output tokens in provider settings.";
    case "provider_model_not_found":
      return "The selected model may have been retired or renamed. Fetch the provider’s models or update the model ID in Settings → Providers.";
    case "provider_invalid_request":
      return "Review the model ID, sampling parameters, reasoning settings, and extra request body in Settings → Providers.";
    case "provider_unavailable":
      return "The provider may be overloaded or temporarily offline. Try again shortly.";
    case "provider_stream":
      return "The connection ended before the reply finished. Any partial reply was kept — regenerate to try again.";
    case "provider_blocked":
      return "The provider’s safety system declined this request. Try rephrasing your message.";
    case "network":
      return "Check your internet connection and the provider’s base URL. For local providers like Ollama, make sure the app is running.";
    case "timeout":
      return "The provider took too long to respond. Try again, or choose a faster model.";
    case "secrets":
      return "Cairn could not access the operating system credential vault. Re-enter the API key in Settings → Providers.";
    case "storage":
      return "Check that the data folder is writable and has free space, then try again.";
    case "provider_response":
      return "The provider returned something Cairn could not read. Confirm the API format and base URL in Settings → Providers.";
    default:
      return null;
  }
}

/** Errors that are best resolved by opening the failing provider's settings. */
export function suggestsProviderSettings(error: ErrorPayload): boolean {
  return (
    error.code === "provider_auth" ||
    error.code === "provider_model_not_found" ||
    error.code === "provider_context_length" ||
    error.code === "provider_invalid_request" ||
    error.code === "provider_response" ||
    error.code === "secrets"
  );
}

export function errorDetails(error: ErrorPayload): string {
  const parts: string[] = [];
  if (error.status) parts.push(`HTTP ${error.status}`);
  if (error.code !== "internal") parts.push(error.code);
  return parts.join(" · ");
}

export interface DiagnosticRow {
  label: string;
  value: string;
}

/** True when there is anything worth showing behind "Technical details". */
export function hasDiagnostics(error: ErrorPayload | null | undefined): boolean {
  const diagnostics = error?.diagnostics;
  if (!diagnostics) return false;
  return Boolean(
    diagnostics.endpoint ||
      diagnostics.statusText ||
      diagnostics.requestId ||
      diagnostics.contentType ||
      diagnostics.responseBody ||
      diagnostics.transportError,
  );
}

/** Ordered key/value rows for the technical details panel. */
export function diagnosticsRows(diagnostics: ErrorDiagnostics): DiagnosticRow[] {
  const rows: DiagnosticRow[] = [];
  const request = [diagnostics.method, diagnostics.endpoint].filter(Boolean).join(" ");
  if (request) rows.push({ label: "Request", value: request });
  if (diagnostics.statusText) rows.push({ label: "Status", value: diagnostics.statusText });
  if (diagnostics.requestId) rows.push({ label: "Request ID", value: diagnostics.requestId });
  if (diagnostics.contentType) rows.push({ label: "Content-Type", value: diagnostics.contentType });
  if (diagnostics.transportError) {
    rows.push({ label: "Transport", value: diagnostics.transportError });
  }
  return rows;
}

/** Plain-text rendering used by the "Copy" button in the diagnostics panel. */
export function formatDiagnosticsText(diagnostics: ErrorDiagnostics): string {
  const lines = diagnosticsRows(diagnostics).map((row) => `${row.label}: ${row.value}`);
  if (diagnostics.responseBody) {
    if (lines.length > 0) lines.push("");
    lines.push("Response body:", diagnostics.responseBody);
  }
  return lines.join("\n");
}
