/** The treemap as ECharts draws it: which boxes there are and what they say. */
import * as echarts from "echarts/core";
import { SVGRenderer } from "echarts/renderers";
import { describe, expect, it } from "vitest";

import { treemapOption, type RankItem } from "./ranking";
import { TEST_THEME } from "./test-theme";

echarts.use([SVGRenderer]);

const LABELS = ["storefront", "veyra", "infra", "Other (3 projects)"];
const ITEMS: RankItem[] = LABELS.map((label, i) => ({
  key: label.startsWith("Other") ? null : String(i + 1),
  label,
  value: 100 - i * 20,
  share: 0.25,
  color: `#d0602${String(i)}`,
}));

/** The treemap as SVG, without a DOM. */
function drawn(items: readonly RankItem[], width: number): string {
  const size = { width, height: 202 };
  const chart = echarts.init(null, null, { renderer: "svg", ssr: true, ...size });
  chart.setOption(treemapOption(TEST_THEME, items, String));
  const svg = chart.renderToSVGString();
  chart.dispose();
  return svg;
}

const texts = (svg: string) =>
  [...svg.matchAll(/<text[^>]*>([^<]*)<\/text>/g)].map((match) => match[1] ?? "");

describe("treemap", () => {
  it("draws every item once, in its colour and with its whole name and value", () => {
    const svg = drawn(ITEMS, 560);
    for (const { color, label, value } of ITEMS) {
      expect(svg.split(`fill="${color}"`).length - 1, label).toBe(1);
      expect(texts(svg)).toContain(label);
      expect(texts(svg)).toContain(`${String(value)} · 25%`);
    }
  });

  it("draws nothing for a canvas without room", () => {
    expect(texts(drawn(ITEMS, 1))).toEqual([]);
  });
});
