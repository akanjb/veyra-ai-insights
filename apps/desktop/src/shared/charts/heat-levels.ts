/** How strong a cell of a heatmap is: nothing, then four levels from little to much use. */
import type { ChartTheme } from "./theme";

/**
 * The share of the cells with use that stay at or below each level but the last. By rank,
 * not by size: one very busy day would leave every other day looking empty.
 */
const LEVEL_SHARES = [0.33, 0.63, 0.88] as const;
/** The steps of the ramp the levels take, from none to the strongest. */
const RAMP_STEPS = [0, 1, 3, 4, 6] as const;

/** The largest value of each level but the last. */
export function levelLimits(values: readonly number[]): number[] {
  const used = values.filter((v) => v > 0).sort((a, b) => a - b);
  const limits = LEVEL_SHARES.map((share) => used[Math.ceil(share * used.length) - 1] ?? 0);
  return [...new Set(limits)].filter((limit) => limit > 0 && limit < (used.at(-1) ?? 0));
}

/** The colours of the levels, none first. */
export function levelColors(theme: ChartTheme): string[] {
  return RAMP_STEPS.map((step) => theme.seq[step] ?? theme.accent);
}

/** Colours the cells of a heatmap by level; the strongest level always takes the strongest colour. */
export function levelScale(theme: ChartTheme, values: readonly number[]) {
  const [none = theme.surface, ...colors] = levelColors(theme);
  const limits = levelLimits(values);
  const used = colors.slice(-(limits.length + 1));
  return {
    show: false,
    type: "piecewise",
    pieces: [
      { value: 0, color: none },
      ...used.map((color, i) => ({
        gt: limits[i - 1] ?? 0,
        ...(limits[i] === undefined ? {} : { lte: limits[i] }),
        color,
      })),
    ],
  };
}
