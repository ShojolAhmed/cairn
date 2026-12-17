import type { CSSProperties } from "react";
import { ArrowUpRight, Code2, Compass, Lightbulb, PenLine, PlugZap, ShieldCheck } from "lucide-react";
import { isProviderReady } from "../lib/providers";
import { useCairn } from "../store/useCairn";

interface Suggestion {
  icon: typeof Lightbulb;
  tone: "amber" | "spruce" | "plum" | "slate";
  title: string;
  description: string;
  prompt: string;
}

const SUGGESTIONS: Suggestion[] = [
  {
    icon: Lightbulb,
    tone: "amber",
    title: "Explain a concept",
    description: "How large language models work",
    prompt: "Explain how large language models work, as if I were a curious beginner. Use a simple analogy and a short example.",
  },
  {
    icon: PenLine,
    tone: "spruce",
    title: "Draft with care",
    description: "A warm note to a new colleague",
    prompt: "Draft a warm, concise welcome note to a new colleague joining my team on Monday. Keep it under 120 words.",
  },
  {
    icon: Code2,
    tone: "plum",
    title: "Untangle some code",
    description: "Debug a tricky async problem",
    prompt: "Help me debug an async race condition. Ask me for the relevant code and language first, then walk me through the likely cause step by step.",
  },
  {
    icon: Compass,
    tone: "slate",
    title: "Make a plan",
    description: "A focused, realistic week",
    prompt: "Help me plan a focused week. Ask me about my top priorities and commitments, then suggest a simple day-by-day plan.",
  },
];

export function EmptyState() {
  const providers = useCairn((state) => state.providers);
  const setDraft = useCairn((state) => state.setDraft);
  const requestComposerFocus = useCairn((state) => state.requestComposerFocus);
  const openSettings = useCairn((state) => state.openSettings);

  const readyCount = providers.filter(isProviderReady).length;

  const useSuggestion = (prompt: string) => {
    setDraft(prompt);
    requestComposerFocus();
  };

  return (
    <div className="empty-wrap">
      <div className="empty-state">
        <div className="empty-state__eyebrow">
          <span className="empty-state__rule" aria-hidden="true" />
          Your quiet thinking space
        </div>
        <h1 className="empty-state__title">
          What’s on your mind?
        </h1>
        <p className="empty-state__subtitle">
          Ask a question, shape an idea, or work through a problem — with the model you choose.
        </p>

        {readyCount === 0 && (
          <div className="setup-card" role="note">
            <span className="setup-card__icon" aria-hidden="true">
              <PlugZap size={18} />
            </span>
            <div className="setup-card__body">
              <p className="setup-card__title">Connect a provider to begin</p>
              <p className="setup-card__copy">
                Add an API key for a cloud provider, or point Cairn at a local model with Ollama or a custom gateway.
              </p>
            </div>
            <button
              type="button"
              className="btn btn--sm btn--primary"
              onClick={() => openSettings("providers")}
            >
              Set up providers
            </button>
          </div>
        )}

        <div className="suggestions" aria-label="Conversation starters">
          {SUGGESTIONS.map((suggestion, index) => {
            const Icon = suggestion.icon;
            return (
              <button
                key={suggestion.title}
                type="button"
                className="suggestion"
                style={{ "--i": index } as CSSProperties}
                onClick={() => useSuggestion(suggestion.prompt)}
              >
                <span className={`suggestion__icon tone-${suggestion.tone}`} aria-hidden="true">
                  <Icon size={18} />
                </span>
                <span className="suggestion__text">
                  <span className="suggestion__title">{suggestion.title}</span>
                  <span className="suggestion__description">{suggestion.description}</span>
                </span>
                <ArrowUpRight size={16} className="suggestion__arrow" aria-hidden="true" />
              </button>
            );
          })}
        </div>

        <p className="empty-state__foot">
          <ShieldCheck size={14} aria-hidden="true" />
          Private by default · conversations stay on this device
        </p>
      </div>
    </div>
  );
}
