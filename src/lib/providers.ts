import type {
  GenerationParams,
  ProviderConfig,
  ProviderDraft,
  ProviderFormat,
  ReasoningConfig,
  ReasoningDialect,
  ReasoningEffort,
} from "../types";

export const FORMAT_LABELS: Record<ProviderFormat, string> = {
  openai_chat: "OpenAI-compatible",
  anthropic_messages: "Anthropic Messages",
  gemini: "Google Gemini",
};

export const FORMAT_HINTS: Record<ProviderFormat, string> = {
  openai_chat: "Chat Completions API at /chat/completions. Works with OpenAI, OpenRouter, Ollama, and most gateways.",
  anthropic_messages: "Native Anthropic Messages API at /v1/messages, with native extended thinking.",
  gemini: "Native Google Gemini API at /v1beta/models, with native thinking budgets.",
};

export function defaultDialect(format: ProviderFormat): ReasoningDialect {
  switch (format) {
    case "openai_chat":
      return "effort";
    case "anthropic_messages":
    case "gemini":
      return "native";
  }
}

export function thinkingBudget(format: ProviderFormat, effort: ReasoningEffort): number | null {
  if (format === "anthropic_messages") {
    return effort === "low" ? 2048 : effort === "medium" ? 8192 : 16384;
  }
  if (format === "gemini") {
    return effort === "low" ? 2048 : effort === "medium" ? 8192 : 24576;
  }
  return null;
}

export function isProviderReady(provider: ProviderConfig): boolean {
  return provider.models.length > 0 && (!provider.requiresApiKey || provider.hasApiKey);
}

export function providerModels(provider: ProviderConfig): string[] {
  return provider.models;
}

export function providerStatus(provider: ProviderConfig): { label: string; tone: "ready" | "warn" | "idle" } {
  if (provider.requiresApiKey && !provider.hasApiKey) {
    return { label: "API key needed", tone: "warn" };
  }
  if (provider.models.length === 0) {
    return { label: "No models", tone: "warn" };
  }
  if (!provider.requiresApiKey && !provider.hasApiKey) {
    return { label: "Ready · no key", tone: "ready" };
  }
  return { label: "Ready", tone: "ready" };
}

export function providerMonogram(name: string): string {
  const trimmed = name.trim();
  if (!trimmed) return "?";
  const words = trimmed.split(/\s+/);
  if (words.length >= 2 && /^[A-Za-z]/.test(words[1])) {
    return (words[0][0] + words[1][0]).toUpperCase();
  }
  return trimmed.slice(0, 2).toUpperCase();
}

/** A deterministic visual tone for custom provider monograms. */
export function providerTone(provider: Pick<ProviderConfig, "id" | "builtin" | "format">): string {
  if (provider.id === "openai") return "spruce";
  if (provider.id === "anthropic") return "amber";
  if (provider.id === "gemini") return "slate";
  if (provider.id === "openrouter") return "plum";
  if (provider.id === "ollama") return "stone";
  let hash = 0;
  for (let i = 0; i < provider.id.length; i += 1) {
    hash = (hash * 31 + provider.id.charCodeAt(i)) >>> 0;
  }
  return ["spruce", "amber", "plum", "slate"][hash % 4];
}

export function defaultParams(): GenerationParams {
  return {
    maxTokens: null,
    temperature: null,
    topP: null,
    streaming: true,
    maxTokensField: "auto",
  };
}

export function buildDraftFromProvider(provider: ProviderConfig): ProviderDraft {
  return {
    id: provider.id,
    name: provider.name,
    format: provider.format,
    baseUrl: provider.baseUrl,
    apiKey: null,
    clearApiKey: false,
    models: [...provider.models],
    params: { ...provider.params },
    reasoning: { ...provider.reasoning },
    headers: { ...provider.headers },
    extraBody: provider.extraBody ?? null,
  };
}

export const REASONING_MODE_HINTS = {
  default: "Don’t send reasoning controls. The model uses its own default behavior.",
  enabled: "Ask the model to reason before answering, using the selected effort.",
  disabled: "Explicitly turn reasoning off where the provider supports it.",
} as const;

/** Parse the extra-body textarea. Empty text means "no extra fields". */
export function parseExtraBody(text: string): { ok: true; value: unknown } | { ok: false; error: string } {
  const trimmed = text.trim();
  if (!trimmed) return { ok: true, value: null };
  try {
    const parsed: unknown = JSON.parse(trimmed);
    if (parsed === null) return { ok: true, value: null };
    if (typeof parsed !== "object" || Array.isArray(parsed)) {
      return { ok: false, error: "Extra request body must be a JSON object, for example { \"enable_thinking\": false }." };
    }
    return { ok: true, value: parsed };
  } catch (error) {
    const detail = error instanceof Error ? error.message : "Invalid JSON";
    return { ok: false, error: `Extra request body is not valid JSON: ${detail}` };
  }
}

export function stringifyExtraBody(value: unknown): string {
  if (value === null || value === undefined) return "";
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return "";
  }
}

export function reasoningSummary(format: ProviderFormat, reasoning: ReasoningConfig): string {
  if (reasoning.mode === "default") return "Provider default";
  if (reasoning.mode === "disabled") return "Reasoning disabled";
  if (format === "openai_chat") {
    if (reasoning.dialect === "native") return "Enabled · controlled by extra request body or model default";
    if (reasoning.dialect === "openrouter") return `Enabled · OpenRouter effort: ${reasoning.effort}`;
    return `Enabled · reasoning_effort: ${reasoning.effort}`;
  }
  const budget = thinkingBudget(format, reasoning.effort);
  return `Enabled · ${reasoning.effort} effort${budget ? `, thinking budget ${budget.toLocaleString()} tokens` : ""}`;
}
