/**
 * Chart theme read from the design tokens at runtime, so charts follow light and dark
 * themes with no second palette (docs/planning/03-ux.md §5.1).
 */
import { useCallback, useSyncExternalStore } from "react";

import { useChartSurface, type ChartCardStyle } from "../ui";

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
  /** The logo's gradient, violet to teal. */
  brand: string[];
}

/** The styles that apply on a surface; those of a chart card are read from a passing one. */
function onSurface<T>(surface: ChartCardStyle | null, read: (style: CSSStyleDeclaration) => T): T {
  if (surface === null) return read(getComputedStyle(document.documentElement));
  const card = document.createElement("div");
  card.dataset["chartCard"] = surface;
  document.body.append(card);
  try {
    return read(getComputedStyle(card));
  } finally {
    card.remove();
  }
}

/** A token's value; colours as `#rrggbb`, which a build shortens where it can (`#fff`). */
export function tokenValue(value: string): string {
  const text = value.trim();
  return /^#[\da-f]{3}$/i.test(text) ? text.replace(/[\da-f]/gi, "$&$&") : text;
}

function themeOf(style: CSSStyleDeclaration): ChartTheme {
  const v = (name: string) => tokenValue(style.getPropertyValue(`--${name}`));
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
    brand: Array.from({ length: 4 }, (_, i) => v(`brand-${String(i + 1)}`)),
  };
}

/** The themes read so far, by theme and surface. */
const themes = new Map<string, ChartTheme>();

function snapshot(surface: ChartCardStyle | null): ChartTheme {
  const key = `${document.documentElement.dataset["theme"] ?? ""}/${surface ?? ""}`;
  const known = themes.get(key);
  if (known !== undefined) return known;
  const theme = onSurface(surface, themeOf);
  themes.set(key, theme);
  return theme;
}

function subscribe(onChange: () => void): () => void {
  const observer = new MutationObserver(onChange);
  observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  return () => {
    observer.disconnect();
  };
}

/** The chart theme of the surface a chart is on; components re-render when it changes. */
export function useChartTheme(): ChartTheme {
  const surface = useChartSurface();
  return useSyncExternalStore(
    subscribe,
    useCallback(() => snapshot(surface), [surface]),
  );
}
