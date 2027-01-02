/** Axis options shared by the charts, so every chart's axes read the same way. */
import { fmt } from "../format";
import type { ChartTheme } from "./theme";

/** Space around a plot, in pixels. */
interface Insets {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

/** A plot area whose axis labels stay inside the given insets. */
export function labelledGrid(insets: Insets) {
  return { ...insets, outerBoundsMode: "same", outerBoundsContain: "axisLabel" };
}

const DAY_MS = 86_400_000;
const YEAR_DAYS = 366;

/** Labels for the days of one axis: "8 Nov", with the year where a day could be of two. */
export function dayLabel(dates: readonly string[], locale?: string): (date: string) => string {
  const [first = "", last = ""] = [dates[0], dates.at(-1)];
  const long = (Date.parse(last) - Date.parse(first)) / DAY_MS >= YEAR_DAYS;
  return (date) => (long ? fmt.day(date, locale) : fmt.shortDay(date, locale));
}

/** Up to this many days each have a label; longer axes name their ends and the quarters. */
const MAX_LABELS = 8;
const LABELLED = [0, 0.25, 0.5, 0.75, 1] as const;

/** The positions of an axis that have a label, evenly spread from its first to its last. */
export function labelledDays(count: number): ReadonlySet<number> {
  return new Set(
    count <= MAX_LABELS
      ? Array.from({ length: count }, (_, i) => i)
      : LABELLED.map((part) => Math.round(part * (count - 1))),
  );
}

/**
 * A category axis of local days (`YYYY-MM-DD`). Where the plot is drawn from edge to edge
 * (an area), its first and last label end with it.
 */
export function dateAxis(
  theme: ChartTheme,
  dates: readonly string[],
  { edgeToEdge = false }: { edgeToEdge?: boolean } = {},
) {
  const labelled = labelledDays(dates.length);
  return {
    type: "category",
    data: dates,
    boundaryGap: !edgeToEdge,
    axisLine: { lineStyle: { color: theme.border } },
    axisTick: { show: false },
    axisLabel: {
      color: theme.subtle,
      formatter: dayLabel(dates),
      interval: (index: number) => labelled.has(index),
      hideOverlap: true,
      ...(edgeToEdge ? { alignMinLabel: "left", alignMaxLabel: "right" } : {}),
    },
  };
}

/** The widest a name beside a bar may be, in pixels; longer names end in an ellipsis. */
const NAME_WIDTH = 160;

/**
 * A vertical axis of names (models, projects, steps). Names go beside horizontal bars, not
 * under vertical ones, so that every bar keeps its label at any width.
 */
export function nameAxis(theme: ChartTheme, names: readonly string[]) {
  return {
    type: "category",
    data: names,
    axisLine: { show: false },
    axisTick: { show: false },
    axisLabel: { color: theme.text, width: NAME_WIDTH, overflow: "truncate", interval: 0 },
  };
}

/** A category axis of ordered steps such as size ranges; labels that would touch are left out. */
export function categoryAxis(theme: ChartTheme, labels: readonly string[]) {
  return {
    type: "category",
    data: labels,
    axisLine: { lineStyle: { color: theme.border } },
    axisTick: { show: false },
    axisLabel: { color: theme.subtle, hideOverlap: true },
  };
}

/**
 * A value axis with gridlines and formatted labels. Every measure is counted in whole units
 * (tokens, requests, nano-dollars, milliseconds), so its steps are whole too: rounded
 * fractions would label two gridlines alike. Only `shares` (0–1) have steps below one.
 */
export function valueAxis(
  theme: ChartTheme,
  format: (v: number) => string,
  { shares = false }: { shares?: boolean } = {},
) {
  return {
    type: "value",
    minInterval: shares ? 0 : 1,
    // Few gridlines; shares keep enough for round steps up to the whole.
    splitNumber: shares ? 5 : 4,
    splitLine: { lineStyle: { color: theme.border } },
    axisLabel: { color: theme.subtle, formatter: (v: number) => format(v) },
  };
}

/** A 0–100% axis on the right, for shares drawn over another measure. */
export function shareAxis(theme: ChartTheme, format: (v: number) => string) {
  return {
    type: "value",
    min: 0,
    max: 1,
    position: "right",
    splitLine: { show: false },
    axisLabel: { color: theme.subtle, formatter: (v: number) => format(v) },
  };
}
