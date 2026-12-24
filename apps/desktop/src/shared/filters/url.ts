/**
 * Reading and replacing URL search params. Each consumer owns a set of keys (the global
 * filters, a page's sort and paging) and replaces only those, keeping everyone else's.
 */
import { useCallback } from "react";
import { useNavigate, useSearch } from "@tanstack/react-router";

/** The current search params, unvalidated: each consumer validates its own keys. */
export function useRawSearch(): Record<string, unknown> {
  const search: Record<string, unknown> = useSearch({ strict: false });
  return search;
}

/**
 * `previous` with the `owned` keys replaced by `next`. An owned key that `next` leaves out
 * is present as `undefined`, not missing: the router keeps the old value of a missing
 * filter key (`retainSearchParams`), so only an explicit `undefined` clears it. Undefined
 * values never reach the URL.
 */
export function replaceKeys(
  previous: Record<string, unknown>,
  owned: readonly string[],
  next: object,
): Record<string, unknown> {
  const cleared = Object.fromEntries(owned.map((key) => [key, undefined]));
  return { ...previous, ...cleared, ...next };
}

/**
 * A setter that replaces the `owned` keys with `next` on the current page (a new history
 * entry, so Back restores the previous state). `owned` must be a stable constant.
 */
export function useReplaceSearch(owned: readonly string[]): (next: object) => void {
  const navigate = useNavigate();
  return useCallback(
    (next: object) => {
      void navigate({
        to: ".",
        search: (previous: Record<string, unknown>) => replaceKeys(previous, owned, next),
      } as never);
    },
    [navigate, owned],
  );
}
