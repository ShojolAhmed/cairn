import type { ButtonHTMLAttributes, ReactNode } from "react";
import { LoaderCircle } from "lucide-react";
import { cx } from "../lib/format";
import { providerMonogram, providerTone } from "../lib/providers";
import type { ProviderConfig, ProviderFormat } from "../types";

export function Spinner({ size = 16, className }: { size?: number; className?: string }) {
  return <LoaderCircle size={size} className={cx("spin", className)} aria-hidden="true" />;
}

export function Kbd({ children }: { children: ReactNode }) {
  return <kbd className="kbd">{children}</kbd>;
}

interface SegmentedProps<T extends string> {
  label: string;
  disabled?: boolean;
  value: T;
  options: Array<{ value: T; label: string }>;
  onChange: (value: T) => void;
}

export function Segmented<T extends string>({
  label,
  value,
  options,
  onChange,
  disabled,
}: SegmentedProps<T>) {
  return (
    <div className="segmented" role="radiogroup" aria-label={label}>
      {options.map((option) => {
        const active = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            role="radio"
            disabled={disabled}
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

interface SwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  label: string;
  id?: string;
}

export function Switch({ checked, onChange, disabled, label, id }: SwitchProps) {
  return (
    <button
      id={id}
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      className={cx("switch", checked && "is-on")}
      onClick={() => onChange(!checked)}
    >
      <span className="switch__thumb" />
    </button>
  );
}

interface ProviderMarkProps {
  provider?: Pick<ProviderConfig, "id" | "name" | "builtin" | "format"> | null;
  fallbackName?: string;
  format?: ProviderFormat;
  size?: "xs" | "sm" | "md" | "lg";
  className?: string;
}

export function ProviderMark({
  provider,
  fallbackName = "AI",
  format,
  size = "md",
  className,
}: ProviderMarkProps) {
  const name = provider?.name ?? fallbackName;
  const toneSource = provider
    ? provider
    : { id: fallbackName.toLowerCase(), builtin: false, format: format ?? ("openai_chat" as ProviderFormat) };
  const tone = providerTone(toneSource);
  return (
    <span
      className={cx("provider-mark", `provider-mark--${size}`, `tone-${tone}`, className)}
      aria-hidden="true"
    >
      {providerMonogram(name)}
    </span>
  );
}

interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  label: string;
  children: ReactNode;
  size?: "sm" | "md";
  tone?: "default" | "ghost" | "danger";
}

export function IconButton({
  label,
  children,
  className,
  size = "md",
  tone = "ghost",
  ...rest
}: IconButtonProps) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      className={cx("icon-btn", `icon-btn--${size}`, `icon-btn--${tone}`, className)}
      {...rest}
    >
      {children}
    </button>
  );
}
