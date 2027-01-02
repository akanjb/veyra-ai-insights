import { describe, expect, it } from "vitest";

import { levelLimits, levelScale } from "./heat-levels";
import { TEST_THEME } from "./test-theme";

const theme = { ...TEST_THEME, seq: ["s0", "s1", "s2", "s3", "s4", "s5", "s6"] };

describe("the levels of a heatmap", () => {
  it("split the days with use by rank, so one busy day does not hide the others", () => {
    const days = [0, 0, 1, 2, 3, 4, 5, 6, 7, 1_000_000];
    expect(levelLimits(days)).toEqual([3, 6]);
    expect(levelLimits([...days, 8])).toEqual([3, 6, 8]);
  });

  it("give the strongest colour to the most use, however few values there are", () => {
    expect(levelLimits([])).toEqual([]);
    expect(levelScale(theme, [0, 5]).pieces).toEqual([
      { value: 0, color: "s0" },
      { gt: 0, color: "s6" },
    ]);
  });

  it("cover every value once", () => {
    const pieces = levelScale(theme, [1, 2, 3, 4, 5, 6, 7, 8, 9]).pieces;
    expect(pieces).toEqual([
      { value: 0, color: "s0" },
      { gt: 0, lte: 3, color: "s1" },
      { gt: 3, lte: 6, color: "s3" },
      { gt: 6, lte: 8, color: "s4" },
      { gt: 8, color: "s6" },
    ]);
  });
});
