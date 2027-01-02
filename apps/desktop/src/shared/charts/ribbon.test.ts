import { describe, expect, it } from "vitest";

import { isRibbon, ribbonSeries, sumPerDay } from "./ribbon";
import { TEST_THEME } from "./test-theme";
import { trendOption } from "./trend";

const series = [
  { name: "A", color: "#0000ff", values: [1, null, 3] },
  { name: "B", color: "#00ff00", values: [2, 5, null] },
];
const input = { dates: ["2026-11-01", "2026-11-02", "2026-11-03"], series, format: String };

const ribbonOf = (option: ReturnType<typeof trendOption>) =>
  (option["series"] as { id?: string; data: unknown }[]).filter((s) => isRibbon(s.id));

describe("the ribbon over a stacked area", () => {
  it("follows the top of the stack", () => {
    expect(sumPerDay(series, 3)).toEqual([3, 5, 3]);
    const drawn = ribbonOf(trendOption(TEST_THEME, { ...input, kind: "area", ribbon: true }));
    expect(drawn.length).toBe(ribbonSeries(TEST_THEME, [], {}).length);
    for (const line of drawn) expect(line.data).toEqual([3, 5, 3]);
  });

  it("is not drawn over bars, over a single day or unless asked for", () => {
    expect(ribbonOf(trendOption(TEST_THEME, { ...input, kind: "bars", ribbon: true }))).toEqual([]);
    expect(ribbonOf(trendOption(TEST_THEME, { ...input, kind: "area" }))).toEqual([]);
    const day = { ...input, dates: ["2026-11-01"], kind: "area", ribbon: true } as const;
    expect(ribbonOf(trendOption(TEST_THEME, day))).toEqual([]);
  });
});
