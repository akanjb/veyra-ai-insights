/**
 * Light, dark or system appearance: one store shared by every control that changes it,
 * remembered per device (a convenience, not data).
 */
import { useSyncExternalStore } from "react";

export type ThemePreference = "light" | "dark" | "system";
export type ResolvedTheme = Exclude<ThemePreference, "system">;

const CYCLE: readonly ThemePreference[] = ["system", "light", "dark"];

const KEY = "veyra.theme";
const DARK_QUERY = "(prefers-color-scheme: dark)";

function stored(): ThemePreference {
  try {
    const value = localStorage.getItem(KEY);
    return value === "light" || value === "dark" ? value : "system";
  } catch {
    return "system";
  }
}

let preference: ThemePreference = "system";
const listeners = new Set<() => void>();

/** The theme on screen: the preference, or the OS setting for "system". */
function resolved(): ResolvedTheme {
  if (preference !== "system") return preference;
  return matchMedia(DARK_QUERY).matches ? "dark" : "light";
}

/** Sets `data-theme` on the root element and tells every control. */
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
  preference = stored();
  apply();
  matchMedia(DARK_QUERY).addEventListener("change", () => {
    if (preference === "system") apply();
  });
}

export function setTheme(next: ThemePreference): void {
  preference = next;
  try {
    localStorage.setItem(KEY, next);
  } catch {
    // Storage may be unavailable; the choice still applies for this session.
  }
  apply();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** The current preference; re-renders when any control changes it. */
export function useTheme(): [ThemePreference, (next: ThemePreference) => void] {
  return [useSyncExternalStore(subscribe, () => preference), setTheme];
}

/** The theme on screen; also re-renders when "system" follows an OS change. */
export function useResolvedTheme(): ResolvedTheme {
  return useSyncExternalStore(subscribe, resolved);
}
