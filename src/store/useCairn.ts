import { create } from "zustand";
import { api } from "../lib/api";
import { errorTitle, suggestsProviderSettings, toErrorPayload } from "../lib/errors";
import { clamp } from "../lib/format";
import { isProviderReady } from "../lib/providers";
import { applyTheme } from "../lib/theme";
import type {
  AppInfo,
  AppSettings,
  BootstrapPayload,
  ChatStartResult,
  ChatStreamEvent,
  ConversationDetail,
  ConversationSummary,
  Diagnostics,
  ErrorPayload,
  Message,
  ProviderConfig,
  ProviderDraft,
  SettingsTab,
  ThemePreference,
  SendShortcut,
} from "../types";

/** Draft key used while composing a message for a not-yet-created conversation. */
export const NEW_KEY = "__new__";
/** Settings intent for opening the provider editor on a new custom provider. */
export const NEW_PROVIDER = "__new_provider__";
const SIDEBAR_WIDTH_KEY = "cairn.sidebarWidth";
const SIDEBAR_COLLAPSED_KEY = "cairn.sidebarCollapsed";

export interface Toast {
  id: string;
  tone: "success" | "error" | "info";
  title: string;
  message?: string;
  action?: { label: string; onClick: () => void };
}

export interface ConfirmRequest {
  title: string;
  body: string;
  confirmLabel: string;
  cancelLabel?: string;
  tone?: "danger" | "default";
  onConfirm: () => void | Promise<void>;
}

export interface ActiveStream {
  requestId: string;
  messageId: string;
}

export type StartTarget =
  | { kind: "new" }
  | { kind: "append" }
  | { kind: "edit"; anchorId: string }
  | { kind: "regenerate"; anchorId: string };

export interface Selection {
  provider: ProviderConfig;
  model: string;
}

interface StreamState {
  details: Record<string, ConversationDetail>;
  conversations: ConversationSummary[];
  activeStreams: Record<string, ActiveStream>;
}

const DEFAULT_SETTINGS: AppSettings = {
  theme: "system",
  sendShortcut: "enter",
  attachmentLimits: { imageMb: 10, documentMb: 10, totalMb: 12, maxFiles: 4, imageSide: 4096 },
  prompts: [],
  systemPrompt: "",
  activeProviderId: null,
  activeModel: null,
  lastConversationId: null,
};

function readStoredNumber(key: string, fallback: number, min: number, max: number): number {
  try {
    const raw = window.localStorage.getItem(key);
    if (!raw) return fallback;
    const value = Number(raw);
    return Number.isFinite(value) ? clamp(value, min, max) : fallback;
  } catch {
    return fallback;
  }
}

function readStoredBool(key: string, fallback: boolean): boolean {
  try {
    const raw = window.localStorage.getItem(key);
    return raw === null ? fallback : raw === "true";
  } catch {
    return fallback;
  }
}

function writeStored(key: string, value: string): void {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // UI preferences are non-critical; ignore storage failures.
  }
}

function makeId(): string {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) return crypto.randomUUID();
  return `t-${Date.now()}-${Math.random().toString(36).slice(2, 9)}`;
}

function omitKeys<T>(record: Record<string, T>, ...keys: string[]): Record<string, T> {
  const next = { ...record };
  for (const key of keys) delete next[key];
  return next;
}

export function sortConversations(list: ConversationSummary[]): ConversationSummary[] {
  return [...list].sort((a, b) => {
    if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
    return b.updatedAt.localeCompare(a.updatedAt);
  });
}

function upsertConversation(
  list: ConversationSummary[],
  summary: ConversationSummary,
): ConversationSummary[] {
  const index = list.findIndex((item) => item.id === summary.id);
  if (index === -1) return sortConversations([...list, summary]);
  const next = [...list];
  next[index] = summary;
  return sortConversations(next);
}

/**
 * Pick the active provider/model. Prefers a ready active provider; otherwise
 * falls back to the first ready provider in display order.
 */
export function resolveSelection(
  providers: ProviderConfig[],
  settings: Pick<AppSettings, "activeProviderId" | "activeModel">,
): Selection | null {
  const active = providers.find((provider) => provider.id === settings.activeProviderId);
  if (active && isProviderReady(active) && active.models.length > 0) {
    const model =
      settings.activeModel && active.models.includes(settings.activeModel)
        ? settings.activeModel
        : active.models[0];
    return { provider: active, model };
  }
  for (const provider of providers) {
    if (isProviderReady(provider) && provider.models.length > 0) {
      return { provider, model: provider.models[0] };
    }
  }
  return null;
}

/** Reconcile persisted selection with currently usable providers. */
function reconcileSelection(
  providers: ProviderConfig[],
  settings: AppSettings,
): { settings: AppSettings; changed: boolean; selection: Selection | null } {
  const selection = resolveSelection(providers, settings);
  const nextProvider = selection?.provider.id ?? null;
  const nextModel = selection?.model ?? null;
  if (settings.activeProviderId === nextProvider && settings.activeModel === nextModel) {
    return { settings, changed: false, selection };
  }
  return {
    settings: { ...settings, activeProviderId: nextProvider, activeModel: nextModel },
    changed: true,
    selection,
  };
}

function reduceEvent(state: StreamState, event: ChatStreamEvent): Partial<StreamState> | null {
  const detail = state.details[event.conversationId];
  if (!detail) return null;
  const index = detail.messages.findIndex((message) => message.id === event.messageId);
  if (index === -1) return null;
  const target = detail.messages[index];

  if (event.type === "delta") {
    // Late deltas after a terminal state must not modify the stored reply.
    if (target.status !== "streaming") return null;
    const updated: Message =
      event.channel === "text"
        ? { ...target, content: target.content + event.delta }
        : { ...target, reasoning: target.reasoning + event.delta };
    const messages = [...detail.messages];
    updated.usage = event.usage;
    messages[index] = updated;
    return {
      details: {
        ...state.details,
        [event.conversationId]: { ...detail, messages },
      },
    };
  }

  const messages = [...detail.messages];
  messages[index] = event.message;
  const conversation = event.conversation;
  const activeStreams = { ...state.activeStreams };
  if (activeStreams[event.conversationId]?.requestId === event.requestId) {
    delete activeStreams[event.conversationId];
  }
  return {
    details: {
      ...state.details,
      [event.conversationId]: { conversation, messages },
    },
    conversations: upsertConversation(state.conversations, conversation),
    activeStreams,
  };
}

function applyStartResult(
  state: CairnState,
  result: ChatStartResult,
  target: StartTarget,
  draftKey: string,
  pendingKey: string,
): Partial<CairnState> {
  const conversationId = result.conversationId;
  const existing = state.details[conversationId];
  let messages: Message[];

  if (target.kind === "new" || !existing) {
    messages = [...(result.userMessage ? [result.userMessage] : []), result.assistantMessage];
  } else if (target.kind === "append") {
    const withoutNew = existing.messages.filter(
      (message) =>
        message.id !== result.userMessage?.id && message.id !== result.assistantMessage.id,
    );
    messages = [
      ...withoutNew,
      ...(result.userMessage ? [result.userMessage] : []),
      result.assistantMessage,
    ];
  } else if (target.kind === "edit") {
    const index = existing.messages.findIndex((message) => message.id === target.anchorId);
    const head = existing.messages.slice(0, index === -1 ? existing.messages.length : index);
    messages = [
      ...head,
      ...(result.userMessage ? [result.userMessage] : []),
      result.assistantMessage,
    ];
  } else {
    const index = existing.messages.findIndex((message) => message.id === target.anchorId);
    const head = existing.messages.slice(
      0,
      index === -1 ? Math.max(0, existing.messages.length - 1) : index,
    );
    messages = [...head, result.assistantMessage];
  }

  const buffered = state.pendingEvents[result.assistantMessage.id] ?? [];
  const pendingEvents = omitKeys(state.pendingEvents, result.assistantMessage.id);
  const pendingStartConversations = omitKeys(
    state.pendingStartConversations,
    pendingKey,
    conversationId,
  );

  let streamState: StreamState = {
    details: {
      ...state.details,
      [conversationId]: { conversation: result.conversation, messages },
    },
    conversations: upsertConversation(state.conversations, result.conversation),
    activeStreams: {
      ...state.activeStreams,
      [conversationId]: {
        requestId: result.requestId,
        messageId: result.assistantMessage.id,
      },
    },
  };

  // Events can arrive before the invoke promise resolves. Replay anything that
  // was buffered for the new assistant message, in arrival order.
  for (const event of buffered) {
    const patch = reduceEvent(streamState, event);
    if (patch) streamState = { ...streamState, ...patch };
  }

  return {
    ...streamState,
    pendingEvents,
    pendingStartConversations,
    activeConversationId: conversationId,
    loadingConversationId:
      state.loadingConversationId === conversationId ? null : state.loadingConversationId,
    files: omitKeys(state.files, draftKey),
    drafts: omitKeys(state.drafts, draftKey),
    starting: false,
    mobileSidebarOpen: false,
    settings: { ...state.settings, lastConversationId: conversationId },
  };
}

interface CairnState {
  phase: "loading" | "ready" | "fatal";
  bootError: ErrorPayload | null;
  attachmentPolicy: Pick<
    BootstrapPayload,
    "attachmentMax" | "attachmentDefaults" | "inlineRules" | "archiveBytes"
  > | null;
  app: AppInfo | null;
  settings: AppSettings;
  providers: ProviderConfig[];
  conversations: ConversationSummary[];
  details: Record<string, ConversationDetail>;
  activeConversationId: string | null;
  loadingConversationId: string | null;
  files: Record<string, import("../types").Attachment[]>;
  drafts: Record<string, string>;
  activeStreams: Record<string, ActiveStream>;
  pendingStartConversations: Record<string, true>;
  pendingEvents: Record<string, ChatStreamEvent[]>;
  starting: boolean;

  sidebarCollapsed: boolean;
  sidebarWidth: number;
  mobileSidebarOpen: boolean;
  searchQuery: string;
  searchFocusTick: number;
  composerFocusTick: number;

  settingsOpen: boolean;
  settingsTab: SettingsTab;
  settingsProviderId: string | null;
  providerEditorDirty: boolean;
  contextMenu: { conversationId: string; x: number; y: number } | null;
  renameTargetId: string | null;
  confirm: ConfirmRequest | null;
  toasts: Toast[];
  diagnostics: Diagnostics | null;
  diagnosticsLoading: boolean;

  bootstrap: () => Promise<void>;
  handleStreamEvent: (event: ChatStreamEvent) => void;
  selectConversation: (id: string) => Promise<void>;
  loadConversation: (id: string) => Promise<void>;
  newConversation: () => void;
  setDraft: (value: string, key?: string) => void;
  sendMessage: (override?: string) => Promise<void>;
  stopGeneration: () => Promise<void>;
  editAndResend: (messageId: string, content: string) => Promise<boolean>;
  regenerateMessage: (assistantMessageId: string) => Promise<boolean>;
  renameConversation: (
    id: string,
    title: string,
    tags: string,
    archived: boolean,
  ) => Promise<boolean>;
  togglePinned: (id: string) => Promise<void>;
  deleteConversation: (id: string) => Promise<void>;
  clearAllConversations: () => Promise<void>;
  openRename: (id: string) => void;
  closeRename: () => void;
  openContextMenu: (conversationId: string, x: number, y: number) => void;
  closeContextMenu: () => void;

  updateSettings: (patch: Partial<AppSettings>) => Promise<boolean>;
  saveSystemPrompt: (prompt: string) => Promise<boolean>;
  setTheme: (theme: ThemePreference) => Promise<void>;
  setSendShortcut: (shortcut: SendShortcut) => Promise<void>;
  selectModel: (providerId: string, model: string) => Promise<void>;

  saveProvider: (draft: ProviderDraft) => Promise<ProviderConfig>;
  deleteProvider: (id: string) => Promise<boolean>;

  openSettings: (tab?: SettingsTab, providerId?: string | null) => void;
  closeSettings: () => void;
  setSettingsTab: (tab: SettingsTab) => void;
  setSettingsProviderId: (id: string | null) => void;
  setProviderEditorDirty: (dirty: boolean) => void;

  setSidebarCollapsed: (collapsed: boolean) => void;
  toggleSidebar: () => void;
  setSidebarWidth: (width: number) => void;
  setMobileSidebarOpen: (open: boolean) => void;
  setSearchQuery: (query: string) => void;
  requestSearchFocus: () => void;
  requestComposerFocus: () => void;

  requestConfirm: (request: ConfirmRequest) => void;
  closeConfirm: () => void;
  pushToast: (toast: Omit<Toast, "id">) => void;
  dismissToast: (id: string) => void;

  loadDiagnostics: () => Promise<void>;
  openDataFolder: () => Promise<void>;
  openExternal: (url: string) => Promise<void>;
}

const initialCollapsed = readStoredBool(SIDEBAR_COLLAPSED_KEY, false);
const initialWidth = readStoredNumber(SIDEBAR_WIDTH_KEY, 288, 236, 400);

export function chatChoice(state: CairnState) {
  return state.conversations.find((c) => c.id === state.activeConversationId)?.modelOverride;
}
export function chatSelection(state: CairnState) {
  const choice = chatChoice(state);
  return resolveSelection(
    state.providers,
    choice ? { activeProviderId: choice[0], activeModel: choice[1] } : state.settings,
  );
}
function noProviderToast(state: CairnState) {
  const focusId = state.settings.activeProviderId;
  state.pushToast({
    tone: "error",
    title: "Not connected yet",
    message:
      "Add an API key for a provider like OpenAI or Anthropic, or configure Ollama or a custom provider in Settings.",
    action: {
      label: "Open providers",
      onClick: () => useCairn.getState().openSettings("providers", focusId),
    },
  });
}

export const useCairn = create<CairnState>((set, get) => ({
  phase: "loading",
  bootError: null,
  attachmentPolicy: null,
  app: null,
  settings: DEFAULT_SETTINGS,
  providers: [],
  conversations: [],
  details: {},
  activeConversationId: null,
  loadingConversationId: null,
  files: {},
  drafts: {},
  activeStreams: {},
  pendingStartConversations: {},
  pendingEvents: {},
  starting: false,

  sidebarCollapsed: initialCollapsed,
  sidebarWidth: initialWidth,
  mobileSidebarOpen: false,
  searchQuery: "",
  searchFocusTick: 0,
  composerFocusTick: 0,

  settingsOpen: false,
  settingsTab: "general",
  settingsProviderId: null,
  providerEditorDirty: false,
  contextMenu: null,
  renameTargetId: null,
  confirm: null,
  toasts: [],
  diagnostics: null,
  diagnosticsLoading: false,

  bootstrap: async () => {
    set({ phase: "loading", bootError: null });
    try {
      const payload = await api.bootstrap();
      const reconciled = reconcileSelection(payload.providers, payload.settings);
      const conversations = sortConversations(payload.conversations);
      let lastId = payload.settings.lastConversationId;
      let settings = reconciled.settings;
      if (lastId && !conversations.some((item) => item.id === lastId)) {
        lastId = null;
        settings = { ...settings, lastConversationId: null };
      }
      set({
        phase: "ready",
        attachmentPolicy: {
          attachmentMax: payload.attachmentMax,
          attachmentDefaults: payload.attachmentDefaults,
          inlineRules: payload.inlineRules,
          archiveBytes: payload.archiveBytes,
        },
        app: payload.app,
        settings,
        providers: payload.providers,
        conversations,
        activeConversationId: null,
        details: {},
        activeStreams: {},
        starting: false,
      });
      if (reconciled.changed || settings !== payload.settings) {
        api.updateSettings(settings).catch((error) => {
          void api.logFrontendEvent(
            "warn",
            `initial settings sync failed: ${toErrorPayload(error).code}`,
          );
        });
      }
      if (lastId) {
        await get().selectConversation(lastId);
      }
    } catch (error) {
      const payload = toErrorPayload(error);
      void api.logFrontendEvent(
        "error",
        `bootstrap failed: ${payload.code} (${payload.message.slice(0, 200)})`,
      );
      set({ phase: "fatal", bootError: payload });
    }
  },

  handleStreamEvent: (event) => {
    set((state) => {
      const detail = state.details[event.conversationId];
      const exists = detail?.messages.some((message) => message.id === event.messageId) ?? false;
      if (!exists) {
        const awaitingStart =
          !detail ||
          Boolean(state.pendingStartConversations[event.conversationId]) ||
          Boolean(state.pendingStartConversations[NEW_KEY]);
        if (!awaitingStart) {
          // A stale event for a replaced or deleted message: safely ignore.
          return {};
        }
        const existing = state.pendingEvents[event.messageId] ?? [];
        // If a terminal event is already buffered, drop any later stragglers.
        if (existing.some((item) => item.type !== "delta")) return {};
        return {
          pendingEvents: {
            ...state.pendingEvents,
            [event.messageId]: [...existing, event],
          },
        };
      }
      const patch = reduceEvent(state, event);
      return patch ?? {};
    });
  },

  selectConversation: async (id) => {
    const state = get();
    if (!state.conversations.some((item) => item.id === id) && !state.details[id]) return;
    set((current) => ({
      activeConversationId: id,
      mobileSidebarOpen: false,
      contextMenu: null,
      settings:
        current.settings.lastConversationId === id
          ? current.settings
          : { ...current.settings, lastConversationId: id },
    }));
    if (state.settings.lastConversationId !== id) {
      api.setLastConversation(id).catch(() => undefined);
    }
    if (!state.details[id]) {
      await get().loadConversation(id);
    }
  },

  loadConversation: async (id) => {
    set({ loadingConversationId: id });
    try {
      const detail = await api.getConversation(id);
      set((state) => ({
        details: { ...state.details, [id]: detail },
        conversations: upsertConversation(state.conversations, detail.conversation),
        loadingConversationId:
          state.loadingConversationId === id ? null : state.loadingConversationId,
      }));
    } catch (error) {
      const payload = toErrorPayload(error);
      set((state) => ({
        loadingConversationId:
          state.loadingConversationId === id ? null : state.loadingConversationId,
        conversations:
          payload.code === "not_found"
            ? state.conversations.filter((item) => item.id !== id)
            : state.conversations,
        activeConversationId:
          payload.code === "not_found" && state.activeConversationId === id
            ? null
            : state.activeConversationId,
        settings:
          payload.code === "not_found" && state.settings.lastConversationId === id
            ? { ...state.settings, lastConversationId: null }
            : state.settings,
      }));
      get().pushToast({
        tone: "error",
        title: "Could not open that conversation",
        message: payload.message,
      });
    }
  },

  newConversation: () => {
    const state = get();
    set({
      activeConversationId: null,
      mobileSidebarOpen: false,
      contextMenu: null,
      searchQuery: "",
      settings: { ...state.settings, lastConversationId: null },
    });
    if (state.settings.lastConversationId !== null) {
      api.setLastConversation(null).catch(() => undefined);
    }
    get().requestComposerFocus();
  },

  setDraft: (value, key) => {
    set((state) => {
      const draftKey = key ?? state.activeConversationId ?? NEW_KEY;
      return { drafts: { ...state.drafts, [draftKey]: value } };
    });
  },

  sendMessage: async (override) => {
    const state = get();
    if (state.starting) return;
    const conversationId = state.activeConversationId;
    const draftKey = conversationId ?? NEW_KEY;
    const text = (override ?? state.drafts[draftKey] ?? "").trim();
    if (!text && !state.files[draftKey]?.length) return;
    if (conversationId && state.activeStreams[conversationId]) return;
    if (conversationId && state.loadingConversationId === conversationId) return;

    const selection = chatSelection(state);
    if (!selection) {
      noProviderToast(state);
      return;
    }
    const pendingKey = draftKey;
    set((current) => ({
      starting: true,
      pendingStartConversations: { ...current.pendingStartConversations, [pendingKey]: true },
    }));
    get().requestComposerFocus();
    try {
      const result = await api.startChat({
        conversationId,
        attachments: state.files[draftKey] ?? [],
        content: text,
        providerId: selection.provider.id,
        model: selection.model,
      });
      set((current) =>
        applyStartResult(
          current,
          result,
          conversationId ? { kind: "append" } : { kind: "new" },
          draftKey,
          pendingKey,
        ),
      );
      get().requestComposerFocus();
    } catch (error) {
      const payload = toErrorPayload(error);
      set((current) => ({
        starting: false,
        pendingStartConversations: omitKeys(current.pendingStartConversations, pendingKey),
      }));
      get().pushToast({
        tone: "error",
        title: errorTitle(payload),
        message: payload.message,
        action: suggestsProviderSettings(payload)
          ? {
              label: "Provider settings",
              onClick: () => useCairn.getState().openSettings("providers", selection.provider.id),
            }
          : undefined,
      });
    }
  },

  stopGeneration: async () => {
    const state = get();
    const conversationId = state.activeConversationId;
    if (!conversationId) return;
    const stream = state.activeStreams[conversationId];
    if (!stream) return;
    try {
      await api.stopChat(stream.requestId);
    } catch (error) {
      get().pushToast({
        tone: "error",
        title: "Could not stop the response",
        message: toErrorPayload(error).message,
      });
    }
  },

  editAndResend: async (messageId, content) => {
    const state = get();
    const conversationId = state.activeConversationId;
    const text = content.trim();
    if (!conversationId || !text || state.starting) return false;
    if (state.activeStreams[conversationId]) return false;
    const selection = chatSelection(state);
    if (!selection) {
      noProviderToast(state);
      return false;
    }
    set((current) => ({
      starting: true,
      pendingStartConversations: { ...current.pendingStartConversations, [conversationId]: true },
    }));
    try {
      const result = await api.editAndResend({
        conversationId,
        userMessageId: messageId,
        content: text,
        providerId: selection.provider.id,
        model: selection.model,
      });
      set((current) =>
        applyStartResult(
          current,
          result,
          { kind: "edit", anchorId: messageId },
          conversationId,
          conversationId,
        ),
      );
      return true;
    } catch (error) {
      const payload = toErrorPayload(error);
      set((current) => ({
        starting: false,
        pendingStartConversations: omitKeys(current.pendingStartConversations, conversationId),
      }));
      get().pushToast({
        tone: "error",
        title: errorTitle(payload),
        message: payload.message,
        action: suggestsProviderSettings(payload)
          ? {
              label: "Provider settings",
              onClick: () => useCairn.getState().openSettings("providers", selection.provider.id),
            }
          : undefined,
      });
      return false;
    }
  },

  regenerateMessage: async (assistantMessageId) => {
    const state = get();
    const conversationId = state.activeConversationId;
    if (!conversationId || state.starting) return false;
    if (state.activeStreams[conversationId]) return false;
    const detail = state.details[conversationId];
    if (!detail || !detail.messages.some((message) => message.id === assistantMessageId)) {
      return false;
    }
    const selection = chatSelection(state);
    if (!selection) {
      noProviderToast(state);
      return false;
    }
    set((current) => ({
      starting: true,
      pendingStartConversations: { ...current.pendingStartConversations, [conversationId]: true },
    }));
    try {
      const result = await api.regenerate({
        conversationId,
        assistantMessageId,
        providerId: selection.provider.id,
        model: selection.model,
      });
      set((current) =>
        applyStartResult(
          current,
          result,
          { kind: "regenerate", anchorId: assistantMessageId },
          conversationId,
          conversationId,
        ),
      );
      return true;
    } catch (error) {
      const payload = toErrorPayload(error);
      set((current) => ({
        starting: false,
        pendingStartConversations: omitKeys(current.pendingStartConversations, conversationId),
      }));
      get().pushToast({
        tone: "error",
        title: errorTitle(payload),
        message: payload.message,
        action: suggestsProviderSettings(payload)
          ? {
              label: "Provider settings",
              onClick: () => useCairn.getState().openSettings("providers", selection.provider.id),
            }
          : undefined,
      });
      return false;
    }
  },

  renameConversation: async (id, title, tags, archived) => {
    try {
      const summary = await api.organize(id, title, tags, archived);
      set((state) => ({
        conversations: upsertConversation(state.conversations, summary),
        details: state.details[id]
          ? {
              ...state.details,
              [id]: { ...state.details[id], conversation: summary },
            }
          : state.details,
        renameTargetId: null,
      }));
      return true;
    } catch (error) {
      const payload = toErrorPayload(error);
      get().pushToast({ tone: "error", title: "Could not rename", message: payload.message });
      return false;
    }
  },

  togglePinned: async (id) => {
    const target = get().conversations.find((item) => item.id === id);
    if (!target) return;
    set({ contextMenu: null });
    try {
      const summary = await api.setConversationPinned(id, !target.pinned);
      set((state) => ({
        conversations: upsertConversation(state.conversations, summary),
        details: state.details[id]
          ? { ...state.details, [id]: { ...state.details[id], conversation: summary } }
          : state.details,
      }));
    } catch (error) {
      get().pushToast({
        tone: "error",
        title: "Could not update pin",
        message: toErrorPayload(error).message,
      });
    }
  },

  deleteConversation: async (id) => {
    set({ contextMenu: null });
    try {
      await api.deleteConversation(id);
      const state = get();
      const wasActive = state.activeConversationId === id;
      set((current) => ({
        conversations: current.conversations.filter((item) => item.id !== id),
        details: omitKeys(current.details, id),
        activeStreams: omitKeys(current.activeStreams, id),
        activeConversationId: wasActive ? null : current.activeConversationId,
        settings:
          wasActive && current.settings.lastConversationId === id
            ? { ...current.settings, lastConversationId: null }
            : current.settings,
      }));
      if (wasActive) {
        get().requestComposerFocus();
      }
      get().pushToast({ tone: "info", title: "Conversation deleted" });
    } catch (error) {
      get().pushToast({
        tone: "error",
        title: "Could not delete the conversation",
        message: toErrorPayload(error).message,
      });
    }
  },

  clearAllConversations: async () => {
    try {
      await api.clearConversations();
      set((state) => ({
        conversations: [],
        details: {},
        activeConversationId: null,
        activeStreams: {},
        pendingEvents: {},
        pendingStartConversations: {},
        files: {},
        drafts: {},
        loadingConversationId: null,
        settings: { ...state.settings, lastConversationId: null },
      }));
      get().pushToast({ tone: "success", title: "All conversations deleted" });
    } catch (error) {
      get().pushToast({
        tone: "error",
        title: "Could not delete conversations",
        message: toErrorPayload(error).message,
      });
    }
  },

  openRename: (id) => set({ renameTargetId: id, contextMenu: null }),
  closeRename: () => set({ renameTargetId: null }),
  openContextMenu: (conversationId, x, y) => set({ contextMenu: { conversationId, x, y } }),
  closeContextMenu: () => set({ contextMenu: null }),

  updateSettings: async (patch) => {
    const previous = get().settings;
    const next = { ...previous, ...patch };
    set({ settings: next });
    try {
      const saved = await api.updateSettings(next);
      // Only replace if nothing newer was written while this call was in flight.
      if (get().settings === next) set({ settings: saved });
      return true;
    } catch (error) {
      const payload = toErrorPayload(error);
      if (get().settings === next) set({ settings: previous });
      get().pushToast({
        tone: "error",
        title: "Could not save settings",
        message: payload.message,
      });
      return false;
    }
  },

  saveSystemPrompt: async (prompt) => {
    const previous = get().settings;
    const next = { ...previous, systemPrompt: prompt };
    set({ settings: next });
    try {
      const saved = await api.updateSettings(next);
      if (get().settings === next) set({ settings: saved });
      return true;
    } catch (error) {
      const payload = toErrorPayload(error);
      if (get().settings === next) set({ settings: previous });
      get().pushToast({
        tone: "error",
        title: "Could not save the system prompt",
        message: payload.message,
      });
      return false;
    }
  },

  setTheme: async (theme) => {
    applyTheme(theme);
    await get().updateSettings({ theme });
  },

  setSendShortcut: async (sendShortcut) => {
    await get().updateSettings({ sendShortcut });
  },

  selectModel: async (providerId, model) => {
    const id = get().activeConversationId;
    if (!id)
      return get()
        .updateSettings({ activeProviderId: providerId, activeModel: model })
        .then(() => undefined);
    try {
      const summary = await api.setModelOverride(id, providerId ? [providerId, model] : null);
      set((state) => ({
        conversations: upsertConversation(state.conversations, summary),
        details: state.details[id]
          ? { ...state.details, [id]: { ...state.details[id], conversation: summary } }
          : state.details,
      }));
    } catch (error) {
      get().pushToast({
        tone: "error",
        title: "Could not change model",
        message: toErrorPayload(error).message,
      });
    }
  },

  saveProvider: async (draft) => {
    const saved = await api.saveProvider(draft);
    const state = get();
    const index = state.providers.findIndex((provider) => provider.id === saved.id);
    const providers =
      index === -1
        ? [...state.providers, saved]
        : state.providers.map((provider) => (provider.id === saved.id ? saved : provider));
    const reconciled = reconcileSelection(providers, state.settings);
    set({
      providers,
      settings: reconciled.settings,
      conversations: state.conversations.map((c) =>
        c.modelOverride &&
        !providers.some(
          (p) => p.id === c.modelOverride?.[0] && p.models.includes(c.modelOverride[1]),
        )
          ? { ...c, modelOverride: null }
          : c,
      ),
    });
    if (reconciled.changed) {
      api.updateSettings(reconciled.settings).catch(() => undefined);
    }
    get().pushToast({
      tone: "success",
      title: `${saved.name} saved`,
      message: saved.hasApiKey
        ? "API key stored securely in your system credential vault."
        : saved.requiresApiKey
          ? "Add an API key whenever you’re ready to chat."
          : "Provider settings are ready to use.",
    });
    return saved;
  },

  deleteProvider: async (id) => {
    try {
      await api.deleteProvider(id);
      const state = get();
      const providers = state.providers.filter((provider) => provider.id !== id);
      const reconciled = reconcileSelection(providers, state.settings);
      set({
        providers,
        settings: reconciled.settings,
        conversations: state.conversations.map((c) =>
          c.modelOverride &&
          !providers.some(
            (p) => p.id === c.modelOverride?.[0] && p.models.includes(c.modelOverride[1]),
          )
            ? { ...c, modelOverride: null }
            : c,
        ),
      });
      if (reconciled.changed) {
        api.updateSettings(reconciled.settings).catch(() => undefined);
      }
      get().pushToast({ tone: "info", title: "Custom provider removed" });
      return true;
    } catch (error) {
      get().pushToast({
        tone: "error",
        title: "Could not remove provider",
        message: toErrorPayload(error).message,
      });
      return false;
    }
  },

  openSettings: (tab = "general", providerId = null) =>
    set({
      settingsOpen: true,
      settingsTab: tab,
      settingsProviderId: providerId ?? null,
      providerEditorDirty: false,
      contextMenu: null,
      renameTargetId: null,
    }),
  closeSettings: () =>
    set({
      settingsOpen: false,
      settingsProviderId: null,
      providerEditorDirty: false,
    }),
  setSettingsTab: (tab) => set({ settingsTab: tab, settingsProviderId: null }),
  setSettingsProviderId: (id) => set({ settingsProviderId: id }),
  setProviderEditorDirty: (dirty) => set({ providerEditorDirty: dirty }),

  setSidebarCollapsed: (collapsed) => {
    writeStored(SIDEBAR_COLLAPSED_KEY, String(collapsed));
    set({ sidebarCollapsed: collapsed });
  },
  toggleSidebar: () => {
    if (typeof window !== "undefined" && window.innerWidth <= 900) {
      set((state) => ({ mobileSidebarOpen: !state.mobileSidebarOpen }));
      return;
    }
    const next = !get().sidebarCollapsed;
    writeStored(SIDEBAR_COLLAPSED_KEY, String(next));
    set({ sidebarCollapsed: next });
  },
  setSidebarWidth: (width) => {
    const clamped = clamp(Math.round(width), 236, 400);
    writeStored(SIDEBAR_WIDTH_KEY, String(clamped));
    set({ sidebarWidth: clamped });
  },
  setMobileSidebarOpen: (open) => set({ mobileSidebarOpen: open }),
  setSearchQuery: (query) => set({ searchQuery: query }),
  requestSearchFocus: () => {
    const state = get();
    const isNarrow = typeof window !== "undefined" && window.innerWidth <= 900;
    if (isNarrow) {
      set({ mobileSidebarOpen: true });
    } else if (state.sidebarCollapsed) {
      get().setSidebarCollapsed(false);
    }
    set((current) => ({ searchFocusTick: current.searchFocusTick + 1 }));
  },
  requestComposerFocus: () => {
    set((state) => ({ composerFocusTick: state.composerFocusTick + 1 }));
  },

  requestConfirm: (request) => set({ confirm: request, contextMenu: null }),
  closeConfirm: () => set({ confirm: null }),

  pushToast: (toast) => {
    const id = makeId();
    set((state) => ({
      toasts: [...state.toasts.slice(-2), { ...toast, id }],
    }));
    window.setTimeout(() => get().dismissToast(id), toast.action ? 7500 : 4800);
  },
  dismissToast: (id) => {
    set((state) => ({ toasts: state.toasts.filter((toast) => toast.id !== id) }));
  },

  loadDiagnostics: async () => {
    set({ diagnosticsLoading: true });
    try {
      const diagnostics = await api.getDiagnostics();
      set({ diagnostics, diagnosticsLoading: false });
    } catch (error) {
      set({ diagnosticsLoading: false });
      get().pushToast({
        tone: "error",
        title: "Could not load diagnostics",
        message: toErrorPayload(error).message,
      });
    }
  },

  openDataFolder: async () => {
    try {
      await api.openAppLocation();
    } catch (error) {
      get().pushToast({
        tone: "error",
        title: "Could not open the data folder",
        message: toErrorPayload(error).message,
      });
    }
  },

  openExternal: async (url) => {
    try {
      await api.openExternalUrl(url);
    } catch (error) {
      get().pushToast({
        tone: "error",
        title: "Could not open link",
        message: toErrorPayload(error).message,
      });
    }
  },
}));
