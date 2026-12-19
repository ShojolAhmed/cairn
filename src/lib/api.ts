import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppSettings,
  BootstrapPayload,
  ChatStartResult,
  ChatStreamEvent,
  ConnectionTestResult,
  ConversationDetail,
  ConversationSummary,
  Diagnostics,
  EditAndResendInput,
  ProviderConfig,
  ProviderDraft,
  RegenerateInput,
  StartChatInput,
} from "../types";

/** Thin typed wrappers around Tauri commands. Command argument names use camelCase. */
export const api = {
  bootstrap: () => invoke<BootstrapPayload>("bootstrap"),

  getConversation: (id: string) => invoke<ConversationDetail>("get_conversation", { id }),
  branch: (source: string, anchor: string) =>
    invoke<ConversationSummary>("branch_conversation", { source, anchor }),
  setModelOverride: (id: string, choice: [string, string] | null) =>
    invoke<ConversationSummary>("set_model_override", { id, choice }),
  cancelPreview: (id: string) => invoke<boolean>("cancel_preview", { id }),
  previewFile: (id: string, file: import("../types").Attachment) =>
    invoke<import("../types").Attachment>("preview_file", { id, file }),
  searchHistory: (query: string) => invoke<string[]>("search_history", { query }),
  exportChat: (id: string, markdown: boolean) => invoke<string>("export_chat", { id, markdown }),
  importChat: (data: string) => invoke<ConversationSummary>("import_chat", { data }),
  organize: (id: string, title: string, tags: string, archived: boolean) =>
    invoke<ConversationSummary>("organize", { id, title, tags, archived }),
  renameConversation: (id: string, title: string) =>
    invoke<ConversationSummary>("rename_conversation", { id, title }),
  setConversationPinned: (id: string, pinned: boolean) =>
    invoke<ConversationSummary>("set_conversation_pinned", { id, pinned }),
  deleteConversation: (id: string) => invoke<void>("delete_conversation", { id }),
  clearConversations: () => invoke<void>("clear_conversations"),

  updateSettings: (settings: AppSettings) => invoke<AppSettings>("update_settings", { settings }),
  setLastConversation: (conversationId: string | null) =>
    invoke<AppSettings>("set_last_conversation", { conversationId }),

  saveProvider: (draft: ProviderDraft) => invoke<ProviderConfig>("save_provider", { draft }),
  deleteProvider: (id: string) => invoke<void>("delete_provider", { id }),
  testProvider: (draft: ProviderDraft) => invoke<ConnectionTestResult>("test_provider", { draft }),
  fetchProviderModels: (draft: ProviderDraft) =>
    invoke<string[]>("fetch_provider_models", { draft }),

  startChat: (input: StartChatInput) => invoke<ChatStartResult>("start_chat", { input }),
  editAndResend: (input: EditAndResendInput) =>
    invoke<ChatStartResult>("edit_and_resend", { input }),
  regenerate: (input: RegenerateInput) => invoke<ChatStartResult>("regenerate", { input }),
  stopChat: (requestId: string) => invoke<boolean>("stop_chat", { requestId }),

  getDiagnostics: () => invoke<Diagnostics>("get_diagnostics"),
  openAppLocation: () => invoke<void>("open_app_location"),
  openExternalUrl: (url: string) => invoke<void>("open_external_url", { url }),
  logFrontendEvent: (level: "info" | "warn" | "error", message: string) =>
    invoke<void>("log_frontend_event", { level, message }).catch(() => undefined),

  onChatEvent: (handler: (event: ChatStreamEvent) => void): Promise<UnlistenFn> =>
    listen<ChatStreamEvent>("chat:event", (event) => handler(event.payload)),
};
