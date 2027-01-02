/** Axis labels as ECharts draws them, and the wording of day labels. */
import * as echarts from "echarts/core";
import { SVGRenderer } from "echarts/renderers";
import { describe, expect, it } from "vitest";

import { fmt } from "../format";
import { dayLabel } from "./axes";
import type { ChartOption } from "./chart";
import { groupedOption } from "./grouped";
import { histogramOption } from "./histogram";
import { TEST_THEME as theme } from "./test-theme";
import { trendOption } from "./trend";
import { waterfallOption, type WaterfallBar } from "./waterfall";

echarts.use([SVGRenderer]);

const PROJECTS = ["storefront", "veyra", "infra", "a-project-with-a-very-long-name-indeed", "docs"];

/** Every text a chart draws at the given width. */
function texts(option: ChartOption, width: number): string[] {
  const chart = echarts.init(null, null, { renderer: "svg", ssr: true, width, height: 280 });
  chart.setOption(option);
  const svg = chart.renderToSVGString();
  chart.dispose();
  return [...svg.matchAll(/<text[^>]*>([^<]*)<\/text>/g)].map((m) => m[1] ?? "");
}

describe("the average line of a daily trend", () => {
  const drawn = (dates: string[], average: number | null) => {
    const series = [{ name: "App", color: "#0000ff", values: dates.map(() => 10) }];
    return texts(
      trendOption(theme, dates, series, String, undefined, "shared", average, undefined),
      600,
    );
  };

  it("is drawn over one day and over many, and only when there is an average", () => {
    for (const dates of [["2026-11-01"], ["2026-11-01", "2026-11-02", "2026-11-03"]]) {
      expect(drawn(dates, 10)).toContain("Average");
      expect(drawn(dates, null)).not.toContain("Average");
    }
  });
});

describe("a value axis", () => {
  const repeated = (labels: string[]) => labels.filter((l, i) => labels.indexOf(l) !== i);

  it.each([0, 1, 2, 3, 7, 4200])("labels each step of %i counted once", (count) => {
    const bins = [
      { lower: 0, upper: 1, count: 0, share: 0 },
      { lower: 1, upper: 2, count, share: 1 },
    ];
    const size = (bound: number) => `size ${String(bound)}`;
    const histogram = texts(histogramOption(theme, bins, "Sessions", size, ""), 600);
    const trend = texts(
      trendOption(
        theme,
        ["2026-11-01"],
        [{ name: "App", color: "#0000ff", values: [count] }],
        fmt.compact,
        undefined,
        "shared",
        null,
        undefined,
      ),
      600,
    );
    expect(histogram).toContain("0");
    expect(repeated(histogram)).toEqual([]);
    expect(repeated(trend)).toEqual([]);
  });

  it("keeps the steps below one for shares", () => {
    const series = [{ name: "Anthropic", color: "#0000ff", values: [1] }];
    const shares = texts(
      trendOption(
        theme,
        ["2026-11-01"],
        series,
        fmt.percent,
        undefined,
        "shared",
        null,
        undefined,
        true,
      ),
      600,
    );
    expect(shares).toContain("60%");
  });
});

describe("names beside bars", () => {
  const bars: WaterfallBar[] = [
    { label: "Previous period", value: 100, kind: "total", color: "#777777" },
    ...PROJECTS.map((label) => ({ label, value: 10, kind: "change" as const, color: "#0000ff" })),
    { label: "This period", value: 150, kind: "total", color: "#777777" },
  ];

  it.each([360, 480, 1200])("label every step of a waterfall at %i pixels", (width) => {
    const drawn = texts(waterfallOption(theme, bars, String, String), width);
    for (const { label } of bars) {
      const start = label.slice(0, 12);
      expect(drawn.some((t) => t.startsWith(start))).toBe(true);
    }
  });

  it.each([360, 1200])("label every group at %i pixels", (width) => {
    const series = [{ name: "Reads", color: "#0000ff", values: PROJECTS.map(() => 5) }];
    const drawn = texts(
      groupedOption(theme, { kind: "names", names: PROJECTS }, series, String),
      width,
    );
    for (const name of PROJECTS) {
      expect(drawn.some((t) => t.startsWith(name.slice(0, 12)))).toBe(true);
    }
  });
});

describe("day labels", () => {
  it("leave the year out within one year, and follow the locale's order", () => {
    const dates = ["2026-11-08", "2026-12-31"];
    expect(dayLabel(dates, "en-US")("2026-11-08")).toBe("11/08");
    expect(dayLabel(dates, "en-GB")("2026-11-08")).toBe("08/11");
  });

  it("include the year when the days cross one", () => {
    const label = dayLabel(["2026-12-31", "2027-01-01"], "en-US");
    expect(["2026-12-31", "2027-01-01"].map(label)).toEqual(["12/31/26", "01/01/27"]);
  });
});
