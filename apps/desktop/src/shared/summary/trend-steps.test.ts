import { describe, expect, it } from "vitest";

import { addDays } from "../filters";
import type { Trend } from "./summary-model";
import { inSteps } from "./trend-steps";

function daily(count: number, value: (day: number) => number | null = () => 1): Trend {
  const values = Array.from({ length: count }, (_, day) => value(day));
  return {
    dates: values.map((_, day) => addDays("2026-01-03", day)),
    series: [{ name: "App", color: "#0000ff", values }],
    totals: values,
    average: 2,
  };
}

const sum = (values: readonly (number | null)[]) =>
  values.reduce<number>((total, v) => total + (v ?? 0), 0);

describe("the steps of a trend", () => {
  it("are days up to a quarter", () => {
    const trend = daily(92);
    expect(inSteps(trend)).toEqual({ ...trend, step: "day" });
  });

  it.each([121, 365, 366, 800])("are whole weeks over %i days, with nothing left out", (count) => {
    const { step, dates, ends = [], series, totals, average } = inSteps(daily(count));
    expect(step).toBe("week");
    expect(sum(totals)).toBe(count);
    expect(sum(series[0]?.values ?? [])).toBe(count);
    expect(totals.slice(1).every((v) => v === 7)).toBe(true);
    expect(totals[0]).toBeGreaterThanOrEqual(4);
    expect(totals[0]).toBeLessThanOrEqual(10);
    expect(average).toBe(14);
    expect(dates[0]).toBe("2026-01-03");
    expect(ends.at(-1)).toBe(addDays("2026-01-03", count - 1));
    for (const [i, end] of ends.slice(0, -1).entries()) expect(addDays(end, 1)).toBe(dates[i + 1]);
  });

  it("leave a week empty only if none of its days is known", () => {
    // The last week has no known day, the one before it has one.
    const { totals } = inSteps(daily(365, (day) => (day >= 353 ? null : 1)));
    expect(totals.slice(-2)).toEqual([2, null]);
  });
});
