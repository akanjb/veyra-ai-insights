import { useMemo } from "react";

import { fmt } from "../format";
import { labelledGrid, nameAxis } from "./axes";
import {
  Chart,
  baseOption,
  textWidth,
  tooltipStyle,
  type ChartClick,
  type ChartOption,
} from "./chart";
import { DataTable } from "./table";
import { readableOn } from "./colors";
import { useChartTheme, type ChartTheme } from "./theme";
import { tooltipContent } from "./tooltip";
import {
  BOX_INSET,
  NAME_LINE,
  VALUE_FONT,
  boxLabel,
  treemapBoxes,
  type Box,
  type TextFont,
} from "./treemap-layout";
import { useChartOption } from "./use-chart-option";

export interface RankItem {
  /** Filter value; `null` for "Other" and unknown values (not selectable). */
  key: string | null;
  label: string;
  /** `null` when it is not known, such as the cost of a model without a price. */
  value: number | null;
  /** Share of the whole (0–1). */
  share: number;
  color: string;
  /** Shown in the tooltip instead of the share, e.g. what a ratio is made of. */
  detail?: string;
}

/** What the label at the end of each bar shows. */
export type BarLabel = "share" | "value";

/** Formats a value, which is `null` when it is not known. */
export type ValueFormat = (v: number | null) => string;

interface ItemParam {
  dataIndex?: number;
}

/** Finds the item an ECharts event or tooltip is about. */
type FindItem = (p: ItemParam) => RankItem | undefined;

/** `dataIndex` is the position in the data. */
export const byIndex =
  (items: readonly RankItem[]): FindItem =>
  (p) =>
    items[p.dataIndex ?? -1];

/** Tooltip of one ranked item: label, value and share. */
export function itemTooltip(theme: ChartTheme, find: FindItem, format: ValueFormat) {
  return {
    ...tooltipStyle(theme),
    trigger: "item",
    formatter: (p: unknown) => {
      const item = find(p as ItemParam);
      if (item === undefined) return "";
      return tooltipContent(item.label, [
        {
          label: format(item.value),
          value: item.detail ?? fmt.percent(item.share),
          color: item.color,
        },
      ]);
    },
  };
}

/** A click handler selecting the clicked item's key (ignoring "Other" and unknowns). */
export function selectItem(find: FindItem, onSelect: ((key: string) => void) | undefined) {
  if (onSelect === undefined) return undefined;
  return (p: ChartClick) => {
    const key = find(p)?.key;
    if (key !== undefined && key !== null) onSelect(key);
  };
}

/** Bars drawn bottom-up, so the items are reversed to put the largest on top. */
export function rankingOption(
  theme: ChartTheme,
  ordered: readonly RankItem[],
  format: ValueFormat,
  barLabel: BarLabel = "share",
): ChartOption {
  return {
    ...baseOption(theme),
    grid: labelledGrid({ left: 4, right: 56, top: 4, bottom: 4 }),
    xAxis: { type: "value", show: false },
    yAxis: nameAxis(
      theme,
      ordered.map((i) => i.label),
    ),
    tooltip: itemTooltip(theme, byIndex(ordered), format),
    series: [
      {
        type: "bar",
        data: ordered.map((i) => ({
          value: i.value,
          itemStyle: { color: i.color, borderRadius: [0, 3, 3, 0] },
        })),
        barMaxWidth: 18,
        label: {
          show: true,
          position: "right",
          color: theme.muted,
          formatter: (p: unknown) => {
            const item = ordered[(p as ItemParam).dataIndex ?? -1];
            if (item === undefined) return "";
            return barLabel === "share" ? fmt.percent(item.share) : format(item.value);
          },
        },
      },
    ],
  };
}

/** The gap between the boxes of a treemap, in pixels. */
const BOX_GAP = 3;

/** The parts of ECharts' drawing interface that a treemap uses. */
interface Canvas {
  getWidth: () => number;
  getHeight: () => number;
}

/** One box with its name and value, as ECharts draws it. */
function drawBox(theme: ChartTheme, item: RankItem, box: Box, format: ValueFormat) {
  const css = ({ size, weight }: TextFont) => `${String(weight)} ${String(size)}px ${theme.font}`;
  const share = fmt.percent(item.share);
  const { name, value } = boxLabel(
    box,
    item.label,
    [`${format(item.value)} · ${share}`, share],
    (text, font) => textWidth(text, css(font)),
  );
  const text = (content: string, y: number, font: TextFont, width: number) => ({
    type: "text",
    silent: true,
    style: {
      text: content,
      x: box.x + BOX_INSET.x,
      y: box.y + BOX_INSET.y + y,
      font: css(font),
      fill: readableOn(item.color),
      // Rounded up, so that a text that just fits is not cut.
      width: Math.ceil(width) + 1,
      overflow: "truncate",
      ellipsis: "…",
    },
  });
  return {
    type: "group",
    children: [
      { type: "rect", shape: { ...box, r: 9 }, style: { fill: item.color } },
      ...(name === null ? [] : [text(item.label, 0, name.font, name.width)]),
      ...(name === null || value === null ? [] : [text(value, NAME_LINE, VALUE_FONT, name.width)]),
    ],
  };
}

export function treemapOption(
  theme: ChartTheme,
  items: readonly RankItem[],
  format: ValueFormat,
): ChartOption {
  const values = items.map((item) => Math.max(0, item.value ?? 0));
  return {
    ...baseOption(theme),
    tooltip: itemTooltip(theme, byIndex(items), format),
    series: [
      {
        type: "custom",
        coordinateSystem: "none",
        data: values,
        renderItem: ({ dataIndex }: { dataIndex: number }, canvas: Canvas) => {
          const area = { x: 0, y: 0, width: canvas.getWidth(), height: canvas.getHeight() };
          // The gap lies inside the area of each box, except at the edges of the whole.
          const outer = { ...area, width: area.width + BOX_GAP, height: area.height + BOX_GAP };
          const [item, box] = [items[dataIndex], treemapBoxes(values, outer)[dataIndex]];
          if (item === undefined || box === undefined) return null;
          const [width, height] = [box.width - BOX_GAP, box.height - BOX_GAP];
          if (width <= 0 || height <= 0) return null;
          return drawBox(theme, item, { ...box, width, height }, format);
        },
      },
    ],
  };
}

export interface RankChartProps {
  items: readonly RankItem[];
  format: ValueFormat;
  label: string;
  onSelect?: (key: string) => void;
}

/**
 * Horizontal ranking bars, largest first; better read than a donut (§4). Each bar ends
 * with its share, or with its value for rankings of ratios.
 */
export function Ranking({
  items,
  format,
  label,
  onSelect,
  barLabel = "share",
}: RankChartProps & { barLabel?: BarLabel }) {
  const theme = useChartTheme();
  const ordered = useMemo(() => [...items].reverse(), [items]);
  const option = useChartOption(rankingOption, theme, ordered, format, barLabel);
  const height = Math.max(120, items.length * 30 + 16);
  return (
    <Chart
      option={option}
      label={label}
      height={height}
      onClick={selectItem(byIndex(ordered), onSelect)}
    />
  );
}

/** The height of a treemap, in pixels. */
const TREEMAP_HEIGHT = 202;

/**
 * Proportional areas for many groups (top 30 + Other), largest first: a stronger colour is
 * more use, and the names tell the groups apart.
 */
export function Treemap({ items, format, label, onSelect }: RankChartProps) {
  const theme = useChartTheme();
  const option = useChartOption(treemapOption, theme, items, format);
  return (
    <Chart
      option={option}
      label={label}
      height={TREEMAP_HEIGHT}
      onClick={selectItem(byIndex(items), onSelect)}
    />
  );
}

/** The table twin of {@link Ranking} and {@link Treemap}. */
export function RankTable({
  items,
  format,
  caption,
  header,
  onSelect,
}: {
  items: readonly RankItem[];
  format: ValueFormat;
  caption: string;
  header: string;
  onSelect?: ((key: string) => void) | undefined;
}) {
  return (
    <DataTable
      caption={caption}
      rows={items}
      rowKey={(r, i) => `${r.key ?? "none"}-${String(i)}`}
      isActionable={(r) => r.key !== null}
      onRowClick={
        onSelect === undefined
          ? undefined
          : (r) => {
              if (r.key !== null) onSelect(r.key);
            }
      }
      columns={[
        { header, cell: (r) => <span className="break-all">{r.label}</span> },
        { header: "Value", numeric: true, cell: (r) => format(r.value) },
        { header: "Share", numeric: true, cell: (r) => fmt.percent(r.share) },
      ]}
    />
  );
}
