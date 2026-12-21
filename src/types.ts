// Shared payload types. These mirror `cairn-core`'s serde models
// (camelCase JSON) and are the contract between the webview and Tauri commands.

export type ThemePreference = "system" | "light" | "dark";
export type SendShortcut = "enter" | "mod_enter";

export interface AttachmentLimits {
  imageMb: number;
  documentMb: number;
  totalMb: number;
  maxFiles: number;
  imageSide: number;
}

export interface InlineRule {
  host: string;
  format: ProviderFormat;
  requestMb: number;
  encodedImageMb: number | null;
}

export interface AppSettings {
  theme: ThemePreference;
  attachmentLimits: AttachmentLimits;
  sendShortcut: SendShortcut;
  prompts: { title: string; body: string; system: boolean }[];
  systemPrompt: string;
  activeProviderId: string | null;
  activeModel: string | null;
  lastConversationId: string | null;
}

export interface AppInfo {
  name: string;
  version: string;
  tagline: string;
}

export type ProviderFormat = "openai_chat" | "anthropic_messages" | "gemini";
export type ReasoningMode = "default" | "enabled" | "disabled";
export type ReasoningEffort = "low" | "medium" | "high";
export type ReasoningDialect = "native" | "effort" | "openrouter";
export type MaxTokensField = "auto" | "max_tokens" | "max_completion_tokens";

export interface ReasoningConfig {
  mode: ReasoningMode;
  effort: ReasoningEffort;
  dialect: ReasoningDialect;
}

export interface GenerationParams {
  maxTokens: number | null;
  temperature: number | null;
  topP: number | null;
  streaming: boolean;
  maxTokensField: MaxTokensField;
}

export interface ProviderConfig {
  id: string;
  name: string;
  description: string;
  format: ProviderFormat;
  baseUrl: string;
  models: string[];
  requiresApiKey: boolean;
  builtin: boolean;
  hasApiKey: boolean;
  params: GenerationParams;
  reasoning: ReasoningConfig;
  headers: Record<string, string>;
  extraBody: unknown;
  createdAt: string;
  updatedAt: string;
}

export interface ProviderDraft {
  id?: string | null;
  name: string;
  format?: ProviderFormat | null;
  baseUrl: string;
  apiKey?: string | null;
  clearApiKey: boolean;
  models: string[];
  params: GenerationParams;
  reasoning: ReasoningConfig;
  headers: Record<string, string>;
  extraBody: unknown;
}

export interface ConnectionTestResult {
  ok: boolean;
  latencyMs: number;
  model: string;
  message: string;
}

export type ErrorCode =
  | "validation"
  | "not_found"
  | "conflict"
  | "storage"
  | "secrets"
  | "network"
  | "timeout"
  | "cancelled"
  | "provider_auth"
  | "provider_rate_limit"
  | "provider_context_length"
  | "provider_model_not_found"
  | "provider_invalid_request"
  | "provider_unavailable"
  | "provider_stream"
  | "provider_response"
  | "provider_blocked"
  | "internal";

/**
 * Low-level wire details attached to provider/network/timeout failures.
 * Secrets (API keys, query credentials) are redacted by the Rust layer before
 * these reach the UI. Kept collapsed behind "Technical details" so the default
 * error view stays friendly.
 */
export interface ErrorDiagnostics {
  method?: string;
  endpoint?: string;
  statusText?: string;
  requestId?: string;
  contentType?: string;
  responseBody?: string;
  transportError?: string;
}

export interface ErrorPayload {
  code: ErrorCode;
  message: string;
  retryable: boolean;
  retryAfterSecs?: number;
  providerId?: string;
  status?: number;
  diagnostics?: ErrorDiagnostics;
}

export type Role = "user" | "assistant";
export type MessageStatus = "complete" | "streaming" | "stopped" | "error" | "interrupted";

export interface Attachment {
  text?: string | null;
  name: string;
  mime: string;
  data: string;
}
export interface Usage {
  input: number | null;
  output: number | null;
  estimate: number;
}
export interface Message {
  usage: Usage;
  attachments: Attachment[];
  id: string;
  conversationId: string;
  role: Role;
  content: string;
  reasoning: string;
  status: MessageStatus;
  providerId: string | null;
  modelId: string | null;
  error: ErrorPayload | null;
  createdAt: string;
  updatedAt: string;
}

export interface ConversationSummary {
  id: string;
  title: string;
  createdAt: string;
  updatedAt: string;
  modelOverride: [string, string] | null;
  archived: boolean;
  tags: string;
  pinned: boolean;
  messageCount: number;
  preview: string;
}

export interface ConversationDetail {
  conversation: ConversationSummary;
  messages: Message[];
}

export interface StartChatInput {
  attachments: Attachment[];
  conversationId: string | null;
  content: string;
  providerId: string;
  model: string;
}

export interface EditAndResendInput {
  conversationId: string;
  userMessageId: string;
  content: string;
  providerId: string;
  model: string;
}

export interface RegenerateInput {
  conversationId: string;
  assistantMessageId: string;
  providerId: string;
  model: string;
}

export interface ChatStartResult {
  requestId: string;
  conversationId: string;
  userMessage: Message | null;
  assistantMessage: Message;
  conversation: ConversationSummary;
}

export type DeltaChannel = "text" | "reasoning";

interface ChatEventBase {
  requestId: string;
  conversationId: string;
  messageId: string;
}

export type ChatStreamEvent = ChatEventBase &
  (
    | { type: "delta"; usage: Usage; channel: DeltaChannel; delta: string }
    | { type: "done"; message: Message; conversation: ConversationSummary }
    | {
        type: "error";
        error: ErrorPayload;
        message: Message;
        conversation: ConversationSummary;
      }
  );

export interface BootstrapPayload {
  attachmentMax: AttachmentLimits;
  attachmentDefaults: AttachmentLimits;
  inlineRules: InlineRule[];
  archiveBytes: number;
  app: AppInfo;
  settings: AppSettings;
  providers: ProviderConfig[];
  conversations: ConversationSummary[];
}

export interface Diagnostics {
  app: AppInfo;
  os: string;
  arch: string;
  dataDir: string;
  dbPath: string;
  logDir: string;
  conversationCount: number;
  messageCount: number;
  providerCount: number;
}

export type SettingsTab = "general" | "providers" | "data" | "about";
