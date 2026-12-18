import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
} from "react";
import {
  Check,
  CheckCircle2,
  CircleAlert,
  Eye,
  EyeOff,
  KeyRound,
  Plus,
  PlugZap,
  RefreshCw,
  Save,
  Search,
  ShieldCheck,
  Trash2,
  X,
} from "lucide-react";
import { api } from "../../lib/api";
import { errorDetails, errorHint, errorTitle, toErrorPayload } from "../../lib/errors";
import { cx } from "../../lib/format";
import {
  FORMAT_HINTS,
  FORMAT_LABELS,
  REASONING_MODE_HINTS,
  buildDraftFromProvider,
  defaultDialect,
  defaultParams,
  parseExtraBody,
  reasoningSummary,
  stringifyExtraBody,
  thinkingBudget,
} from "../../lib/providers";
import { useCairn } from "../../store/useCairn";
import type {
  ConnectionTestResult,
  ErrorDiagnostics,
  ErrorPayload,
  MaxTokensField,
  ProviderConfig,
  ProviderDraft,
  ProviderFormat,
  ReasoningConfig,
  ReasoningDialect,
  ReasoningEffort,
  ReasoningMode,
} from "../../types";
import { ErrorDiagnosticsPanel } from "../ErrorDiagnostics";
import { ProviderMark, Spinner } from "../Primitives";

const PLACEHOLDER_URL: Record<ProviderFormat, string> = {
  openai_chat: "https://api.openai.com/v1",
  anthropic_messages: "https://api.anthropic.com",
  gemini: "https://generativelanguage.googleapis.com",
};

const BASE_URL_HINT: Record<ProviderFormat, string> = {
  openai_chat:
    "API root, for example https://api.openai.com/v1. Cairn calls /chat/completions and /models beneath it.",
  anthropic_messages:
    "API root, for example https://api.anthropic.com. Cairn calls /v1/messages and /v1/models beneath it.",
  gemini:
    "API root, for example https://generativelanguage.googleapis.com. Cairn calls /v1beta/models beneath it.",
};

const KEY_TRANSPORT: Record<ProviderFormat, string> = {
  openai_chat: "Sent as an Authorization: Bearer header.",
  anthropic_messages: "Sent as the x-api-key header.",
  gemini: "Sent as the x-goog-api-key header.",
};

const DIALECT_HINTS: Record<ReasoningDialect, string> = {
  effort: "Sends reasoning_effort: low | medium | high. Works with OpenAI and many compatible gateways.",
  openrouter: "Sends a reasoning: { effort } object, as used by OpenRouter and some gateways.",
  native: "Sends no reasoning fields from Cairn. Use the extra request body for gateway-specific switches.",
};

const MODE_OPTIONS: Array<{ value: ReasoningMode; label: string }> = [
  { value: "default", label: "Provider default" },
  { value: "enabled", label: "Enabled" },
  { value: "disabled", label: "Disabled" },
];

const EFFORT_OPTIONS: Array<{ value: ReasoningEffort; label: string }> = [
  { value: "low", label: "Low" },
  { value: "medium", label: "Medium" },
  { value: "high", label: "High" },
];

const DIALECT_OPTIONS: Array<{ value: ReasoningDialect; label: string }> = [
  { value: "effort", label: "Effort" },
  { value: "openrouter", label: "OpenRouter" },
  { value: "native", label: "None" },
];

const MAX_TOKENS_FIELD_OPTIONS: Array<{ value: MaxTokensField; label: string }> = [
  { value: "auto", label: "Auto" },
  { value: "max_tokens", label: "max_tokens" },
  { value: "max_completion_tokens", label: "max_completion_tokens" },
];

const MAX_HEADERS = 32;
const MAX_MODELS = 200;

interface HeaderRow {
  id: string;
  name: string;
  value: string;
}

let headerRowSeq = 0;
function nextHeaderId(): string {
  headerRowSeq += 1;
  return `header-row-${headerRowSeq}`;
}

function rowsFromRecord(headers: Record<string, string>): HeaderRow[] {
  return Object.entries(headers).map(([name, value]) => ({
    id: nextHeaderId(),
    name,
    value,
  }));
}

function parseOptionalNumber(
  raw: string,
): { ok: true; value: number | null } | { ok: false } {
  const trimmed = raw.trim();
  if (!trimmed) return { ok: true, value: null };
  const value = Number(trimmed);
  if (!Number.isFinite(value)) return { ok: false };
  return { ok: true, value };
}

function mergePendingModels(
  existing: string[],
  input: string,
): { ok: true; models: string[] } | { ok: false; error: string } {
  const result = [...existing];
  const seen = new Set(result.map((item) => item.toLowerCase()));
  const parts = input
    .split(/[,\n]+/)
    .map((part) => part.trim())
    .filter(Boolean);
  for (const part of parts) {
    if (/\s/.test(part)) {
      return {
        ok: false,
        error: `Model identifiers can’t contain spaces: “${part}”. Check the ID and try again.`,
      };
    }
    if (part.length > 200) {
      return { ok: false, error: "Model identifiers must be 200 characters or fewer." };
    }
    const lower = part.toLowerCase();
    if (!seen.has(lower)) {
      seen.add(lower);
      result.push(part);
    }
  }
  if (result.length > MAX_MODELS) {
    return {
      ok: false,
      error: `A provider can list at most ${MAX_MODELS} models. Remove a few before adding more.`,
    };
  }
  return { ok: true, models: result };
}

interface NoticeBannerProps {
  tone: "error" | "success" | "info";
  title: string;
  message?: string;
  hint?: string | null;
  meta?: string;
  children?: ReactNode;
  onDismiss?: () => void;
}

function NoticeBanner({ tone, title, message, hint, meta, children, onDismiss }: NoticeBannerProps) {
  const Icon = tone === "error" ? CircleAlert : tone === "success" ? CheckCircle2 : ShieldCheck;
  return (
    <div className={cx("notice", `notice--${tone}`)} role={tone === "error" ? "alert" : "status"}>
      <span className="notice__icon" aria-hidden="true">
        <Icon size={17} />
      </span>
      <div className="notice__body">
        <div className="notice__head">
          <span className="notice__title">{title}</span>
          {meta && <span className="notice__meta">{meta}</span>}
        </div>
        {message && <p className="notice__message">{message}</p>}
        {hint && <p className="notice__hint">{hint}</p>}
        {children}
      </div>
      {onDismiss && (
        <button
          type="button"
          className="notice__close"
          aria-label="Dismiss message"
          onClick={onDismiss}
        >
          <X size={14} />
        </button>
      )}
    </div>
  );
}

interface SegmentedProps<T extends string> {
  label: string;
  value: T;
  options: Array<{ value: T; label: string }>;
  onChange: (value: T) => void;
}

function Segmented<T extends string>({ label, value, options, onChange }: SegmentedProps<T>) {
  return (
    <div className="segmented" role="radiogroup" aria-label={label}>
      {options.map((option) => {
        const active = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            role="radio"
            aria-checked={active}
            className={cx("segmented__item", active && "is-active")}
            onClick={() => {
              if (!active) onChange(option.value);
            }}
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}

type FormError = {
  title: string;
  message: string;
  hint?: string | null;
  meta?: string;
  diagnostics?: ErrorDiagnostics;
};
type TestState =
  | { kind: "success"; result: ConnectionTestResult }
  | { kind: "error"; error: ErrorPayload }
  | null;

interface ProviderEditorProps {
  provider: ProviderConfig | null;
  onSaved: (provider: ProviderConfig) => void;
  onDeleted: () => void;
}

export function ProviderEditor({ provider, onSaved, onDeleted }: ProviderEditorProps) {
  const isNew = !provider;
  const isBuiltin = Boolean(provider?.builtin);
  const initialReasoning: ReasoningConfig = provider?.reasoning ?? {
    mode: "default",
    effort: "medium",
    dialect: "effort",
  };
  const base = useMemo(
    () =>
      provider
        ? buildDraftFromProvider(provider)
        : {
            name: "",
            format: "openai_chat" as ProviderFormat,
            baseUrl: "",
            models: [] as string[],
            params: defaultParams(),
            reasoning: initialReasoning,
            headers: {},
            extraBody: null,
          },
    [provider, initialReasoning],
  );

  const saveProvider = useCairn((state) => state.saveProvider);
  const deleteProvider = useCairn((state) => state.deleteProvider);
  const setProviderEditorDirty = useCairn((state) => state.setProviderEditorDirty);
  const requestConfirm = useCairn((state) => state.requestConfirm);
  const formId = useId();
  const bodyRef = useRef<HTMLDivElement>(null);

  const [name, setName] = useState(base.name);
  const [format, setFormat] = useState<ProviderFormat>(provider?.format ?? "openai_chat");
  const [baseUrl, setBaseUrl] = useState(base.baseUrl);
  const [apiKey, setApiKey] = useState("");
  const [showKey, setShowKey] = useState(false);
  const [clearApiKey, setClearApiKey] = useState(false);
  const [hasStoredKey, setHasStoredKey] = useState(Boolean(provider?.hasApiKey));

  const [models, setModels] = useState<string[]>(base.models);
  const [modelInput, setModelInput] = useState("");
  const [modelsError, setModelsError] = useState<string | null>(null);
  const [fetching, setFetching] = useState(false);
  const [fetchError, setFetchError] = useState<ErrorPayload | null>(null);
  const [fetchedModels, setFetchedModels] = useState<string[] | null>(null);
  const [fetchSelection, setFetchSelection] = useState<Set<string>>(new Set());
  const [fetchQuery, setFetchQuery] = useState("");
  const [fetchNotice, setFetchNotice] = useState<string | null>(null);
  const fetchSearchRef = useRef<HTMLInputElement>(null);

  const [maxTokensText, setMaxTokensText] = useState(
    base.params.maxTokens === null ? "" : String(base.params.maxTokens),
  );
  const [temperatureText, setTemperatureText] = useState(
    base.params.temperature === null ? "" : String(base.params.temperature),
  );
  const [topPText, setTopPText] = useState(
    base.params.topP === null ? "" : String(base.params.topP),
  );
  const [streaming, setStreaming] = useState(base.params.streaming);
  const [maxTokensField, setMaxTokensField] = useState<MaxTokensField>(
    base.params.maxTokensField,
  );

  const [reasoningMode, setReasoningMode] = useState<ReasoningMode>(base.reasoning.mode);
  const [reasoningEffort, setReasoningEffort] = useState<ReasoningEffort>(
    base.reasoning.effort,
  );
  const [reasoningDialect, setReasoningDialect] = useState<ReasoningDialect>(
    base.reasoning.dialect,
  );

  const [headerRows, setHeaderRows] = useState<HeaderRow[]>(() =>
    rowsFromRecord(base.headers),
  );
  const [extraBodyText, setExtraBodyText] = useState(() =>
    stringifyExtraBody(base.extraBody),
  );
  const [extraBodyError, setExtraBodyError] = useState<string | null>(null);

  const [dirty, setDirty] = useState(false);
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);
  const [formError, setFormError] = useState<FormError | null>(null);
  const [testState, setTestState] = useState<TestState>(null);
  const [savedNotice, setSavedNotice] = useState<string | null>(null);
  const savedTimer = useRef<number | null>(null);

  const effectiveFormat: ProviderFormat = isBuiltin && provider ? provider.format : format;
  const requiresApiKey = Boolean(provider?.requiresApiKey);
  const busy = saving || testing || fetching;

  useEffect(() => {
    setProviderEditorDirty(dirty);
    return () => setProviderEditorDirty(false);
  }, [dirty, setProviderEditorDirty]);

  useEffect(
    () => () => {
      if (savedTimer.current !== null) window.clearTimeout(savedTimer.current);
    },
    [],
  );

  useEffect(() => {
    if (fetchedModels && fetchedModels.length > 6) {
      const timer = window.setTimeout(() => fetchSearchRef.current?.focus(), 30);
      return () => window.clearTimeout(timer);
    }
    return undefined;
  }, [fetchedModels]);

  const markDirty = () => {
    setDirty(true);
    setFormError(null);
    setTestState(null);
    setSavedNotice(null);
  };

  const scrollToTop = () => {
    bodyRef.current?.scrollTo({ top: 0, behavior: "smooth" });
  };

  const showLocalError = (message: string) => {
    setFormError({ title: "Check your setup", message });
    setTestState(null);
    setSavedNotice(null);
    scrollToTop();
  };

  const showRemoteError = (error: unknown) => {
    const payload = toErrorPayload(error);
    setFormError({
      title: errorTitle(payload),
      message: payload.message,
      hint: errorHint(payload),
      meta: errorDetails(payload) || undefined,
      diagnostics: payload.diagnostics,
    });
    setTestState(null);
    setSavedNotice(null);
    scrollToTop();
  };

  const buildDraft = (
    requireModels: boolean,
  ): { ok: true; draft: ProviderDraft; models: string[] } | { ok: false } => {
    if (!isBuiltin) {
      const cleanedName = name.trim().replace(/\s+/g, " ");
      if (!cleanedName) {
        showLocalError("Give this provider a name.");
        return { ok: false };
      }
      if (cleanedName.length > 60) {
        showLocalError("Provider names must be 60 characters or fewer.");
        return { ok: false };
      }
    }
    if (!baseUrl.trim()) {
      showLocalError("Enter the provider’s API base URL.");
      return { ok: false };
    }

    const merged = mergePendingModels(models, modelInput);
    if (!merged.ok) {
      setModelsError(merged.error);
      showLocalError(merged.error);
      return { ok: false };
    }
    if (requireModels && merged.models.length === 0) {
      setModelsError(null);
      showLocalError(
        "Add at least one model identifier. You can type one manually or fetch the provider’s catalog.",
      );
      return { ok: false };
    }

    const maxTokens = parseOptionalNumber(maxTokensText);
    if (!maxTokens.ok) {
      showLocalError("Max output tokens must be a number between 1 and 200,000.");
      return { ok: false };
    }
    if (
      maxTokens.value !== null &&
      (!Number.isInteger(maxTokens.value) || maxTokens.value < 1 || maxTokens.value > 200_000)
    ) {
      showLocalError("Max output tokens must be a whole number between 1 and 200,000.");
      return { ok: false };
    }
    const temperature = parseOptionalNumber(temperatureText);
    if (!temperature.ok || (temperature.value !== null && (temperature.value < 0 || temperature.value > 2))) {
      showLocalError("Temperature must be between 0 and 2, or left empty for the provider default.");
      return { ok: false };
    }
    const topP = parseOptionalNumber(topPText);
    if (!topP.ok || (topP.value !== null && (topP.value < 0 || topP.value > 1))) {
      showLocalError("Top P must be between 0 and 1, or left empty for the provider default.");
      return { ok: false };
    }

    const extra = parseExtraBody(extraBodyText);
    if (!extra.ok) {
      setExtraBodyError(extra.error);
      showLocalError(extra.error);
      return { ok: false };
    }

    const headers: Record<string, string> = {};
    const seen = new Set<string>();
    for (const row of headerRows) {
      const headerName = row.name.trim();
      const headerValue = row.value.trim();
      if (!headerName && !headerValue) continue;
      if (!headerName) {
        showLocalError("Custom headers need a name. Remove the empty header row or add a name.");
        return { ok: false };
      }
      const lower = headerName.toLowerCase();
      if (seen.has(lower)) {
        showLocalError(`The header ‘${headerName}’ is listed more than once.`);
        return { ok: false };
      }
      seen.add(lower);
      headers[headerName] = headerValue;
    }

    const draft: ProviderDraft = {
      id: provider?.id ?? null,
      name: isBuiltin && provider ? provider.name : name.trim().replace(/\s+/g, " "),
      format: effectiveFormat,
      baseUrl: baseUrl.trim(),
      apiKey: clearApiKey ? null : apiKey.trim() ? apiKey : null,
      clearApiKey,
      models: merged.models,
      params: {
        maxTokens: maxTokens.value,
        temperature: temperature.value,
        topP: topP.value,
        streaming,
        maxTokensField,
      },
      reasoning: {
        mode: reasoningMode,
        effort: reasoningEffort,
        dialect: effectiveFormat === "openai_chat" ? reasoningDialect : "native",
      },
      headers,
      extraBody: extra.value,
    };
    return { ok: true, draft, models: merged.models };
  };

  const commitPendingInput = (draft: ProviderDraft) => {
    if (modelInput.trim()) {
      setModels(draft.models);
      setModelInput("");
    }
  };

  const addModelsFromInput = () => {
    const merged = mergePendingModels(models, modelInput);
    if (!merged.ok) {
      setModelsError(merged.error);
      return;
    }
    if (merged.models.length === models.length) {
      setModelInput("");
      setModelsError(null);
      return;
    }
    setModels(merged.models);
    setModelInput("");
    setModelsError(null);
    markDirty();
  };

  const removeModel = (model: string) => {
    setModels((current) => current.filter((item) => item !== model));
    setModelsError(null);
    markDirty();
  };

  const onFormatChange = (next: ProviderFormat) => {
    setFormat(next);
    setReasoningDialect(defaultDialect(next));
    if (effectiveFormat === "openai_chat" && next !== "openai_chat") {
      setMaxTokensField("max_tokens");
    }
    markDirty();
  };

  const onReasoningModeChange = (next: ReasoningMode) => {
    setReasoningMode(next);
    markDirty();
  };

  const onFetchModels = async () => {
    if (busy) return;
    setFetchError(null);
    setFetchNotice(null);
    setModelsError(null);
    const built = buildDraft(false);
    if (!built.ok) return;
    commitPendingInput(built.draft);
    setFetching(true);
    try {
      const list = await api.fetchProviderModels(built.draft);
      const existing = new Set(built.draft.models.map((item) => item.toLowerCase()));
      setFetchedModels(list);
      setFetchSelection(new Set(list.filter((item) => existing.has(item.toLowerCase()))));
      setFetchQuery("");
    } catch (error) {
      const payload = toErrorPayload(error);
      setFetchError(payload);
    } finally {
      setFetching(false);
    }
  };

  const toggleFetched = (model: string) => {
    setFetchSelection((current) => {
      const next = new Set(current);
      if (next.has(model)) next.delete(model);
      else next.add(model);
      return next;
    });
  };

  const visibleFetched = useMemo(() => {
    if (!fetchedModels) return [];
    const query = fetchQuery.trim().toLowerCase();
    return query
      ? fetchedModels.filter((model) => model.toLowerCase().includes(query))
      : fetchedModels;
  }, [fetchedModels, fetchQuery]);

  const applyFetched = () => {
    if (!fetchedModels) return;
    const chosen = fetchedModels.filter((model) => fetchSelection.has(model));
    if (chosen.length === 0) return;
    const merged = mergePendingModels(models, [...chosen, ...modelInput.split(/[,\n]+/)].join(","));
    if (!merged.ok) {
      setModelsError(merged.error);
      return;
    }
    setModels(merged.models);
    setModelInput("");
    setModelsError(null);
    setFetchedModels(null);
    setFetchSelection(new Set());
    setFetchNotice(
      `Added ${chosen.length} model${chosen.length === 1 ? "" : "s"}. Remember to save your changes.`,
    );
    markDirty();
  };

  const onTest = async () => {
    if (busy) return;
    setTestState(null);
    setFormError(null);
    setSavedNotice(null);
    setModelsError(null);
    const built = buildDraft(true);
    if (!built.ok) return;
    commitPendingInput(built.draft);
    setTesting(true);
    try {
      const result = await api.testProvider(built.draft);
      setTestState({ kind: "success", result });
    } catch (error) {
      setTestState({ kind: "error", error: toErrorPayload(error) });
    } finally {
      setTesting(false);
    }
  };

  const applySavedConfig = (saved: ProviderConfig) => {
    setName(saved.name);
    setBaseUrl(saved.baseUrl);
    setModels(saved.models);
    setModelInput("");
    setModelsError(null);
    setHeaderRows(rowsFromRecord(saved.headers));
    setExtraBodyText(stringifyExtraBody(saved.extraBody));
    setExtraBodyError(null);
    setMaxTokensText(saved.params.maxTokens === null ? "" : String(saved.params.maxTokens));
    setTemperatureText(saved.params.temperature === null ? "" : String(saved.params.temperature));
    setTopPText(saved.params.topP === null ? "" : String(saved.params.topP));
    setStreaming(saved.params.streaming);
    setMaxTokensField(saved.params.maxTokensField);
    setReasoningMode(saved.reasoning.mode);
    setReasoningEffort(saved.reasoning.effort);
    setReasoningDialect(saved.reasoning.dialect);
    setApiKey("");
    setShowKey(false);
    setClearApiKey(false);
    setHasStoredKey(saved.hasApiKey);
    setFetchedModels(null);
    setFetchSelection(new Set());
    setFetchError(null);
    setDirty(false);
    setProviderEditorDirty(false);
  };

  const onSave = async (event?: FormEvent) => {
    event?.preventDefault();
    if (busy) return;
    setFormError(null);
    setTestState(null);
    setSavedNotice(null);
    setModelsError(null);
    const built = buildDraft(true);
    if (!built.ok) return;
    commitPendingInput(built.draft);
    setSaving(true);
    try {
      const saved = await saveProvider(built.draft);
      if (isNew) {
        setDirty(false);
        onSaved(saved);
        return;
      }
      applySavedConfig(saved);
      setSavedNotice("Changes saved. New messages will use these settings.");
      if (savedTimer.current !== null) window.clearTimeout(savedTimer.current);
      savedTimer.current = window.setTimeout(() => setSavedNotice(null), 4500);
    } catch (error) {
      showRemoteError(error);
    } finally {
      setSaving(false);
    }
  };

  const onDelete = () => {
    if (!provider || provider.builtin) return;
    const targetId = provider.id;
    const targetName = provider.name;
    requestConfirm({
      title: `Remove ${targetName}?`,
      body: "This removes the custom provider, its stored API key, and its settings from this device. Existing conversations are kept.",
      confirmLabel: "Remove provider",
      tone: "danger",
      onConfirm: async () => {
        const ok = await deleteProvider(targetId);
        if (ok) {
          setDirty(false);
          setProviderEditorDirty(false);
          onDeleted();
        }
      },
    });
  };

  const parsedMaxTokens = parseOptionalNumber(maxTokensText);
  const budget = thinkingBudget(effectiveFormat, reasoningEffort);
  const anthropicBudgetConflict =
    effectiveFormat === "anthropic_messages" &&
    reasoningMode === "enabled" &&
    budget !== null &&
    parsedMaxTokens.ok &&
    parsedMaxTokens.value !== null &&
    parsedMaxTokens.value <= budget;

  const saveLabel = isNew ? "Add provider" : "Save changes";
  const previewProvider = {
    id: provider?.id ?? "custom-preview",
    name: name.trim() || "Custom provider",
    builtin: false,
    format: effectiveFormat,
  };

  return (
    <form className="provider-editor" onSubmit={(event) => void onSave(event)} noValidate>
      <header className="provider-editor__head">
        <ProviderMark
          provider={provider ?? previewProvider}
          fallbackName={name || "Custom"}
          size="lg"
        />
        <div className="provider-editor__identity">
          <div className="provider-editor__title-row">
            <h3 className="provider-editor__name">
              {isNew ? name.trim() || "New custom provider" : provider?.name}
            </h3>
            {isNew ? (
              <span className="badge badge--accent">New</span>
            ) : provider?.builtin ? (
              <span className="badge">Built-in</span>
            ) : (
              <span className="badge badge--custom">Custom</span>
            )}
          </div>
          <p className="provider-editor__desc">
            {isNew
              ? "Connect an OpenAI-compatible gateway, a local server, or any custom endpoint."
              : provider?.description}
          </p>
        </div>
        {provider && (
          <span className={cx("status-pill", `status-pill--${provider.builtin ? "builtin" : "custom"}`)}>
            {FORMAT_LABELS[effectiveFormat]}
          </span>
        )}
      </header>

      <div className="provider-editor__body" ref={bodyRef}>
        <div className="provider-editor__banners">
          {formError && (
            <NoticeBanner
              tone="error"
              title={formError.title}
              message={formError.message}
              hint={formError.hint}
              meta={formError.meta}
              onDismiss={() => setFormError(null)}
            >
              {formError.diagnostics && (
                <ErrorDiagnosticsPanel diagnostics={formError.diagnostics} />
              )}
            </NoticeBanner>
          )}
          {savedNotice && (
            <NoticeBanner
              tone="success"
              title="Saved"
              message={savedNotice}
              onDismiss={() => setSavedNotice(null)}
            />
          )}
          {testState?.kind === "success" && (
            <NoticeBanner
              tone="success"
              title="Connection works"
              meta={`${testState.result.latencyMs} ms`}
              message={`${testState.result.message} Tested model: ${testState.result.model}.`}
              onDismiss={() => setTestState(null)}
            />
          )}
          {testState?.kind === "error" && (
            <NoticeBanner
              tone="error"
              title={errorTitle(testState.error)}
              message={testState.error.message}
              hint={errorHint(testState.error)}
              meta={errorDetails(testState.error) || undefined}
              onDismiss={() => setTestState(null)}
            >
              {testState.error.diagnostics && (
                <ErrorDiagnosticsPanel diagnostics={testState.error.diagnostics} />
              )}
            </NoticeBanner>
          )}
        </div>

        <section className="form-section" aria-labelledby={`${formId}-connection`}>
          <div className="form-section__head">
            <h4 id={`${formId}-connection`} className="form-section__title">
              Connection
            </h4>
            <p className="form-section__copy">
              {isBuiltin
                ? "Built-in presets can be adjusted for your account, proxy, or model preferences."
                : "Point Cairn at an endpoint that speaks one of the supported API formats."}
            </p>
          </div>

          <div className="field-row">
            <div className="field">
              <label className="field-label" htmlFor={`${formId}-name`}>
                Display name
              </label>
              <input
                id={`${formId}-name`}
                className={cx("text-input", isBuiltin && "is-readonly")}
                type="text"
                value={isBuiltin && provider ? provider.name : name}
                onChange={(event) => {
                  setName(event.target.value);
                  markDirty();
                }}
                readOnly={isBuiltin}
                tabIndex={isBuiltin ? -1 : undefined}
                maxLength={80}
                placeholder="e.g. AgentRouter, LM Studio, My gateway"
                autoComplete="off"
                spellCheck={false}
              />
              {isBuiltin && <p className="field-hint">Built-in provider names are fixed.</p>}
            </div>

            <div className="field">
              <label className="field-label" htmlFor={`${formId}-format`}>
                API format
              </label>
              <div className="select-wrap">
                <select
                  id={`${formId}-format`}
                  className={cx("select-input", isBuiltin && "is-readonly")}
                  value={effectiveFormat}
                  disabled={isBuiltin}
                  onChange={(event) => onFormatChange(event.target.value as ProviderFormat)}
                >
                  <option value="openai_chat">{FORMAT_LABELS.openai_chat}</option>
                  <option value="anthropic_messages">{FORMAT_LABELS.anthropic_messages}</option>
                  <option value="gemini">{FORMAT_LABELS.gemini}</option>
                </select>
              </div>
              <p className="field-hint">{FORMAT_HINTS[effectiveFormat]}</p>
            </div>
          </div>

          <div className="field">
            <label className="field-label" htmlFor={`${formId}-url`}>
              Base URL
            </label>
            <input
              id={`${formId}-url`}
              className="text-input text-input--mono"
              type="url"
              value={baseUrl}
              onChange={(event) => {
                setBaseUrl(event.target.value);
                markDirty();
              }}
              placeholder={PLACEHOLDER_URL[effectiveFormat]}
              autoComplete="off"
              spellCheck={false}
              inputMode="url"
            />
            <p className="field-hint">{BASE_URL_HINT[effectiveFormat]}</p>
          </div>

          <div className="field">
            <div className="field-label-row">
              <label className="field-label" htmlFor={`${formId}-key`}>
                API key
              </label>
              {hasStoredKey && !clearApiKey && (
                <span className="key-state key-state--stored">
                  <ShieldCheck size={13} aria-hidden="true" />
                  Stored in credential vault
                </span>
              )}
              {clearApiKey && (
                <span className="key-state key-state--removing">
                  <KeyRound size={13} aria-hidden="true" />
                  Will be removed when you save
                </span>
              )}
            </div>
            <div className="key-input-row">
              <div className="key-input-wrap">
                <KeyRound size={15} className="key-input-wrap__icon" aria-hidden="true" />
                <input
                  id={`${formId}-key`}
                  className="text-input text-input--mono text-input--with-icon"
                  type={showKey ? "text" : "password"}
                  value={apiKey}
                  onChange={(event) => {
                    setApiKey(event.target.value);
                    setClearApiKey(false);
                    markDirty();
                  }}
                  disabled={clearApiKey}
                  placeholder={
                    clearApiKey
                      ? "Stored key will be removed on save"
                      : hasStoredKey
                        ? "Stored — type a new key to replace it"
                        : requiresApiKey
                          ? "Paste your API key"
                          : effectiveFormat === "openai_chat"
                            ? "Optional — paste a key if your endpoint needs one"
                            : "Optional API key"
                  }
                  autoComplete="off"
                  spellCheck={false}
                  aria-describedby={`${formId}-key-hint`}
                />
                <button
                  type="button"
                  className="icon-btn icon-btn--sm icon-btn--ghost key-input-wrap__toggle"
                  aria-label={showKey ? "Hide API key" : "Show API key"}
                  title={showKey ? "Hide API key" : "Show API key"}
                  onClick={() => setShowKey((value) => !value)}
                  disabled={clearApiKey}
                  tabIndex={-1}
                >
                  {showKey ? <EyeOff size={15} /> : <Eye size={15} />}
                </button>
              </div>
              {hasStoredKey && !clearApiKey && (
                <button
                  type="button"
                  className="btn btn--sm btn--ghost btn--danger-text"
                  onClick={() => {
                    setClearApiKey(true);
                    setApiKey("");
                    markDirty();
                  }}
                >
                  Remove key
                </button>
              )}
              {clearApiKey && (
                <button
                  type="button"
                  className="btn btn--sm btn--ghost"
                  onClick={() => {
                    setClearApiKey(false);
                    markDirty();
                  }}
                >
                  Undo
                </button>
              )}
            </div>
            <p id={`${formId}-key-hint`} className="field-hint">
              {requiresApiKey
                ? `${KEY_TRANSPORT[effectiveFormat]} Required to chat with this provider.`
                : `${KEY_TRANSPORT[effectiveFormat]} Optional for this provider — leave empty if it doesn’t need one.`}{" "}
              Keys are stored in your system credential vault and are never shown again or written to logs.
            </p>
          </div>
        </section>

        <section className="form-section" aria-labelledby={`${formId}-models`}>
          <div className="form-section__head">
            <h4 id={`${formId}-models`} className="form-section__title">
              Models
            </h4>
            <p className="form-section__copy">
              Add model IDs manually, or fetch the catalog from the provider. The first model is
              used for connection tests.
            </p>
          </div>

          <div className="field-label-row">
            <span className="field-label">
              Available models{" "}
              <span className="field-count">
                {models.length}
                {models.length === 1 ? " model" : " models"}
              </span>
            </span>
            <button
              type="button"
              className="btn btn--sm btn--secondary"
              onClick={() => void onFetchModels()}
              disabled={busy}
            >
              {fetching ? <Spinner size={14} /> : <RefreshCw size={14} />}
              {fetching ? "Fetching…" : "Fetch models"}
            </button>
          </div>

          {models.length > 0 ? (
            <ul className="model-chips" aria-label="Configured models">
              {models.map((model) => (
                <li key={model} className="model-chip">
                  <span className="model-chip__name" title={model}>
                    {model}
                  </span>
                  <button
                    type="button"
                    className="model-chip__remove"
                    aria-label={`Remove ${model}`}
                    title={`Remove ${model}`}
                    onClick={() => removeModel(model)}
                  >
                    <X size={13} />
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            <p className="model-empty">No models yet. Type an ID below or fetch the provider’s catalog.</p>
          )}

          <div className="model-add-row">
            <input
              id={`${formId}-model-input`}
              className="text-input text-input--mono"
              type="text"
              value={modelInput}
              onChange={(event) => {
                setModelInput(event.target.value);
                if (modelsError) setModelsError(null);
              }}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  addModelsFromInput();
                }
              }}
              placeholder="Add a model ID, e.g. gpt-4.1-mini"
              autoComplete="off"
              spellCheck={false}
              aria-label="Add model identifier"
            />
            <button
              type="button"
              className="btn btn--secondary"
              onClick={addModelsFromInput}
              disabled={!modelInput.trim() || models.length >= MAX_MODELS}
            >
              <Plus size={15} />
              Add
            </button>
          </div>
          {modelsError && (
            <p className="field-error" role="alert">
              {modelsError}
            </p>
          )}
          {fetchNotice && (
            <p className="field-success" role="status">
              <Check size={14} aria-hidden="true" />
              {fetchNotice}
            </p>
          )}
          {fetchError && (
            <NoticeBanner
              tone="error"
              title={errorTitle(fetchError)}
              message={fetchError.message}
              hint={errorHint(fetchError)}
              meta={errorDetails(fetchError) || undefined}
              onDismiss={() => setFetchError(null)}
            >
              {fetchError.diagnostics && (
                <ErrorDiagnosticsPanel diagnostics={fetchError.diagnostics} />
              )}
            </NoticeBanner>
          )}

          {fetchedModels && (
            <div className="fetch-panel" role="group" aria-label="Fetched models">
              <div className="fetch-panel__head">
                <div>
                  <p className="fetch-panel__title">Models from provider</p>
                  <p className="fetch-panel__sub">
                    {fetchedModels.length} available · {fetchSelection.size} selected
                  </p>
                </div>
                <div className="fetch-panel__head-actions">
                  {fetchedModels.length > 6 && (
                    <div className="fetch-search">
                      <Search size={14} aria-hidden="true" />
                      <input
                        ref={fetchSearchRef}
                        type="text"
                        value={fetchQuery}
                        onChange={(event) => setFetchQuery(event.target.value)}
                        placeholder="Filter models"
                        aria-label="Filter fetched models"
                      />
                    </div>
                  )}
                  <button
                    type="button"
                    className="link-btn"
                    onClick={() =>
                      setFetchSelection((current) => {
                        const next = new Set(current);
                        for (const model of visibleFetched) next.add(model);
                        return next;
                      })
                    }
                  >
                    Select all
                  </button>
                  <button
                    type="button"
                    className="link-btn"
                    onClick={() =>
                      setFetchSelection((current) => {
                        const next = new Set(current);
                        for (const model of visibleFetched) next.delete(model);
                        return next;
                      })
                    }
                  >
                    Clear
                  </button>
                </div>
              </div>

              {visibleFetched.length > 0 ? (
                <ul className="fetch-list">
                  {visibleFetched.map((model) => {
                    const already = models.some((item) => item.toLowerCase() === model.toLowerCase());
                    const checked = fetchSelection.has(model);
                    return (
                      <li key={model}>
                        <label className={cx("fetch-item", checked && "is-checked", already && "is-existing")}>
                          <input
                            type="checkbox"
                            checked={checked}
                            onChange={() => toggleFetched(model)}
                          />
                          <span className="fetch-item__check" aria-hidden="true">
                            {checked && <Check size={12} strokeWidth={3} />}
                          </span>
                          <span className="fetch-item__name">{model}</span>
                          {already && <span className="fetch-item__tag">added</span>}
                        </label>
                      </li>
                    );
                  })}
                </ul>
              ) : (
                <p className="fetch-panel__empty">No fetched models match “{fetchQuery.trim()}”.</p>
              )}

              <div className="fetch-panel__footer">
                <button
                  type="button"
                  className="btn btn--sm btn--ghost"
                  onClick={() => {
                    setFetchedModels(null);
                    setFetchSelection(new Set());
                    setFetchQuery("");
                  }}
                >
                  Cancel
                </button>
                <button
                  type="button"
                  className="btn btn--sm btn--primary"
                  onClick={applyFetched}
                  disabled={fetchSelection.size === 0}
                >
                  <Plus size={14} />
                  Add selected ({fetchSelection.size})
                </button>
              </div>
            </div>
          )}
        </section>

        <section className="form-section" aria-labelledby={`${formId}-generation`}>
          <div className="form-section__head">
            <h4 id={`${formId}-generation`} className="form-section__title">
              Generation
            </h4>
            <p className="form-section__copy">
              Leave sampling fields empty to use the provider’s own defaults.
            </p>
          </div>

          <div className="field-grid field-grid--three">
            <div className="field">
              <label className="field-label" htmlFor={`${formId}-max-tokens`}>
                Max output tokens
              </label>
              <input
                id={`${formId}-max-tokens`}
                className="text-input"
                type="number"
                min={1}
                max={200000}
                step={1}
                inputMode="numeric"
                value={maxTokensText}
                onChange={(event) => {
                  setMaxTokensText(event.target.value);
                  markDirty();
                }}
                placeholder="Default"
              />
              <p className="field-hint">1 – 200,000</p>
            </div>
            <div className="field">
              <label className="field-label" htmlFor={`${formId}-temperature`}>
                Temperature
              </label>
              <input
                id={`${formId}-temperature`}
                className="text-input"
                type="number"
                min={0}
                max={2}
                step={0.1}
                inputMode="decimal"
                value={temperatureText}
                onChange={(event) => {
                  setTemperatureText(event.target.value);
                  markDirty();
                }}
                placeholder="Default"
              />
              <p className="field-hint">0 – 2 · higher is more varied</p>
            </div>
            <div className="field">
              <label className="field-label" htmlFor={`${formId}-top-p`}>
                Top P
              </label>
              <input
                id={`${formId}-top-p`}
                className="text-input"
                type="number"
                min={0}
                max={1}
                step={0.05}
                inputMode="decimal"
                value={topPText}
                onChange={(event) => {
                  setTopPText(event.target.value);
                  markDirty();
                }}
                placeholder="Default"
              />
              <p className="field-hint">0 – 1 · nucleus sampling</p>
            </div>
          </div>

          <div className="switch-row">
            <div className="switch-row__text">
              <label className="switch-row__label" htmlFor={`${formId}-streaming`}>
                Stream responses
              </label>
              <p className="switch-row__copy">
                {streaming
                  ? "Replies appear as they are written. Reasoning can be shown as it arrives."
                  : "Cairn waits for the complete reply before showing it. Stop is unavailable while waiting."}
              </p>
            </div>
            <button
              id={`${formId}-streaming`}
              type="button"
              role="switch"
              aria-checked={streaming}
              aria-label="Stream responses"
              className={cx("switch", streaming && "is-on")}
              onClick={() => {
                setStreaming((value) => !value);
                markDirty();
              }}
            >
              <span className="switch__thumb" />
            </button>
          </div>

          {effectiveFormat === "openai_chat" && (
            <div className="field">
              <label className="field-label" htmlFor={`${formId}-tokens-field`}>
                Output limit field
              </label>
              <div className="select-wrap select-wrap--narrow">
                <select
                  id={`${formId}-tokens-field`}
                  className="select-input"
                  value={maxTokensField}
                  onChange={(event) => {
                    setMaxTokensField(event.target.value as MaxTokensField);
                    markDirty();
                  }}
                >
                  {MAX_TOKENS_FIELD_OPTIONS.map((option) => (
                    <option key={option.value} value={option.value}>
                      {option.label}
                    </option>
                  ))}
                </select>
              </div>
              <p className="field-hint">
                {maxTokensField === "auto"
                  ? provider?.id === "openai"
                    ? "Auto sends max_completion_tokens, which newer OpenAI models expect."
                    : "Auto sends max_tokens, which most compatible gateways accept."
                  : `Always sends ${maxTokensField} when max output tokens is set.`}
              </p>
            </div>
          )}
        </section>

        <section className="form-section" aria-labelledby={`${formId}-reasoning`}>
          <div className="form-section__head">
            <h4 id={`${formId}-reasoning`} className="form-section__title">
              Reasoning
            </h4>
            <p className="form-section__copy">
              Control whether and how strongly the model thinks before it answers. When the model
              shares its reasoning, Cairn shows it in a separate amber panel.
            </p>
          </div>

          <div className="field">
            <span className="field-label" id={`${formId}-mode-label`}>
              Reasoning mode
            </span>
            <Segmented
              label="Reasoning mode"
              value={reasoningMode}
              options={MODE_OPTIONS}
              onChange={onReasoningModeChange}
            />
            <p className="field-hint">{REASONING_MODE_HINTS[reasoningMode]}</p>
          </div>

          {reasoningMode === "enabled" && (
            <div className="reasoning-details">
              <div className="field">
                <span className="field-label">Effort</span>
                <Segmented
                  label="Reasoning effort"
                  value={reasoningEffort}
                  options={EFFORT_OPTIONS}
                  onChange={(value) => {
                    setReasoningEffort(value);
                    markDirty();
                  }}
                />
                {budget !== null && (
                  <p className="field-hint">
                    {effectiveFormat === "anthropic_messages"
                      ? `Anthropic thinking budget: ${budget.toLocaleString()} tokens. Max output tokens must be greater than this budget.`
                      : `Gemini thinking budget: ${budget.toLocaleString()} tokens.`}
                  </p>
                )}
              </div>

              {effectiveFormat === "openai_chat" && (
                <div className="field">
                  <span className="field-label">Dialect</span>
                  <Segmented
                    label="Reasoning dialect"
                    value={reasoningDialect}
                    options={DIALECT_OPTIONS}
                    onChange={(value) => {
                      setReasoningDialect(value);
                      markDirty();
                    }}
                  />
                  <p className="field-hint">{DIALECT_HINTS[reasoningDialect]}</p>
                </div>
              )}
            </div>
          )}

          {anthropicBudgetConflict && (
            <p className="inline-warning" role="alert">
              <CircleAlert size={15} aria-hidden="true" />
              <span>
                Max output tokens ({parsedMaxTokens.value?.toLocaleString()}) must be greater than
                the {reasoningEffort} thinking budget ({budget?.toLocaleString()}). Increase max
                output tokens, lower the effort, or leave max output tokens empty.
              </span>
            </p>
          )}

          {effectiveFormat === "gemini" && reasoningMode === "disabled" && (
            <p className="field-hint">
              Gemini receives thinkingBudget 0, turning thinking off for compatible models.
            </p>
          )}
          {effectiveFormat === "anthropic_messages" && reasoningMode === "disabled" && (
            <p className="field-hint">
              Anthropic has no explicit off switch, so no thinking block is sent and the model’s
              default applies. Leave the mode on Provider default unless you need to omit the
              setting.
            </p>
          )}

          <div className="reasoning-summary">
            <span className="reasoning-summary__dot" aria-hidden="true" />
            <span className="reasoning-summary__label">Current behavior</span>
            <span className="reasoning-summary__value">
              {reasoningSummary(effectiveFormat, {
                mode: reasoningMode,
                effort: reasoningEffort,
                dialect: effectiveFormat === "openai_chat" ? reasoningDialect : "native",
              })}
            </span>
          </div>
        </section>

        <section className="form-section" aria-labelledby={`${formId}-advanced`}>
          <div className="form-section__head">
            <h4 id={`${formId}-advanced`} className="form-section__title">
              Advanced request options
            </h4>
            <p className="form-section__copy">
              For gateways that need extra headers or body fields. Optional — most providers work
              without these.
            </p>
          </div>

          <div className="field">
            <div className="field-label-row">
              <span className="field-label">
                Custom headers <span className="field-count">{headerRows.length} / {MAX_HEADERS}</span>
              </span>
              <button
                type="button"
                className="btn btn--sm btn--ghost"
                onClick={() => {
                  setHeaderRows((rows) => [...rows, { id: nextHeaderId(), name: "", value: "" }]);
                  markDirty();
                }}
                disabled={headerRows.length >= MAX_HEADERS}
              >
                <Plus size={14} />
                Add header
              </button>
            </div>
            {headerRows.length === 0 ? (
              <p className="model-empty">
                No custom headers. Add one for gateways that ask for an extra key, app name, or
                routing hint.
              </p>
            ) : (
              <div className="header-rows">
                {headerRows.map((row, index) => (
                  <div className="header-row" key={row.id}>
                    <input
                      className="text-input text-input--mono"
                      type="text"
                      value={row.name}
                      onChange={(event) => {
                        const value = event.target.value;
                        setHeaderRows((rows) =>
                          rows.map((item) => (item.id === row.id ? { ...item, name: value } : item)),
                        );
                        markDirty();
                      }}
                      placeholder="Header name, e.g. HTTP-Referer"
                      aria-label={`Header ${index + 1} name`}
                      autoComplete="off"
                      spellCheck={false}
                    />
                    <input
                      className="text-input text-input--mono"
                      type="text"
                      value={row.value}
                      onChange={(event) => {
                        const value = event.target.value;
                        setHeaderRows((rows) =>
                          rows.map((item) => (item.id === row.id ? { ...item, value } : item)),
                        );
                        markDirty();
                      }}
                      placeholder="Value"
                      aria-label={`Header ${index + 1} value`}
                      autoComplete="off"
                      spellCheck={false}
                    />
                    <button
                      type="button"
                      className="icon-btn icon-btn--sm icon-btn--ghost icon-btn--danger"
                      aria-label={`Remove header ${index + 1}`}
                      title="Remove header"
                      onClick={() => {
                        setHeaderRows((rows) => rows.filter((item) => item.id !== row.id));
                        markDirty();
                      }}
                    >
                      <Trash2 size={14} />
                    </button>
                  </div>
                ))}
              </div>
            )}
            <p className="field-hint">
              Host, connection, and content-length headers are managed by Cairn and can’t be
              overridden. Values are stored locally and never written to logs.
            </p>
          </div>

          <div className="field">
            <label className="field-label" htmlFor={`${formId}-extra-body`}>
              Extra request body <span className="field-count">JSON object, optional</span>
            </label>
            <textarea
              id={`${formId}-extra-body`}
              className={cx("text-area text-area--code", extraBodyError && "has-error")}
              value={extraBodyText}
              onChange={(event) => {
                setExtraBodyText(event.target.value);
                if (extraBodyError) setExtraBodyError(null);
                markDirty();
              }}
              onBlur={() => {
                const parsed = parseExtraBody(extraBodyText);
                setExtraBodyError(parsed.ok ? null : parsed.error);
              }}
              rows={4}
              placeholder={'{\n  "enable_thinking": false\n}'}
              spellCheck={false}
              autoCapitalize="off"
              autoCorrect="off"
              aria-invalid={Boolean(extraBodyError)}
              aria-describedby={`${formId}-extra-hint`}
            />
            {extraBodyError ? (
              <p className="field-error" role="alert">
                {extraBodyError}
              </p>
            ) : (
              <p id={`${formId}-extra-hint`} className="field-hint">
                Merged into every request body before Cairn’s own fields. Model, messages,
                streaming, and reasoning settings always take precedence, so use this for
                gateway-specific switches such as <code>enable_thinking</code> or{" "}
                <code>provider.order</code>. Maximum 32 KB.
              </p>
            )}
          </div>
        </section>

        {!provider?.builtin && provider && (
          <p className="provider-editor__tip">
            <ShieldCheck size={14} aria-hidden="true" />
            Need reasoning controls for a gateway? Set its API format to OpenAI-compatible and choose
            a dialect above, or add fields under Advanced request options.
          </p>
        )}
      </div>

      <footer className="provider-editor__foot">
        {provider && !provider.builtin ? (
          <button
            type="button"
            className="btn btn--ghost btn--danger-text"
            onClick={onDelete}
            disabled={busy}
          >
            <Trash2 size={15} />
            Remove provider
          </button>
        ) : (
          <span className="provider-editor__foot-note">
            {isBuiltin ? "Built-in providers can’t be removed." : "A custom provider for any endpoint."}
          </span>
        )}
        <div className="provider-editor__foot-actions">
          <button
            type="button"
            className="btn btn--secondary"
            onClick={() => void onTest()}
            disabled={busy}
            title="Send a small test request using these unsaved values"
          >
            {testing ? <Spinner size={15} /> : <PlugZap size={15} />}
            {testing ? "Testing…" : "Test connection"}
          </button>
          <button type="submit" className="btn btn--primary" disabled={busy || (!dirty && !isNew)}>
            {saving ? <Spinner size={15} /> : <Save size={15} />}
            {saving ? "Saving…" : saveLabel}
          </button>
        </div>
      </footer>
    </form>
  );
}
