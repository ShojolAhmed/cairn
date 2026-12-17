import { useEffect, useRef, useState } from "react";
import { Brain, ChevronDown } from "lucide-react";
import { cx } from "../lib/format";

interface ReasoningPanelProps {
  reasoning: string;
  streaming: boolean;
  hasAnswer: boolean;
}

/**
 * Collapsible reasoning trace. Opens on its own while the model is still
 * thinking, then folds away once the answer starts so the reply stays primary.
 * A manual toggle always wins until the next generation's streaming begins.
 */
export function ReasoningPanel({ reasoning, streaming, hasAnswer }: ReasoningPanelProps) {
  const [open, setOpen] = useState(streaming && !hasAnswer);
  const touched = useRef(false);

  useEffect(() => {
    if (touched.current) return;
    setOpen(streaming && !hasAnswer);
  }, [streaming, hasAnswer]);

  const thinking = streaming && !hasAnswer;
  const length = reasoning.trim().length;

  return (
    <div className={cx("reasoning", open && "is-open", thinking && "is-thinking")}>
      <button
        type="button"
        className="reasoning__toggle"
        aria-expanded={open}
        onClick={() => {
          touched.current = true;
          setOpen((value) => !value);
        }}
      >
        <span className="reasoning__badge" aria-hidden="true">
          <Brain size={14} />
        </span>
        <span className="reasoning__heading">
          <span className="reasoning__title">{thinking ? "Thinking it through" : "Reasoning"}</span>
          <span className="reasoning__meta">
            {thinking ? (
              <span className="reasoning__pulse" aria-label="Reasoning in progress">
                <span />
                <span />
                <span />
              </span>
            ) : (
              `${length.toLocaleString()} character${length === 1 ? "" : "s"}`
            )}
          </span>
        </span>
        <ChevronDown size={16} className="reasoning__chevron" aria-hidden="true" />
      </button>
      <div className="reasoning__body" aria-hidden={!open}>
        <div className="reasoning__body-inner">
          <div className="reasoning__text">{reasoning.trim()}</div>
        </div>
      </div>
    </div>
  );
}
