/**
 * Light, dark or system appearance: one store shared by every control that changes it,
 * remembered per device (a convenience, not data).
 */
import { useSyncExternalStore } from "react";

import { createPreference } from "@/shared/preference";

export type ThemePreference = "light" | "dark" | "system";
export type ResolvedTheme = Exclude<ThemePreference, "system">;

const CYCLE: readonly ThemePreference[] = ["system", "light", "dark"];

const preference = createPreference("veyra.theme", CYCLE, "system");
const DARK_QUERY = "(prefers-color-scheme: dark)";

const listeners = new Set<() => void>();

/** The theme on screen: the preference, or the OS setting for "system". */
function resolved(): ResolvedTheme {
  const chosen = preference.get();
  if (chosen !== "system") return chosen;
  return matchMedia(DARK_QUERY).matches ? "dark" : "light";
}

/** Sets `data-theme` on the root element and tells what follows the theme on screen. */
function apply(): void {
  document.documentElement.dataset["theme"] = resolved();
  for (const listener of listeners) listener();
}

/** The preference after `current` when one button steps through them all. */
export function nextTheme(current: ThemePreference): ThemePreference {
  return CYCLE[(CYCLE.indexOf(current) + 1) % CYCLE.length] ?? "system";
}

/** Applies the remembered theme before the first render and follows OS changes. */
export function initTheme(): void {
  apply();
  matchMedia(DARK_QUERY).addEventListener("change", () => {
    if (preference.get() === "system") apply();
  });
}

export function setTheme(next: ThemePreference): void {
  preference.set(next);
  apply();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** The current preference; re-renders when any control changes it. */
export function useTheme(): [ThemePreference, (next: ThemePreference) => void] {
  return [preference.use(), setTheme];
}

/** The theme on screen; also re-renders when "system" follows an OS change. */
export function useResolvedTheme(): ResolvedTheme {
  return useSyncExternalStore(subscribe, resolved);
}
