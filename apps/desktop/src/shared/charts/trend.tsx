import { MISSING, fmt } from "../format";
import { dateAxis, labelledGrid, valueAxis } from "./axes";
import { Chart, baseOption, legendStyle, tooltipStyle, type ChartOption } from "./chart";
import { isRibbon, ribbonSeries, sumPerDay } from "./ribbon";
import { DataTable } from "./table";
import { useChartTheme, type ChartTheme } from "./theme";
import { tooltipContent, type TooltipLine } from "./tooltip";
import { useChartOption } from "./use-chart-option";

export interface TrendSeries {
  name: string;
  color: string;
  /** `null` where the value was not reported (drawn as a gap, never as zero). */
  values: readonly (number | null)[];
}

/** How a daily trend is drawn. */
export type TrendKind = "area" | "bars";

/** The series id of an overlay: a line drawn over the stack, not part of its total. */
const OVERLAY = "overlay";

/**
 * Where an overlay is scaled: on the stack's axis, or on its own axis at the right (for a
 * running total that would dwarf the bars).
 */
export type OverlayAxis = "shared" | "own";

interface AxisParam {
  axisValue?: string;
  color?: string;
  dataIndex?: number;
  seriesId?: string;
  seriesName?: string;
  value?: number | null;
}

/** The total of each day's stack, from the core; a day whose total is unknown shows none. */
export type TrendTotals = readonly (number | null)[];

function tooltip(
  params: unknown,
  { format, totals, ends }: Pick<TrendInput, "format" | "totals" | "ends">,
): HTMLElement | string {
  const list = (Array.isArray(params) ? params : [params]) as AxisParam[];
  const first = list[0];
  if (first === undefined) return "";
  const total = totals?.[first.dataIndex ?? -1] ?? null;
  const lines: TooltipLine[] = list
    .filter((p) => !isRibbon(p.seriesId) && (p.value ?? 0) > 0)
    .map((p) => ({
      label: p.seriesName ?? "",
      value: format(p.value ?? 0),
      ...(p.color === undefined ? {} : { color: p.color }),
    }));
  if (total !== null) lines.push({ label: "Total", value: format(total) });
  const day = first.axisValue ?? "";
  return tooltipContent(fmt.days(day, ends?.[first.dataIndex ?? -1] ?? day), lines);
}

/** Smoothed without overshooting, so a curve never shows more than the day's value. */
const SMOOTH = { smooth: 0.4, smoothMonotone: "x" } as const;

/** A fill that fades towards the axis. */
function areaFill(color: string) {
  const at = (offset: number, alpha: string) => ({ offset, color: `${color}${alpha}` });
  return { type: "linear", x: 0, y: 0, x2: 0, y2: 1, colorStops: [at(0, "b8"), at(1, "29")] };
}

function areaSeries(s: TrendSeries) {
  return {
    name: s.name,
    type: "line",
    stack: "total",
    data: s.values,
    ...SMOOTH,
    symbol: "none",
    itemStyle: { color: s.color },
    lineStyle: { width: 1.5, color: s.color },
    areaStyle: { color: areaFill(s.color), opacity: 1 },
  };
}

/** The corner radius of the end of a bar. */
const BAR_END = 4;
/** With more days than this, bars are too narrow for a gap between their parts. */
const MAX_GAPPED_DAYS = 120;

function barSeries(theme: ChartTheme, s: TrendSeries, above: readonly TrendSeries[]) {
  const gap = s.values.length > MAX_GAPPED_DAYS ? 0 : 1;
  const isTop = (day: number) => above.every((other) => (other.values[day] ?? 0) <= 0);
  return {
    name: s.name,
    type: "bar",
    stack: "total",
    barMaxWidth: 16,
    itemStyle: { color: s.color, borderColor: theme.surface },
    data: s.values.map((value, day) => ({
      value,
      itemStyle: {
        // A day without usage draws nothing, not even the gap.
        borderWidth: (value ?? 0) > 0 ? gap : 0,
        borderRadius: isTop(day) ? [BAR_END, BAR_END, 0, 0] : 0,
      },
    })),
  };
}

function overlaySeries(s: TrendSeries, axis: OverlayAxis) {
  return {
    id: OVERLAY,
    yAxisIndex: axis === "own" ? 1 : 0,
    name: s.name,
    type: "line",
    data: s.values,
    symbol: "none",
    itemStyle: { color: s.color },
    lineStyle: { width: 2, color: s.color, type: "dashed" },
    emphasis: { focus: "series" },
  };
}

/** A dashed line across the whole chart at the average. */
function averageLine(theme: ChartTheme, average: number) {
  return {
    type: "line",
    data: [],
    markLine: {
      silent: true,
      symbol: "none",
      data: [{ yAxis: average }],
      lineStyle: { type: [4, 5], width: 1.2, color: theme.subtle },
      label: { show: false },
    },
  };
}

/** What a daily trend shows. */
export interface TrendInput {
  /** The day of each step, or its first day where a step is longer. */
  dates: readonly string[];
  /** The last day of each step that is longer than a day. */
  ends?: readonly string[] | undefined;
  series: readonly TrendSeries[];
  format: (v: number) => string;
  /** A dashed line that is not part of the stack. */
  overlay?: TrendSeries | undefined;
  overlayAxis?: OverlayAxis;
  /** A level line at the average. */
  average?: number | null;
  totals?: TrendTotals | undefined;
  /** The values are parts of 1, not counts. */
  shares?: boolean;
  /** Bars up to a month and an area beyond, unless chosen. */
  kind?: TrendKind;
  /** Draws the upper edge of an area as the logo's ribbon; the chart card names the series. */
  ribbon?: boolean;
}

/** A day alone has no line to draw. */
function kindOf({ kind, dates }: TrendInput): TrendKind {
  if (dates.length < 2) return "bars";
  return kind ?? (dates.length > 31 ? "area" : "bars");
}

export function trendOption(theme: ChartTheme, input: TrendInput): ChartOption {
  const { dates, series, format, overlay, overlayAxis = "shared", average = null } = input;
  const { totals, ends, shares = false, ribbon = false } = input;
  const area = kindOf(input) === "area";
  const named = ribbon ? 0 : series.length + (overlay === undefined ? 0 : 1);
  const axis = valueAxis(theme, format, { shares });
  return {
    ...baseOption(theme),
    legend: named > 1 ? legendStyle(theme, "roundRect") : { show: false },
    grid: labelledGrid({ left: 4, right: 8, top: named > 1 ? 32 : 12, bottom: 4 }),
    xAxis: dateAxis(theme, dates, { edgeToEdge: area }),
    yAxis:
      overlay !== undefined && overlayAxis === "own"
        ? [axis, { ...valueAxis(theme, format), position: "right", splitLine: { show: false } }]
        : axis,
    tooltip: {
      ...tooltipStyle(theme),
      trigger: "axis",
      axisPointer: { type: "line", lineStyle: { type: "solid", color: theme.muted, opacity: 0.6 } },
      formatter: (p: unknown) =>
        tooltip(p, { format, ends, totals: series.length > 1 ? totals : undefined }),
    },
    series: [
      ...series.map((s, i) => (area ? areaSeries(s) : barSeries(theme, s, series.slice(i + 1)))),
      ...(ribbon && area ? ribbonSeries(theme, sumPerDay(series, dates.length), SMOOTH) : []),
      ...(overlay === undefined ? [] : [overlaySeries(overlay, overlayAxis)]),
      ...(average === null ? [] : [averageLine(theme, average)]),
    ],
  };
}

/** Stacked bars or a stacked area over local days; click selects a day, or the days of a step. */
export function StackedTrend({
  label,
  height = 280,
  onSelectDate,
  ...input
}: TrendInput & {
  label: string;
  height?: number;
  onSelectDate?: (date: string, until: string) => void;
}) {
  const option = useChartOption(trendOption, useChartTheme(), input);
  const { dates, ends } = input;
  return (
    <Chart
      option={option}
      label={label}
      height={height}
      onSelectIndex={
        onSelectDate === undefined
          ? undefined
          : (index) => {
              const date = dates[index];
              if (date !== undefined) onSelectDate(date, ends?.[index] ?? date);
            }
      }
    />
  );
}

function dayRows(
  dates: readonly string[],
  series: readonly TrendSeries[],
  overlay: TrendSeries | undefined,
  totals: TrendTotals | undefined,
) {
  return dates.map((date, i) => ({
    date,
    values: series.map((s) => s.values[i] ?? 0),
    overlay: overlay?.values[i] ?? null,
    total: totals?.[i] ?? null,
  }));
}

/**
 * The table twin of {@link StackedTrend}: one row per day, one column per series, the
 * total of the stack where the core gives one, then the overlay.
 */
export function TrendTable({
  dates,
  series,
  format,
  caption,
  overlay,
  totals,
  onSelectDate,
}: {
  dates: readonly string[];
  series: readonly TrendSeries[];
  format: (v: number) => string;
  caption: string;
  overlay?: TrendSeries | undefined;
  totals?: TrendTotals;
  onSelectDate?: (date: string) => void;
}) {
  type Row = ReturnType<typeof dayRows>[number];
  return (
    <DataTable
      caption={caption}
      rows={dayRows(dates, series, overlay, totals).reverse()}
      rowKey={(r) => r.date}
      onRowClick={
        onSelectDate === undefined
          ? undefined
          : (r) => {
              onSelectDate(r.date);
            }
      }
      columns={[
        { header: "Day", cell: (r: Row) => fmt.day(r.date) },
        ...series.map((s, i) => ({
          header: s.name,
          numeric: true,
          cell: (r: Row) => format(r.values[i] ?? 0),
        })),
        ...(totals !== undefined && series.length > 1
          ? [
              {
                header: "Total",
                numeric: true,
                cell: (r: Row) => (r.total === null ? MISSING : format(r.total)),
              },
            ]
          : []),
        ...(overlay === undefined
          ? []
          : [
              {
                header: overlay.name,
                numeric: true,
                cell: (r: Row) => (r.overlay === null ? MISSING : format(r.overlay)),
              },
            ]),
      ]}
    />
  );
}
