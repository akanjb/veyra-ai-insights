import { useMemo } from "react";

import { fmt } from "../format";
import { labelledGrid, nameAxis } from "./axes";
import { Chart, baseOption, tooltipStyle, type ChartClick, type ChartOption } from "./chart";
import { DataTable } from "./table";
import { readableOn } from "./colors";
import { useChartTheme, type ChartTheme } from "./theme";
import { tooltipContent } from "./tooltip";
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
  data?: unknown;
}

/** Finds the item an ECharts event or tooltip is about. */
type FindItem = (p: ItemParam) => RankItem | undefined;

/** In a flat series, `dataIndex` is the position in the data. */
export const byIndex =
  (items: readonly RankItem[]): FindItem =>
  (p) =>
    items[p.dataIndex ?? -1];

/**
 * In a treemap it is not (ECharts numbers an invisible root node first), so every datum
 * carries its item.
 */
export const treemapItem: FindItem = (p) => (p.data as { item?: RankItem } | undefined)?.item;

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

export function treemapOption(
  theme: ChartTheme,
  items: readonly RankItem[],
  format: ValueFormat,
): ChartOption {
  return {
    ...baseOption(theme),
    tooltip: itemTooltip(theme, treemapItem, format),
    series: [
      {
        type: "treemap",
        roam: false,
        nodeClick: false,
        breadcrumb: { show: false },
        // Fill the canvas: by default ECharts keeps a margin around the map.
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
        itemStyle: { borderColor: "transparent", borderWidth: 0, gapWidth: 3, borderRadius: 9 },
        // Names are cut with an ellipsis to fit their box; the tooltip has the full name.
        label: {
          position: [0, 0],
          padding: [9, 8, 9, 11],
          fontSize: 12.5,
          fontWeight: 650,
          lineHeight: 17,
          overflow: "truncate",
          ellipsis: "…",
          lineOverflow: "truncate",
          formatter: (p: unknown) => {
            const item = treemapItem(p as ItemParam);
            if (item === undefined) return "";
            return `${item.label}\n{value|${format(item.value)} · ${fmt.percent(item.share)}}`;
          },
          rich: { value: { fontSize: 11, lineHeight: 15 } },
        },
        data: items.map((item) => ({
          name: item.label,
          value: item.value,
          item,
          itemStyle: { color: item.color },
          label: { color: readableOn(item.color) },
        })),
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
      onClick={selectItem(treemapItem, onSelect)}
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
