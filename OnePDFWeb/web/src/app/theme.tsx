import { useSyncExternalStore } from "react";

import { t } from "../i18n";
import { Icon } from "./icons";

/**
 * Light or dark, for the whole site at once: the home screen, the side
 * panels, the bar across the top and the pages of an open file. Until someone
 * chooses, it follows the system's setting; a choice is remembered in this
 * browser.
 *
 * It lives on `<html>` as `data-theme`, which the colours in styles.css are
 * keyed on. A line in index.html's head puts it there before anything is
 * drawn, so a dark screen never flashes light first; this module keeps it
 * there after. The two read the same key.
 */
export type Theme = "light" | "dark";

const KEY = "onepdf.theme";
const SYSTEM_DARK = "(prefers-color-scheme: dark)";

const listeners = new Set<() => void>();

function chosen(): Theme | null {
  try {
    const value = localStorage.getItem(KEY);
    return value === "light" || value === "dark" ? value : null;
  } catch {
    return null;
  }
}

const system = (): Theme => (matchMedia(SYSTEM_DARK).matches ? "dark" : "light");

function apply(theme: Theme) {
  document.documentElement.dataset.theme = theme;
  for (const listener of listeners) listener();
}

if (typeof window !== "undefined") {
  // Without the head's line (a page saved without it) the theme is set here.
  if (!document.documentElement.dataset.theme) apply(chosen() ?? system());
  // Nobody has chosen yet: the system turning dark at dusk turns this too.
  matchMedia(SYSTEM_DARK).addEventListener("change", () => {
    if (chosen() === null) apply(system());
  });
}

export function setTheme(theme: Theme) {
  try {
    localStorage.setItem(KEY, theme);
  } catch {
    // Kept for this visit only.
  }
  apply(theme);
}

const current = (): Theme => (document.documentElement.dataset.theme === "dark" ? "dark" : "light");

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/**
 * The theme on screen. A published page is drawn before any visitor's
 * setting is known, so it starts light and turns dark straight after, rather
 * than disagreeing with the HTML it was published as.
 */
export function useTheme(): Theme {
  return useSyncExternalStore(subscribe, current, () => "light");
}

export function ThemeToggle() {
  const dark = useTheme() === "dark";
  return (
    <button
      type="button"
      className="btn btn-icon btn-secondary theme-toggle"
      aria-label={t("Dark mode")}
      aria-pressed={dark}
      title={dark ? t("Light mode") : t("Dark mode")}
      onClick={() => setTheme(dark ? "light" : "dark")}
    >
      <Icon name={dark ? "sun" : "moon"} />
    </button>
  );
}
