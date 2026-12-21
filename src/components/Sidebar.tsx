import {
  useEffect,
  useState,
  useMemo,
  useRef,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { MessageSquareText, MoreHorizontal, PanelLeftClose, Plus, Search, Settings2, X } from "lucide-react";
import { cx, historyGroup, modKeyLabel, type HistoryGroup, shortcutLabel } from "../lib/format";
import { isProviderReady } from "../lib/providers";
import { api } from "../lib/api";
import { useCairn } from "../store/useCairn";
import type { ConversationSummary } from "../types";
import { CairnMark } from "./Brand";
import { Kbd, Select } from "./Primitives";

const GROUP_ORDER: HistoryGroup[] = [
  "Pinned",
  "Today",
  "Yesterday",
  "Previous 7 days",
  "Previous 30 days",
  "Older",
];

interface Group {
  label: HistoryGroup;
  items: ConversationSummary[];
}

export function Sidebar() {
  const conversations = useCairn((state) => state.conversations);
  const providers = useCairn((state) => state.providers);
  const activeConversationId = useCairn((state) => state.activeConversationId);
  const sidebarCollapsed = useCairn((state) => state.sidebarCollapsed);
  const sidebarWidth = useCairn((state) => state.sidebarWidth);
  const mobileOpen = useCairn((state) => state.mobileSidebarOpen);
  const searchQuery = useCairn((state) => state.searchQuery);
  const searchFocusTick = useCairn((state) => state.searchFocusTick);

  const selectConversation = useCairn((state) => state.selectConversation);
  const newConversation = useCairn((state) => state.newConversation);
  const setSearchQuery = useCairn((state) => state.setSearchQuery);
  const setSidebarCollapsed = useCairn((state) => state.setSidebarCollapsed);
  const setSidebarWidth = useCairn((state) => state.setSidebarWidth);
  const setMobileSidebarOpen = useCairn((state) => state.setMobileSidebarOpen);
  const openContextMenu = useCairn((state) => state.openContextMenu);
  const openSettings = useCairn((state) => state.openSettings);

  const searchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (searchFocusTick === 0) return;
    const timer = window.setTimeout(() => {
      searchRef.current?.focus();
      searchRef.current?.select();
    }, 70);
    return () => window.clearTimeout(timer);
  }, [searchFocusTick]);

  const [chosenFilter, setFilter] = useState("");
  const tags = Array.from(
    new Set(conversations.flatMap((c) => c.tags.split(",")).filter(Boolean)),
  ).sort();
  const filter = chosenFilter.startsWith("#") && !tags.includes(chosenFilter.slice(1))
    ? ""
    : chosenFilter;
  const archived = conversations.filter((c) => c.archived);
  const requestConfirm = useCairn((s) => s.requestConfirm);
  const [hits, setHits] = useState<Set<string> | null>(null);
  const [searchError, setSearchError] = useState(false);
  useEffect(() => {
    let live = true;
    setSearchError(false);
    setHits(null);
    if (!searchQuery.trim()) return;
    const timer = setTimeout(
      () =>
        void api
          .searchHistory(searchQuery)
          .then((ids) => {
            if (live) setHits(new Set(ids));
          })
          .catch(() => {
            if (live) setSearchError(true);
          }),
      180,
    );
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [searchQuery, conversations]);
  const groups = useMemo<Group[]>(() => {
    const filtered = searchQuery.trim()
      ? conversations.filter((c) => hits?.has(c.id))
      : conversations;
    const buckets = new Map<HistoryGroup, ConversationSummary[]>();
    for (const item of filtered) {
      if (
        item.archived !== (filter === "archive") ||
        (filter.startsWith("#") && !item.tags.split(",").includes(filter.slice(1)))
      )
        continue;
      const group = item.pinned ? "Pinned" : historyGroup(item.updatedAt);
      const bucket = buckets.get(group);
      if (bucket) bucket.push(item);
      else buckets.set(group, [item]);
    }
    return GROUP_ORDER.flatMap((label) => {
      const items = buckets.get(label);
      return items && items.length > 0 ? [{ label, items }] : [];
    });
  }, [conversations, searchQuery, filter, hits]);

  const readyCount = providers.filter(isProviderReady).length;
  const searching = searchQuery.trim().length > 0;

  const onResizeStart = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (window.innerWidth <= 900) return;
    event.preventDefault();
    const handle = event.currentTarget;
    const startX = event.clientX;
    const startWidth = sidebarWidth;
    handle.setPointerCapture(event.pointerId);
    document.body.classList.add("is-resizing");

    const onMove = (moveEvent: PointerEvent) => {
      setSidebarWidth(startWidth + (moveEvent.clientX - startX));
    };
    const onEnd = () => {
      document.body.classList.remove("is-resizing");
      handle.removeEventListener("pointermove", onMove);
      handle.removeEventListener("pointerup", onEnd);
      handle.removeEventListener("pointercancel", onEnd);
    };
    handle.addEventListener("pointermove", onMove);
    handle.addEventListener("pointerup", onEnd);
    handle.addEventListener("pointercancel", onEnd);
  };

  const select = (id: string) => {
    void selectConversation(id);
  };

  const showActions = (item: ConversationSummary, x: number, y: number) => {
    openContextMenu(item.id, x, y);
  };

  const style = { "--sidebar-width": `${sidebarWidth}px` } as CSSProperties;

  return (
    <>
      {mobileOpen && (
        <button
          type="button"
          className="sidebar-backdrop"
          aria-label="Close sidebar"
          onClick={() => setMobileSidebarOpen(false)}
        />
      )}
      <aside
        className={cx(
          "sidebar",
          sidebarCollapsed && "is-collapsed",
          mobileOpen && "is-mobile-open",
        )}
        style={style}
        aria-label="Conversations and navigation"
      >
        <div className="sidebar__inner">
          <div className="sidebar__header">
            <div className="brand">
              <CairnMark size={32} className="brand__mark" />
              <div className="brand__text">
                <span className="brand__name">Cairn</span>
                <span className="brand__tag">Thinking space</span>
              </div>
            </div>
            <button
              type="button"
              className="icon-btn icon-btn--md icon-btn--ghost sidebar__collapse"
              aria-label={`Collapse sidebar (${modKeyLabel}+B)`}
              title={`Collapse sidebar (${modKeyLabel}+B)`}
              onClick={() => setSidebarCollapsed(true)}
            >
              <PanelLeftClose size={17} />
            </button>
          </div>

          <div className="sidebar__actions">
            <button
              type="button"
              className="new-chat-btn"
              onClick={newConversation}
              title={`New conversation (${modKeyLabel}+N)`}
            >
              <span className="new-chat-btn__label">
                <Plus size={16} strokeWidth={2.2} />
                New conversation
              </span>
              <span className="new-chat-btn__kbd">{modKeyLabel} N</span>
            </button>

            <div className="search-field">
              <Search size={15} className="search-field__icon" aria-hidden="true" />
              <input
                ref={searchRef}
                id="conversation-search"
                type="text"
                className="search-field__input"
                placeholder="Search conversations"
                aria-label="Search conversations"
                value={searchQuery}
                onChange={(event) => setSearchQuery(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Escape") {
                    if (searchQuery) setSearchQuery("");
                    else event.currentTarget.blur();
                  }
                }}
              />
              {searchQuery ? (
                <button
                  type="button"
                  className="search-field__clear"
                  aria-label="Clear search"
                  onClick={() => {
                    setSearchQuery("");
                    searchRef.current?.focus();
                  }}
                >
                  <X size={13} />
                </button>
              ) : (
                <span className="search-field__kbd">{modKeyLabel} K</span>
              )}
            </div>
          </div>

          <div className="history-filter">
            <Select
              label="History filter"
              icon={<MessageSquareText size={15} aria-hidden="true" />}
              value={filter}
              onChange={setFilter}
              options={[
                { value: "", label: "Conversations" },
                { value: "archive", label: `Archive (${archived.length})` },
                ...tags.map((tag) => ({ value: "#" + tag, label: "#" + tag })),
              ]}
            />
            {filter === "archive" && archived.length > 0 && (
              <button
                className="btn btn--sm btn--danger-outline"
                onClick={() =>
                  requestConfirm({
                    title: "Empty archive?",
                    body:
                      "Permanently delete all " +
                      archived.length +
                      " archived conversations, including hidden search results?",
                    tone: "danger",
                    confirmLabel: "Delete all archived",
                    onConfirm: async () => {
                      for (const item of archived)
                        await useCairn.getState().deleteConversation(item.id);
                    },
                  })
                }
              >
                Empty
              </button>
            )}
          </div>
          <nav className="history" aria-label="Conversation history">
            {groups.length === 0 ? (
              <div className="history__empty">
                {searchError ? (
                  <p role="alert">Could not search. Try a shorter query.</p>
                ) : searching && !hits ? (
                  <p>Searching…</p>
                ) : filter && !searching ? (
                  <p>No conversations in this view.</p>
                ) : searching ? (
                  <>
                    <p className="history__empty-title">
                      No conversations match “{searchQuery.trim()}”
                    </p>
                    <button type="button" className="link-btn" onClick={() => setSearchQuery("")}>
                      Clear search
                    </button>
                  </>
                ) : (
                  <>
                    <p className="history__empty-title">No conversations yet</p>
                    <p className="history__empty-copy">
                      Your conversations will appear here, saved only on this device.
                    </p>
                  </>
                )}
              </div>
            ) : (
              groups.map((group) => (
                <section className="history__group" key={group.label} aria-label={group.label}>
                  <h2 className="history__label">{group.label}</h2>
                  <ul className="history__list">
                    {group.items.map((item) => {
                      const active = item.id === activeConversationId;
                      return (
                        <li key={item.id}>
                          <div
                            className={cx("conv-item", active && "is-active")}
                            onContextMenu={(event) => {
                              event.preventDefault();
                              showActions(item, event.clientX, event.clientY);
                            }}
                          >
                            <button
                              type="button"
                              className="conv-item__main"
                              onClick={() => select(item.id)}
                              aria-current={active ? "page" : undefined}
                            >
                              <span className="conv-item__title">{item.title}</span>
                              {item.preview && (
                                <span className="conv-item__preview">{item.preview}</span>
                              )}
                            </button>
                            <button
                              type="button"
                              className="conv-item__more"
                              aria-label={`Actions for ${item.title}`}
                              title="More actions"
                              onClick={(event) => {
                                event.stopPropagation();
                                const rect = event.currentTarget.getBoundingClientRect();
                                showActions(item, rect.right, rect.bottom + 4);
                              }}
                            >
                              <MoreHorizontal size={15} />
                            </button>
                          </div>
                        </li>
                      );
                    })}
                  </ul>
                </section>
              ))
            )}
          </nav>

          <div className="sidebar__footer">
            <button
              type="button"
              className="sidebar-settings"
              onClick={() => openSettings("general")}
            >
              <Settings2 size={17} />
              <span>Settings</span>
              <Kbd>{shortcutLabel("Mod,")}</Kbd>
            </button>
            <div className="sidebar-status">
              <span
                className={cx("status-dot", readyCount === 0 && "status-dot--muted")}
                aria-hidden="true"
              />
              <span>
                {readyCount === 0
                  ? "No provider connected yet"
                  : `${readyCount} provider${readyCount === 1 ? "" : "s"} ready`}
              </span>
            </div>
          </div>
        </div>
        <div
          className="sidebar-resizer"
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize sidebar"
          title="Drag to resize · double-click to reset"
          onPointerDown={onResizeStart}
          onDoubleClick={() => setSidebarWidth(288)}
        />
      </aside>
    </>
  );
}
