import { useSyncExternalStore } from "react";

/** A choice between named values, remembered on this device (a convenience, not data). */
export interface Preference<T extends string> {
  get: () => T;
  set: (next: T) => void;
  /** The current value; re-renders when any control changes it. */
  use: () => T;
}

function stored(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

export function createPreference<T extends string>(
  key: string,
  values: readonly T[],
  fallback: T,
): Preference<T> {
  const listeners = new Set<() => void>();
  const remembered = stored(key);
  let current = values.find((value) => value === remembered) ?? fallback;
  const get = () => current;
  const subscribe = (listener: () => void) => {
    listeners.add(listener);
    return () => listeners.delete(listener);
  };
  return {
    get,
    set: (next) => {
      current = next;
      try {
        localStorage.setItem(key, next);
      } catch {
        // Storage may be unavailable; the choice still applies for this session.
      }
      for (const listener of listeners) listener();
    },
    use: () => useSyncExternalStore(subscribe, get),
  };
}
