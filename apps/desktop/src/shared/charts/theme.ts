/**
 * Chart theme read from the design tokens at runtime, so charts follow light and dark
 * themes with no second palette (docs/planning/03-ux.md §5.1).
 */
import { useSyncExternalStore } from "react";

export interface ChartTheme {
  text: string;
  muted: string;
  subtle: string;
  border: string;
  surface: string;
  raised: string;
  accent: string;
  /** Semantic state colours, only for states such as budget thresholds (§5). */
  warning: string;
  danger: string;
  font: string;
  data: string[];
  /** "Other" and unknown groups. */
  other: string;
  seq: string[];
}

function read(): ChartTheme {
  const style = getComputedStyle(document.documentElement);
  const v = (name: string) => style.getPropertyValue(`--${name}`).trim();
  return {
    text: v("text"),
    muted: v("text-muted"),
    subtle: v("text-subtle"),
    border: v("border"),
    surface: v("surface"),
    raised: v("surface-raised"),
    accent: v("accent"),
    warning: v("warning"),
    danger: v("danger"),
    font: v("font-sans") || "system-ui",
    data: Array.from({ length: 10 }, (_, i) => v(`data-${String(i + 1)}`)),
    other: v("data-other"),
    seq: Array.from({ length: 7 }, (_, i) => v(`seq-${String(i)}`)),
  };
}

let cached: ChartTheme | null = null;
let themeAttribute: string | undefined;

function snapshot(): ChartTheme {
  const current = document.documentElement.dataset["theme"];
  if (cached === null || current !== themeAttribute) {
    themeAttribute = current;
    cached = read();
  }
  return cached;
}

function subscribe(onChange: () => void): () => void {
  const observer = new MutationObserver(onChange);
  observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  return () => {
    observer.disconnect();
  };
}

/** The current chart theme; components re-render when the theme changes. */
export function useChartTheme(): ChartTheme {
  return useSyncExternalStore(subscribe, snapshot);
}
