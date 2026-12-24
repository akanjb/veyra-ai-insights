/**
 * Several quantities side by side for each group: per local day, or per named thing such
 * as a model.
 */
import { useMemo } from "react";

import { fmt } from "../format";
import { dateAxis, labelledGrid, nameAxis, valueAxis } from "./axes";
import { Chart, baseOption, legendStyle, tooltipStyle, type ChartOption } from "./chart";
import { DataTable } from "./table";
import { useChartTheme, type ChartTheme } from "./theme";
import { tooltipContent } from "./tooltip";

export interface GroupSeries {
  name: string;
  color: string;
  /** One value per group. */
  values: readonly number[];
}

/** The groups: local days (`YYYY-MM-DD`, oldest first) or names. */
export type Groups =
  { kind: "days"; dates: readonly string[] } | { kind: "names"; names: readonly string[] };

type Format = (v: number) => string;

interface AxisParam {
  dataIndex?: number;
}

/** What each group is called in tooltips and tables. */
function groupTitles(groups: Groups): readonly string[] {
  return groups.kind === "days" ? groups.dates.map((d) => fmt.day(d)) : groups.names;
}

/** Days run left to right under vertical bars; names stand beside horizontal ones. */
function groupAxes(theme: ChartTheme, groups: Groups, format: Format) {
  const values = valueAxis(theme, format);
  return groups.kind === "days"
    ? { xAxis: dateAxis(theme, groups.dates), yAxis: values }
    : { xAxis: values, yAxis: { ...nameAxis(theme, groups.names), inverse: true } };
}

export function groupedOption(
  theme: ChartTheme,
  groups: Groups,
  series: readonly GroupSeries[],
  format: Format,
): ChartOption {
  const titles = groupTitles(groups);
  return {
    ...baseOption(theme),
    legend: legendStyle(theme, "roundRect"),
    grid: labelledGrid({ left: 4, right: 12, top: 32, bottom: 4 }),
    ...groupAxes(theme, groups, format),
    tooltip: {
      ...tooltipStyle(theme),
      trigger: "axis",
      axisPointer: { type: "shadow" },
      formatter: (params: unknown) => {
        const first = (Array.isArray(params) ? params : [params])[0] as AxisParam | undefined;
        const i = first?.dataIndex ?? -1;
        const title = titles[i];
        if (title === undefined) return "";
        return tooltipContent(
          title,
          series.map((s) => ({ label: s.name, value: format(s.values[i] ?? 0), color: s.color })),
        );
      },
    },
    series: series.map((s) => ({
      name: s.name,
      type: "bar",
      data: s.values,
      barMaxWidth: 18,
      itemStyle: {
        color: s.color,
        borderRadius: groups.kind === "days" ? [2, 2, 0, 0] : [0, 2, 2, 0],
      },
    })),
  };
}

const DAYS_HEIGHT = 260;
/** Room for each bar, for the gap between groups, and for the legend and axis, in pixels. */
const BAR = 14;
const GAP = 12;
const FRAME = 56;

function chartHeight(groups: Groups, series: readonly GroupSeries[]): number {
  if (groups.kind === "days") return DAYS_HEIGHT;
  return FRAME + groups.names.length * (series.length * BAR + GAP);
}

/** Grouped bars; with days, a click selects the day. */
export function GroupedBars({
  groups,
  series,
  format,
  label,
  onSelectDate,
}: {
  groups: Groups;
  series: readonly GroupSeries[];
  format: Format;
  label: string;
  onSelectDate?: (date: string) => void;
}) {
  const theme = useChartTheme();
  const option = useMemo(
    () => groupedOption(theme, groups, series, format),
    [theme, groups, series, format],
  );
  const select =
    onSelectDate === undefined || groups.kind !== "days"
      ? undefined
      : (p: { dataIndex?: number }) => {
          const date = groups.dates[p.dataIndex ?? -1];
          if (date !== undefined) onSelectDate(date);
        };
  return (
    <Chart option={option} label={label} height={chartHeight(groups, series)} onClick={select} />
  );
}

/**
 * The table twin of {@link GroupedBars}: one row per group, one column per series. Days
 * run newest first, like every other daily table.
 */
export function GroupedTable({
  groups,
  series,
  format,
  caption,
  header,
  onSelectDate,
}: {
  groups: Groups;
  series: readonly GroupSeries[];
  format: Format;
  caption: string;
  header: string;
  onSelectDate?: (date: string) => void;
}) {
  const rows = groupTitles(groups).map((title, i) => ({ title, i }));
  if (groups.kind === "days") rows.reverse();
  const select =
    onSelectDate === undefined || groups.kind !== "days"
      ? undefined
      : (row: { i: number }) => {
          const date = groups.dates[row.i];
          if (date !== undefined) onSelectDate(date);
        };
  return (
    <DataTable
      caption={caption}
      rows={rows}
      rowKey={(r) => String(r.i)}
      onRowClick={select}
      columns={[
        { header, cell: (r) => <span className="break-all">{r.title}</span> },
        ...series.map((s) => ({
          header: s.name,
          numeric: true,
          cell: (r: (typeof rows)[number]) => format(s.values[r.i] ?? 0),
        })),
      ]}
    />
  );
}
