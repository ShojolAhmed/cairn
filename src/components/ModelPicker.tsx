import { useEffect, useMemo, useRef, useState } from "react";
import { ArrowUpRight, Check, ChevronDown, Plus, PlugZap, Search, Settings2 } from "lucide-react";
import { cx } from "../lib/format";
import { isProviderReady, providerStatus } from "../lib/providers";
import { NEW_PROVIDER, chatChoice, resolveSelection, useCairn } from "../store/useCairn";
import type { ProviderConfig } from "../types";
import { ProviderMark } from "./Primitives";

interface ReadyGroup {
  provider: ProviderConfig;
  models: string[];
}

export function ModelPicker() {
  const providers = useCairn((state) => state.providers);
  const settings = useCairn((state) => state.settings);
  const selectModel = useCairn((state) => state.selectModel);
  const openSettings = useCairn((state) => state.openSettings);
  const requestComposerFocus = useCairn((state) => state.requestComposerFocus);

  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  const choice = useCairn(chatChoice);
  const inChat = useCairn((s) => !!s.activeConversationId);
  const selection = resolveSelection(
    providers,
    choice ? { activeProviderId: choice[0], activeModel: choice[1] } : settings,
  );
  const readyProviders = useMemo(
    () => providers.filter((provider) => isProviderReady(provider) && provider.models.length > 0),
    [providers],
  );
  const unreadyProviders = useMemo(
    () =>
      providers.filter((provider) => !isProviderReady(provider) || provider.models.length === 0),
    [providers],
  );
  const totalModels = readyProviders.reduce((total, provider) => total + provider.models.length, 0);

  useEffect(() => {
    if (!open) {
      setQuery("");
      return;
    }
    const onPointerDown = (event: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        setOpen(false);
        triggerRef.current?.focus();
      }
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown, true);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown, true);
    };
  }, [open]);

  useEffect(() => {
    if (open && totalModels > 6) {
      const timer = window.setTimeout(() => searchRef.current?.focus(), 30);
      return () => window.clearTimeout(timer);
    }
    return undefined;
  }, [open, totalModels]);

  const close = (returnFocus = false) => {
    setOpen(false);
    if (returnFocus) triggerRef.current?.focus();
  };

  if (!selection) {
    return (
      <button
        type="button"
        className="model-trigger model-trigger--empty"
        onClick={() => openSettings("providers")}
        title="Connect a provider"
      >
        <PlugZap size={15} />
        <span>Connect a provider</span>
      </button>
    );
  }

  const normalizedQuery = query.trim().toLowerCase();
  const visibleReady: ReadyGroup[] = readyProviders
    .map((provider) => ({
      provider,
      models: normalizedQuery
        ? provider.models.filter((model) =>
            `${provider.name} ${model}`.toLowerCase().includes(normalizedQuery),
          )
        : provider.models,
    }))
    .filter((group) => group.models.length > 0);
  const visibleUnready = normalizedQuery
    ? unreadyProviders.filter((provider) => provider.name.toLowerCase().includes(normalizedQuery))
    : unreadyProviders;
  const hasResults = visibleReady.length > 0 || visibleUnready.length > 0;

  const choose = (providerId: string, model: string) => {
    setOpen(false);
    void selectModel(providerId, model);
    requestComposerFocus();
  };

  return (
    <div className="model-picker" ref={rootRef}>
      <button
        ref={triggerRef}
        type="button"
        className={cx("model-trigger", open && "is-open")}
        aria-haspopup="dialog"
        aria-expanded={open}
        title={`Model: ${selection.provider.name} · ${selection.model}`}
        onClick={() => setOpen((value) => !value)}
      >
        <ProviderMark provider={selection.provider} size="xs" />
        <span className="model-trigger__text">
          <span className="model-trigger__provider">{selection.provider.name}</span>
          <span className="model-trigger__sep" aria-hidden="true">
            /
          </span>
          <span className="model-trigger__model">{selection.model}</span>
        </span>
        <ChevronDown size={15} className="model-trigger__chevron" aria-hidden="true" />
      </button>

      {open && (
        <div className="model-menu" role="dialog" aria-label="Choose a model">
          <div className="model-menu__head">
            <span className="model-menu__title">
              {inChat ? "Model for this chat" : "Default model"}
            </span>
            <span className="model-menu__count">{readyProviders.length} connected</span>
          </div>

          {totalModels > 6 && (
            <div className="model-menu__search">
              <Search size={14} aria-hidden="true" />
              <input
                ref={searchRef}
                type="text"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="Filter models and providers"
                aria-label="Filter models"
              />
            </div>
          )}

          <div className="model-menu__scroll" role="listbox" aria-label="Available models">
            {visibleReady.map(({ provider, models }) => (
              <section className="model-group" key={provider.id}>
                <div className="model-group__label">
                  <ProviderMark provider={provider} size="xs" />
                  <span>{provider.name}</span>
                </div>
                <div className="model-group__list">
                  {models.map((model) => {
                    const selected =
                      selection.provider.id === provider.id && selection.model === model;
                    return (
                      <button
                        key={model}
                        type="button"
                        role="option"
                        aria-selected={selected}
                        className={cx("model-option", selected && "is-selected")}
                        onClick={() => choose(provider.id, model)}
                      >
                        <span className="model-option__name">{model}</span>
                        {selected && <Check size={15} aria-hidden="true" />}
                      </button>
                    );
                  })}
                </div>
              </section>
            ))}

            {visibleUnready.length > 0 && (
              <section className="model-group model-group--setup">
                <div className="model-group__label model-group__label--muted">
                  <span>Needs setup</span>
                </div>
                <div className="model-group__list">
                  {visibleUnready.map((provider) => (
                    <button
                      key={provider.id}
                      type="button"
                      className="setup-provider"
                      onClick={() => {
                        close();
                        openSettings("providers", provider.id);
                      }}
                    >
                      <ProviderMark provider={provider} size="xs" />
                      <span className="setup-provider__text">
                        <span className="setup-provider__name">{provider.name}</span>
                        <span className="setup-provider__status">
                          {providerStatus(provider).label}
                        </span>
                      </span>
                      <ArrowUpRight size={14} aria-hidden="true" />
                    </button>
                  ))}
                </div>
              </section>
            )}

            {!hasResults && (
              <div className="model-menu__empty">No models match “{query.trim()}”.</div>
            )}
          </div>

          <div className="model-menu__footer">
            {choice && (
              <button className="model-menu__foot-btn" onClick={() => choose("", "")}>
                Use default
              </button>
            )}
            <button
              type="button"
              className="model-menu__foot-btn"
              onClick={() => {
                close();
                openSettings("providers");
              }}
            >
              <Settings2 size={14} />
              Manage providers
            </button>
            <button
              type="button"
              className="model-menu__foot-btn"
              onClick={() => {
                close();
                openSettings("providers", NEW_PROVIDER);
              }}
            >
              <Plus size={14} />
              Custom provider
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
