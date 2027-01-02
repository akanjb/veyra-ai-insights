import { describe, expect, it } from "vitest";

import { TEST_THEME as theme } from "@/shared/charts/test-theme";
import { SAMPLE_OVERVIEW } from "@/shared/testing/sample-overview";

import {
  cacheHitTrend,
  projectItems,
  sessionsTrend,
  tokenFlow,
  tokenKinds,
} from "./overview-model";

const overview = SAMPLE_OVERVIEW;

describe("overview model", () => {
  it("labels projects with their paths", () => {
    expect(projectItems(overview, "tokens", theme).map((i) => [i.key, i.label])).toEqual([
      ["1", "/work/a"],
      ["2", "/work/b"],
    ]);
  });

  const day = (inputUncached: number, cacheRead: number, cacheWrite: number, output: number) => ({
    date: "2026-11-07",
    inputUncached,
    cacheRead,
    cacheWrite,
    output,
    total: inputUncached + cacheRead + cacheWrite + output,
    reasoning: null,
  });

  it("takes the cache hit ratio of the input, and only of days with input", () => {
    expect(cacheHitTrend([day(10, 80, 10, 50), day(0, 0, 0, 0)])).toEqual([0.8]);
  });

  it("adds up the period's tokens by kind", () => {
    const kinds = tokenKinds([day(1, 2, 3, 4), day(10, 20, 30, 40)]);
    expect(kinds.map((k) => k.value)).toEqual([22, 33, 11, 44]);
  });

  it("averages sessions over the days up to today", () => {
    const daily = [3, 1, 0].map((sessions, i) => ({
      date: `2026-11-0${String(i + 7)}`,
      sessions,
      activeMs: 0,
      wallMs: 0,
    }));
    const trend = sessionsTrend(daily, "2026-11-08", theme);
    expect(trend.average).toBe(2);
    expect(trend.totals).toEqual([3, 1, 0]);
  });

  it("merges the smaller models of the token flow, keeping every token", () => {
    const models = Array.from({ length: 8 }, (_, i) => ({
      key: `m${String(i)}`,
      label: `M${String(i)}`,
    }));
    const matrix = { rows: models, columns: overview.apps, values: models.map((_, i) => [i, 1]) };
    const flow = tokenFlow(matrix, overview, theme);
    expect(flow.to.map((n) => n.label)).toEqual(["M0", "M1", "M2", "M3", "M4", "Other (3 models)"]);
    expect(flow.links.reduce((sum, l) => sum + l.value, 0)).toBe(28 + 8);
    expect(flow.links.every((l) => l.value > 0)).toBe(true);
  });
});
