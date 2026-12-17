import { useEffect } from "react";
import { Plus } from "lucide-react";
import { cx } from "../../lib/format";
import { isProviderReady, providerStatus } from "../../lib/providers";
import { NEW_PROVIDER, useCairn } from "../../store/useCairn";
import type { ProviderConfig } from "../../types";
import { ProviderMark } from "../Primitives";
import { ProviderEditor } from "./ProviderEditor";

function statusText(provider: ProviderConfig): string {
  if (provider.requiresApiKey && !provider.hasApiKey) return "Needs API key";
  if (provider.models.length === 0) return "No models";
  // Custom providers do not require a key, but they may still have one stored;
  // only say "no key" when there genuinely is none.
  return !provider.requiresApiKey && !provider.hasApiKey ? "Ready · no key" : "Ready";
}

export function ProvidersPanel() {
  const providers = useCairn((state) => state.providers);
  const selectedId = useCairn((state) => state.settingsProviderId);
  const dirty = useCairn((state) => state.providerEditorDirty);
  const setSettingsProviderId = useCairn((state) => state.setSettingsProviderId);
  const setProviderEditorDirty = useCairn((state) => state.setProviderEditorDirty);
  const requestConfirm = useCairn((state) => state.requestConfirm);

  const selectedExists =
    selectedId !== null &&
    selectedId !== NEW_PROVIDER &&
    providers.some((provider) => provider.id === selectedId);
  const resolvedId: string | null =
    selectedId === NEW_PROVIDER
      ? NEW_PROVIDER
      : selectedExists
        ? selectedId
        : (providers[0]?.id ?? null);

  // Keep the stored selection in sync with what is actually on screen, so a
  // provider switch or a finished delete restores a sensible baseline.
  useEffect(() => {
    if (selectedId === NEW_PROVIDER) return;
    if (selectedId === null) {
      if (providers.length > 0) setSettingsProviderId(providers[0].id);
      return;
    }
    if (!providers.some((provider) => provider.id === selectedId)) {
      setSettingsProviderId(providers[0]?.id ?? null);
    }
  }, [selectedId, providers, setSettingsProviderId]);

  const creatingNew = resolvedId === NEW_PROVIDER;
  const selectedProvider =
    resolvedId && resolvedId !== NEW_PROVIDER
      ? providers.find((provider) => provider.id === resolvedId) ?? null
      : null;
  const readyCount = providers.filter(isProviderReady).length;

  const guard = (action: () => void) => {
    if (!dirty) {
      action();
      return;
    }
    requestConfirm({
      title: "Discard unsaved changes?",
      body: "Your edits to this provider haven’t been saved. Switching now will discard them.",
      confirmLabel: "Discard changes",
      tone: "danger",
      onConfirm: () => {
        setProviderEditorDirty(false);
        action();
      },
    });
  };

  const chooseProvider = (id: string) => {
    if (id === resolvedId) return;
    guard(() => setSettingsProviderId(id));
  };

  const addCustomProvider = () => {
    if (resolvedId === NEW_PROVIDER) return;
    guard(() => setSettingsProviderId(NEW_PROVIDER));
  };

  const handleSaved = (saved: ProviderConfig) => {
    if (creatingNew || resolvedId === null) {
      setProviderEditorDirty(false);
      setSettingsProviderId(saved.id);
    }
  };

  const handleDeleted = () => {
    setProviderEditorDirty(false);
    setSettingsProviderId(null);
  };

  return (
    <div className="providers-panel">
      <h2 id="settings-heading" className="sr-only">
        Providers
      </h2>

      <aside className="providers-list" aria-label="Configured providers">
        <div className="providers-list__head">
          <span className="providers-list__title">Providers</span>
          <span className="providers-list__count">
            {readyCount} of {providers.length} ready
          </span>
        </div>

        <div className="providers-list__scroll">
          {providers.length === 0 ? (
            <p className="providers-list__empty">No providers configured yet.</p>
          ) : (
            <ul className="providers-list__items">
              {providers.map((provider) => {
                const active = resolvedId === provider.id;
                const status = providerStatus(provider);
                return (
                  <li key={provider.id}>
                    <button
                      type="button"
                      className={cx("provider-item", active && "is-active")}
                      aria-current={active ? "true" : undefined}
                      onClick={() => chooseProvider(provider.id)}
                    >
                      <ProviderMark provider={provider} size="sm" />
                      <span className="provider-item__text">
                        <span className="provider-item__name">{provider.name}</span>
                        <span className={cx("provider-item__status", `is-${status.tone}`)}>
                          <span className="provider-item__dot" aria-hidden="true" />
                          {statusText(provider)}
                        </span>
                      </span>
                    </button>
                  </li>
                );
              })}

              {creatingNew && (
                <li>
                  <div className="provider-item provider-item--new is-active" aria-current="true">
                    <span className="provider-mark provider-mark--sm tone-spruce" aria-hidden="true">
                      +
                    </span>
                    <span className="provider-item__text">
                      <span className="provider-item__name">New custom provider</span>
                      <span className="provider-item__status is-warn">
                        <span className="provider-item__dot" aria-hidden="true" />
                        Not saved yet
                      </span>
                    </span>
                  </div>
                </li>
              )}
            </ul>
          )}
        </div>

        <div className="providers-list__foot">
          <button
            type="button"
            className="btn btn--secondary btn--block"
            onClick={addCustomProvider}
            disabled={providers.length >= 100}
          >
            <Plus size={15} />
            Add custom provider
          </button>
          <p className="providers-list__note">
            Use a custom provider for OpenAI-compatible gateways, local servers, or proxies.
          </p>
        </div>
      </aside>

      <div className="providers-main">
        {selectedProvider || creatingNew ? (
          <ProviderEditor
            key={creatingNew ? "new" : selectedProvider?.id ?? "none"}
            provider={selectedProvider}
            onSaved={handleSaved}
            onDeleted={handleDeleted}
          />
        ) : (
          <div className="providers-main__empty">
            <ProviderMark fallbackName="Cairn" size="lg" />
            <h3>Connect your first provider</h3>
            <p>
              Add an API key to a built-in provider, or create a custom provider for any
              OpenAI-compatible endpoint.
            </p>
            <button type="button" className="btn btn--primary" onClick={addCustomProvider}>
              <Plus size={15} />
              Add custom provider
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
