/** How a long period is drawn: by week, since a year of single days is only noise. */
import type { Trend } from "./summary-model";

/** The most days that are drawn one by one. */
const MAX_DAYS = 120;
const WEEK = 7;

export interface SteppedTrend extends Trend {
  step: "day" | "week";
  /** The last day of each step; `undefined` where a step is one day. */
  ends?: readonly string[];
}

/** What is known of some days, added up; `null` where nothing is. */
function known(values: readonly (number | null)[]): number | null {
  const numbers = values.filter((v) => v !== null);
  return numbers.length === 0 ? null : numbers.reduce((total, v) => total + v, 0);
}

/**
 * The trend by day, or by week for a long period. Weeks are counted back from the last day;
 * the first one takes the days that are left (4 to 10), so that it is not a dip of a day.
 */
export function inSteps(trend: Trend): SteppedTrend {
  const { dates, series, totals, average } = trend;
  const count = dates.length;
  if (count <= MAX_DAYS) return { ...trend, step: "day" };
  const weeks = Math.round(count / WEEK);
  const starts = Array.from({ length: weeks }, (_, i) =>
    i === 0 ? 0 : count - (weeks - i) * WEEK,
  );
  const perWeek = (values: readonly (number | null)[]) =>
    starts.map((start, i) => known(values.slice(start, starts[i + 1])));
  return {
    step: "week",
    dates: starts.map((start) => dates[start] ?? ""),
    ends: starts.map((_, i) => dates[(starts[i + 1] ?? count) - 1] ?? ""),
    series: series.map((s) => ({ ...s, values: perWeek(s.values) })),
    totals: perWeek(totals),
    average: average === null ? null : average * WEEK,
  };
}
