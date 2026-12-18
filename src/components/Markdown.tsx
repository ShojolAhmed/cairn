import {
  isValidElement,
  memo,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import rehypeHighlight from "rehype-highlight";
import { Check, Copy, ImageOff } from "lucide-react";
import { copyText, cx } from "../lib/format";
import { useCairn } from "../store/useCairn";

const LANGUAGE_LABELS: Record<string, string> = {
  bash: "Shell",
  sh: "Shell",
  shell: "Shell",
  zsh: "Shell",
  console: "Console",
  c: "C",
  cpp: "C++",
  csharp: "C#",
  cs: "C#",
  css: "CSS",
  diff: "Diff",
  dockerfile: "Dockerfile",
  go: "Go",
  graphql: "GraphQL",
  html: "HTML",
  xml: "XML",
  ini: "INI",
  java: "Java",
  js: "JavaScript",
  javascript: "JavaScript",
  jsx: "JSX",
  json: "JSON",
  kotlin: "Kotlin",
  lua: "Lua",
  md: "Markdown",
  markdown: "Markdown",
  php: "PHP",
  plaintext: "Text",
  text: "Text",
  powershell: "PowerShell",
  ps1: "PowerShell",
  py: "Python",
  python: "Python",
  rb: "Ruby",
  rs: "Rust",
  rust: "Rust",
  scss: "SCSS",
  sql: "SQL",
  swift: "Swift",
  toml: "TOML",
  ts: "TypeScript",
  typescript: "TypeScript",
  tsx: "TSX",
  yaml: "YAML",
  yml: "YAML",
};

interface CodeMeta {
  text: string;
  language: string | null;
}

function extractCodeMeta(children: ReactNode): CodeMeta {
  let text = "";
  let language: string | null = null;

  const classNameOf = (node: unknown): string => {
    if (!isValidElement(node)) return "";
    const props = node.props as { className?: unknown };
    return typeof props.className === "string" ? props.className : "";
  };

  const codeElement = Array.isArray(children)
    ? children.find((child) => isValidElement(child))
    : children;
  const className = classNameOf(codeElement);
  const match = /language-([\w+#.-]+)/.exec(className);
  if (match) language = match[1].toLowerCase();

  const visit = (node: ReactNode): void => {
    if (typeof node === "string" || typeof node === "number") {
      text += String(node);
      return;
    }
    if (Array.isArray(node)) {
      node.forEach(visit);
      return;
    }
    if (isValidElement(node)) {
      const props = node.props as { children?: ReactNode };
      visit(props.children);
    }
  };
  visit(children);
  return { text: text.replace(/\n$/, ""), language };
}

function CodeBlock({ children }: { children?: ReactNode }) {
  const meta = useMemo(() => extractCodeMeta(children), [children]);
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  const timer = useRef<number | null>(null);

  useEffect(
    () => () => {
      if (timer.current !== null) window.clearTimeout(timer.current);
    },
    [],
  );

  const onCopy = useCallback(async () => {
    const ok = await copyText(meta.text);
    setState(ok ? "copied" : "failed");
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setState("idle"), 1800);
  }, [meta.text]);

  const label = meta.language
    ? LANGUAGE_LABELS[meta.language] ?? meta.language.toUpperCase()
    : "Code";

  return (
    <div className="code-block">
      <div className="code-block__bar">
        <span className="code-block__lang">{label}</span>
        <button
          type="button"
          className={cx("code-block__copy", state === "copied" && "is-copied")}
          onClick={() => void onCopy()}
          aria-label={state === "copied" ? "Code copied" : "Copy code"}
        >
          {state === "copied" ? <Check size={13} /> : <Copy size={13} />}
          <span>{state === "copied" ? "Copied" : state === "failed" ? "Copy failed" : "Copy"}</span>
        </button>
      </div>
      <pre>{children}</pre>
    </div>
  );
}

export const Markdown = memo(function Markdown({
  content,
  streaming = false,
}: {
  content: string;
  streaming?: boolean;
}) {
  const openExternal = useCairn((state) => state.openExternal);

  const components = useMemo<Components>(
    () => ({
      pre: ({ children }) => <CodeBlock>{children}</CodeBlock>,
      code: ({ className, children }) => <code className={className}>{children}</code>,
      table: ({ children }) => (
        <div className="table-wrap">
          <table>{children}</table>
        </div>
      ),
      a: ({ href, children, title }) => (
        <a
          href={href}
          title={title ?? href}
          rel="noreferrer noopener"
          onClick={(event) => {
            event.preventDefault();
            if (href && /^(https?:|mailto:)/i.test(href)) {
              void openExternal(href);
            }
          }}
          onAuxClick={(event) => event.preventDefault()}
        >
          {children}
        </a>
      ),
      img: ({ alt }) => (
        <span className="md-image-note">
          <ImageOff size={14} aria-hidden="true" />
          <span>{alt || "Image"}</span>
          <span className="md-image-note__hint">remote images are blocked for privacy</span>
        </span>
      ),
    }),
    [openExternal],
  );

  return (
    <div className={cx("markdown", streaming && "is-streaming")}>
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        rehypePlugins={[[rehypeHighlight, { detect: false, ignoreMissing: true }]]}
        components={components}
      >
        {content}
      </ReactMarkdown>
    </div>
  );
});
