/** Axis options shared by the charts, so every chart's axes read the same way. */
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

/**
 * Labels for the days of one axis, in the locale's order ("12/31" or "31/12"), with the
 * year when the days span more than one.
 */
export function dayLabel(dates: readonly string[], locale?: string): (date: string) => string {
  const years = new Set(dates.map((d) => d.slice(0, 4)));
  const format = new Intl.DateTimeFormat(locale, {
    month: "2-digit",
    day: "2-digit",
    ...(years.size > 1 ? { year: "2-digit" } : {}),
    timeZone: "UTC",
  });
  return (date) => format.format(new Date(`${date}T00:00:00Z`));
}

/** A category axis of local days (`YYYY-MM-DD`). */
export function dateAxis(theme: ChartTheme, dates: readonly string[]) {
  const label = dayLabel(dates);
  return {
    type: "category",
    data: dates,
    axisLine: { lineStyle: { color: theme.border } },
    axisTick: { show: false },
    axisLabel: { color: theme.subtle, formatter: label },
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
