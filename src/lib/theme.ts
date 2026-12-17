import type { ThemePreference } from "../types";

const STORAGE_KEY = "cairn.theme";
const DARK_QUERY = "(prefers-color-scheme: dark)";

export function resolveTheme(preference: ThemePreference): "light" | "dark" {
  if (preference === "light" || preference === "dark") return preference;
  if (typeof window === "undefined" || !window.matchMedia) return "dark";
  return window.matchMedia(DARK_QUERY).matches ? "dark" : "light";
}

/** Apply the theme to the document and cache the preference for the pre-paint script. */
export function applyTheme(preference: ThemePreference): void {
  const root = document.documentElement;
  root.dataset.theme = resolveTheme(preference);
  root.dataset.themePreference = preference;
  try {
    window.localStorage.setItem(STORAGE_KEY, preference);
  } catch {
    // Storage can be unavailable in locked-down webviews; the theme still applies.
  }
}

/** Re-resolve when the OS scheme changes while the preference is "system". */
export function watchSystemTheme(getPreference: () => ThemePreference): () => void {
  if (!window.matchMedia) return () => undefined;
  const media = window.matchMedia(DARK_QUERY);
  const onChange = () => {
    if (getPreference() === "system") applyTheme("system");
  };
  media.addEventListener("change", onChange);
  return () => media.removeEventListener("change", onChange);
}
