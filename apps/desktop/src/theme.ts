import { useSyncExternalStore } from "react";

export const THEMES = ["system", "light", "dark"] as const;
export type Theme = (typeof THEMES)[number];
export const THEME_TEXT: Record<Theme, string> = { system: "System", light: "Light", dark: "Dark" };

const KEY = "sentinel-theme";
const listeners = new Set<() => void>();

// Storage can be blocked or hold anything, so every other value reads as "system".
const read = (): Theme => {
  try {
    return THEMES.find((theme) => theme === localStorage.getItem(KEY)) ?? "system";
  } catch {
    return "system";
  }
};

let current: Theme = read();

/** styles.css follows the computer's setting unless data-theme names one. */
function apply(): void {
  if (current === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = current;
}

export function setTheme(theme: Theme): void {
  current = theme;
  apply();
  try {
    localStorage.setItem(KEY, theme);
  } catch {
    // The choice still applies until the window closes.
  }
  listeners.forEach((listener) => listener());
}

const subscribe = (listener: () => void): (() => void) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};

export const useTheme = (): Theme => useSyncExternalStore(subscribe, () => current);

apply();
