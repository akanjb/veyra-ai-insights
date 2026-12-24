/** The treemap as ECharts lays it out: which item each box is, and where it is drawn. */
import * as echarts from "echarts/core";
import { SVGRenderer } from "echarts/renderers";
import { afterEach, describe, expect, it } from "vitest";

import type { ChartOption } from "./chart";
import { treemapItem, treemapOption, type RankItem } from "./ranking";
import { TEST_THEME } from "./test-theme";

echarts.use([SVGRenderer]);

const SIZE = { width: 640, height: 280 };

const ITEMS: RankItem[] = ["storefront", "veyra", "infra", "Other (3 projects)"].map(
  (label, i) => ({
    key: label.startsWith("Other") ? null : String(i + 1),
    label,
    value: 100 - i * 20,
    share: 0.25,
    color: "#d0602a",
  }),
);

interface SeriesModel {
  layoutInfo: Record<"x" | "y" | "width" | "height", number>;
  getData: () => { count: () => number; getName: (i: number) => string };
  getDataParams: (i: number) => { dataIndex: number; name: string; data?: unknown };
}

let chart: echarts.ECharts | undefined;

/** The treemap series after layout, without a DOM. */
function seriesOf(option: ChartOption): SeriesModel {
  chart = echarts.init(null, null, { renderer: "svg", ssr: true, ...SIZE });
  chart.setOption(option);
  const model = (
    chart as unknown as { getModel: () => { getSeriesByIndex: (i: number) => SeriesModel } }
  ).getModel();
  return model.getSeriesByIndex(0);
}

afterEach(() => {
  chart?.dispose();
  chart = undefined;
});

describe("treemap", () => {
  it("resolves every box to the item it is named after", () => {
    const series = seriesOf(treemapOption(TEST_THEME, ITEMS, String));
    const boxes = Array.from({ length: series.getData().count() }, (_, i) =>
      series.getDataParams(i),
    ).filter((p) => p.name !== "");
    expect(boxes.map((p) => p.name)).toEqual(ITEMS.map((i) => i.label));
    for (const box of boxes) expect(treemapItem(box)?.label).toBe(box.name);
  });

  it("has no item for the root box ECharts adds", () => {
    const series = seriesOf(treemapOption(TEST_THEME, ITEMS, String));
    expect(treemapItem(series.getDataParams(0))).toBeUndefined();
  });

  it("fills its canvas exactly", () => {
    const { layoutInfo } = seriesOf(treemapOption(TEST_THEME, ITEMS, String));
    expect(layoutInfo).toMatchObject({ x: 0, y: 0, ...SIZE });
  });
});
