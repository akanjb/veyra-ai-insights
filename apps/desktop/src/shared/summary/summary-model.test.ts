import { describe, expect, it } from "vitest";

import { TEST_THEME as theme } from "../charts/test-theme";
import { SAMPLE_OVERVIEW } from "../testing/sample-overview";

import { dailyTotals, hasUsage, modelItems, trendInput } from "./summary-model";

const overview = SAMPLE_OVERVIEW;

describe("usage summary model", () => {
  it("detects usage", () => {
    expect(hasUsage(overview)).toBe(true);
    expect(hasUsage({ ...overview, daily: overview.daily.slice(1) })).toBe(false);
  });

  it("builds one trend series per application for the measure", () => {
    const { dates, series, totals } = trendInput(overview, "cost", theme);
    expect(totals).toEqual([50, 0]);
    expect(dates).toEqual(["2026-11-07", "2026-11-08"]);
    expect(series.map((s) => [s.name, s.values])).toEqual([
      ["Claude Code", [10, 0]],
      ["Codex CLI", [40, 0]],
    ]);
    expect(dailyTotals(overview, "requests")).toEqual([3, 0]);
  });

  it("takes hidden applications out of the totals and the average", () => {
    const trend = trendInput(overview, "cost", theme, new Set(["codex"]));
    expect(trend.series.map((s) => s.name)).toEqual(["Claude Code"]);
    expect(trend.apps.map((app) => [app.key, app.shown])).toEqual([
      ["claude-code", true],
      ["codex", false],
    ]);
    expect(trend.totals).toEqual([10, 0]);
    // 10 of the 50 in total, so a fifth of the average of 25.
    expect(trend.average).toBe(5);
  });

  it("keeps the core's order and shares, with the selected measure's values", () => {
    const items = modelItems(overview, "cost", theme);
    expect(items.map((i) => [i.key, i.value, i.share])).toEqual(
      overview.models.map((r) => [r.key, r.measures.costNanoUsd, r.share]),
    );
    expect(items.at(-1)?.label).toBe("Other (3 models)");
    expect(items[0]?.color).toBe("#d0602a");
    expect(items[1]?.color).not.toBe("#d0602a");
  });

  it("leaves a cost that is not known empty instead of zero", () => {
    const [first] = overview.models;
    if (first === undefined) throw new Error("the sample has models");
    const unpriced = { ...first, measures: { ...first.measures, costNanoUsd: null } };
    const items = modelItems({ ...overview, models: [unpriced] }, "cost", theme);
    expect(items[0]?.value).toBeNull();
  });
});
