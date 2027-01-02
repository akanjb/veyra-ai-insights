/** The single ECharts host: tree-shaken runtime, canvas rendering, resize and dispose. */
import { useEffect, useRef, type RefObject } from "react";
import {
  BarChart,
  CustomChart,
  HeatmapChart,
  LineChart,
  PieChart,
  SankeyChart,
  ScatterChart,
} from "echarts/charts";
import {
  CalendarComponent,
  GridComponent,
  LegendComponent,
  MarkLineComponent,
  TooltipComponent,
  VisualMapComponent,
} from "echarts/components";
import * as echarts from "echarts/core";
import { CanvasRenderer } from "echarts/renderers";

import type { ChartTheme } from "./theme";

echarts.use([
  BarChart,
  CustomChart,
  HeatmapChart,
  LineChart,
  PieChart,
  SankeyChart,
  ScatterChart,
  CalendarComponent,
  GridComponent,
  LegendComponent,
  MarkLineComponent,
  TooltipComponent,
  VisualMapComponent,
  CanvasRenderer,
]);

export type ChartOption = echarts.EChartsCoreOption;

/** Parameters ECharts passes to click handlers (the fields Veyra uses). */
export interface ChartClick {
  name?: string;
  dataIndex?: number;
  value?: unknown;
  data?: unknown;
}

/** The width of a text drawn in a chart, in pixels. */
export function textWidth(text: string, font: string): number {
  return echarts.format.getTextRect(text, font).width;
}

/** Tooltip styling from the tokens; every chart spreads this, then adds its formatter. */
export function tooltipStyle(theme: ChartTheme) {
  return {
    backgroundColor: theme.raised,
    borderColor: theme.border,
    borderWidth: 1,
    padding: [8, 10],
    textStyle: { color: theme.text, fontSize: 12, fontFamily: theme.font },
    confine: true,
  };
}

/** Legends sit at the top left and toggle series on click (§5.2). */
export function legendStyle(theme: ChartTheme, icon: "roundRect" | "circle") {
  const size = icon === "circle" ? 8 : 10;
  return {
    top: 0,
    left: 0,
    icon,
    itemWidth: size,
    itemHeight: size,
    textStyle: { color: theme.muted },
  };
}

/** Shared option defaults: no animation on data load, token-based text and tooltips. */
export function baseOption(theme: ChartTheme): ChartOption {
  return {
    animation: false,
    textStyle: { fontFamily: theme.font, color: theme.muted, fontSize: 12 },
    tooltip: tooltipStyle(theme),
  };
}

interface ChartEvents {
  /** A click on a mark. */
  onClick?: ((params: ChartClick) => void) | undefined;
  /** A click anywhere above a step of the horizontal axis, such as a day. */
  onSelectIndex?: ((index: number) => void) | undefined;
  /** The mark under the pointer, `null` once it leaves. */
  onHover?: ((index: number | null) => void) | undefined;
}

interface ChartProps extends ChartEvents {
  option: ChartOption;
  /** A one-sentence summary for assistive technology (the table twin has the values). */
  label: string;
  height?: number;
  /** The mark to emphasise, for a legend outside the drawing. */
  highlighted?: number | null;
}

/** The step of the horizontal axis at a point of the plot, if the point is in it. */
function indexAt(chart: echarts.ECharts, x: number, y: number): number | null {
  if (!chart.containPixel("grid", [x, y])) return null;
  const index = chart.convertFromPixel({ xAxisIndex: 0 }, x);
  return Number.isFinite(index) ? Math.round(index) : null;
}

/** Passes the chart's events on to the handlers of the latest render. */
function listen(chart: echarts.ECharts, events: RefObject<ChartEvents>) {
  chart.on("click", (params: unknown) => {
    events.current.onClick?.(params as ChartClick);
  });
  chart.on("mouseover", (params: unknown) => {
    events.current.onHover?.((params as ChartClick).dataIndex ?? null);
  });
  chart.on("mouseout", () => {
    events.current.onHover?.(null);
  });
  const surface = chart.getZr();
  surface.on("click", ({ offsetX, offsetY }) => {
    const select = events.current.onSelectIndex;
    const index = select === undefined ? null : indexAt(chart, offsetX, offsetY);
    if (index !== null) select?.(index);
  });
  surface.on("mousemove", ({ offsetX, offsetY }) => {
    if (events.current.onSelectIndex !== undefined && indexAt(chart, offsetX, offsetY) !== null)
      surface.setCursorStyle("pointer");
  });
}

/** Emphasises one mark; again after the chart is redrawn, which forgets it. */
function useHighlight(
  instance: RefObject<echarts.ECharts | null>,
  option: ChartOption,
  highlighted: number | null,
) {
  useEffect(() => {
    instance.current?.dispatchAction({ type: "downplay", seriesIndex: 0 });
    if (highlighted === null) return;
    instance.current?.dispatchAction({
      type: "highlight",
      seriesIndex: 0,
      dataIndex: highlighted,
    });
  }, [instance, option, highlighted]);
}

export function Chart({
  option,
  label,
  height = 260,
  highlighted = null,
  onClick,
  onSelectIndex,
  onHover,
}: ChartProps) {
  const host = useRef<HTMLDivElement>(null);
  const instance = useRef<echarts.ECharts | null>(null);
  const events = useRef<ChartEvents>({});
  // Series the user switched off in the legend stay off when the chart is redrawn.
  const hidden = useRef(new Set<string>());

  useEffect(() => {
    events.current = { onClick, onSelectIndex, onHover };
  }, [onClick, onSelectIndex, onHover]);

  useEffect(() => {
    const element = host.current;
    if (element === null) return undefined;
    const chart = echarts.init(element, undefined, { renderer: "canvas" });
    instance.current = chart;
    listen(chart, events);
    chart.on("legendselectchanged", (params: unknown) => {
      const { selected } = params as { selected: Record<string, boolean> };
      hidden.current = new Set(Object.keys(selected).filter((name) => selected[name] === false));
    });
    const observer = new ResizeObserver(() => {
      chart.resize();
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
      // A long drawing continues over several frames. Drawing the empty chart ends it, so no
      // frame is left to run on the disposed one.
      chart.clear();
      chart.getZr().flush();
      chart.dispose();
      instance.current = null;
    };
  }, []);

  useEffect(() => {
    const chart = instance.current;
    if (chart === null) return;
    chart.setOption(option, { notMerge: true });
    for (const name of hidden.current) chart.dispatchAction({ type: "legendUnSelect", name });
  }, [option]);

  useHighlight(instance, option, highlighted);

  // The drawing keeps its last width, so it must not hold its card open when that shrinks.
  return (
    <div
      ref={host}
      role="img"
      aria-label={label}
      className="w-full contain-inline-size"
      style={{ height }}
    />
  );
}
