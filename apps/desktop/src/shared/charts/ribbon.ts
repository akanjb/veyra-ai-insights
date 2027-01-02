/** The logo's ribbon as the upper edge of a stacked area (docs/planning/03-ux.md §5.2). */
import type { ChartTheme } from "./theme";

const ID = "ribbon";

/** Whether a series only draws the ribbon, so that it has no values of its own to show. */
export const isRibbon = (seriesId: string | undefined) => seriesId?.startsWith(ID) === true;

/** The height of each day's stack; a value that is not known adds nothing to it. */
export function sumPerDay(
  series: readonly { values: readonly (number | null)[] }[],
  days: number,
): number[] {
  return Array.from({ length: days }, (_, i) =>
    series.reduce((sum, s) => sum + (s.values[i] ?? 0), 0),
  );
}

/** The ribbon from back to front: its glow, as ever narrower and stronger lines, then itself. */
const STROKES = [
  { width: 16, opacity: 0.06 },
  { width: 11, opacity: 0.1 },
  { width: 7, opacity: 0.16 },
  { width: 3.5, opacity: 1 },
] as const;

/** Where the colours of the logo's gradient sit along the ribbon. */
const STOPS = [0, 0.55, 0.8, 1] as const;

/** The ribbon over the days' totals, as curved as the area below it. */
export function ribbonSeries(theme: ChartTheme, totals: readonly number[], curve: object) {
  const color = {
    type: "linear",
    x: 0,
    y: 0,
    x2: 1,
    y2: 0,
    colorStops: STOPS.map((offset, i) => ({ offset, color: theme.brand[i] ?? theme.accent })),
  };
  return STROKES.map(({ width, opacity }, i) => ({
    id: `${ID}-${String(i)}`,
    type: "line",
    data: totals,
    ...curve,
    symbol: "none",
    silent: true,
    z: 3,
    lineStyle: { width, opacity, color, cap: "round", join: "round" },
  }));
}
