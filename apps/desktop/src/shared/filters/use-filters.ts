import { useCallback, useMemo, useSyncExternalStore } from "react";
import type { Scope } from "@veyra/contracts";

import { systemTimeZone, todayIn } from "./dates";
import {
  FILTER_KEYS,
  PAGE_KEY,
  filterState,
  toScope,
  toSearch,
  validateSearch,
  type FilterState,
  type PageMeasure,
  type SearchParams,
} from "./filters";
import { useRawSearch, useReplaceSearch } from "./url";

/**
 * Changing the filters also returns lists to their first page: a page number only means
 * something for the rows it was chosen from.
 */
const REPLACED_KEYS = [...FILTER_KEYS, PAGE_KEY];

export interface Filters {
  state: FilterState;
  scope: Scope;
  today: string;
  timeZone: string;
  /** Replaces the filter state in the URL (a new history entry, so Back restores it). */
  setState: (next: FilterState) => void;
  /** Chooses what the page shows over time. */
  setMeasure: (measure: PageMeasure) => void;
}

/** How often to look whether a new day has begun. */
const DAY_CHECK_MS = 60_000;

function onDayCheck(check: () => void): () => void {
  const timer = setInterval(check, DAY_CHECK_MS);
  return () => {
    clearInterval(timer);
  };
}

/**
 * Today's date, kept current while the page stays open. Without it a window left open
 * overnight goes on asking for periods that end yesterday, so new usage never shows.
 */
function useToday(timeZone: string): string {
  return useSyncExternalStore(
    onDayCheck,
    useCallback(() => todayIn(timeZone), [timeZone]),
  );
}

/** The global filters of the current URL, and how to change them. */
export function useFilters(): Filters {
  const key = JSON.stringify(validateSearch(useRawSearch()));
  const replace = useReplaceSearch(REPLACED_KEYS);
  const timeZone = systemTimeZone();
  const today = useToday(timeZone);
  return useMemo(() => {
    const state = filterState(JSON.parse(key) as SearchParams);
    const setState = (next: FilterState) => {
      replace(toSearch(next));
    };
    return {
      state,
      scope: toScope(state, today, timeZone),
      today,
      timeZone,
      setState,
      setMeasure: (measure: PageMeasure) => {
        setState({ ...state, measure });
      },
    };
  }, [key, today, timeZone, replace]);
}
