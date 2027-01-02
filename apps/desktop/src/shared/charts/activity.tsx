import { useEffect, useRef } from "react";

import { fmt } from "../format";
import { labelledGrid } from "./axes";
import { Chart, baseOption, tooltipStyle, type ChartOption } from "./chart";
import { levelColors, levelScale } from "./heat-levels";
import { DataTable } from "./table";
import { useChartTheme, type ChartTheme } from "./theme";
import { tooltipContent } from "./tooltip";
import { useChartOption } from "./use-chart-option";

export const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] as const;

export interface DayValue {
  date: string;
  value: number;
}

export interface HourValue {
  weekday: number;
  hour: number;
  value: number;
}

interface ValueParam {
  value?: unknown;
}

/** The height of both heatmaps, in pixels, so that they line up side by side. */
const HEIGHT = 144;
/** The gap around each cell of a heatmap, and its rounding. */
const CELL = { borderWidth: 2.5, borderRadius: 4 };

/** Room beside the weeks, in pixels: weekday letters on the left. */
const CALENDAR_INSETS = { left: 20, right: 0 };
/** The narrowest a week column can be and still be read and clicked, in pixels. */
const MIN_WEEK = 10;

/** The narrowest width at which every week of the days keeps {@link MIN_WEEK}. */
export function calendarMinWidth(days: number): number {
  // A period starting mid-week touches one more week than its length suggests.
  const weeks = Math.ceil(days / 7) + 1;
  return CALENDAR_INSETS.left + CALENDAR_INSETS.right + weeks * MIN_WEEK;
}

/** The calendar heatmap option: days without use take the lightest ramp step. */
export function calendarOption(
  theme: ChartTheme,
  days: readonly DayValue[],
  format: (v: number) => string,
): ChartOption {
  return {
    ...baseOption(theme),
    tooltip: {
      ...tooltipStyle(theme),
      formatter: (p: unknown) => {
        const [date, value] = ((p as ValueParam).value ?? ["", 0]) as [string, number];
        return tooltipContent(fmt.day(date), [{ label: format(value) }]);
      },
    },
    visualMap: levelScale(
      theme,
      days.map((d) => d.value),
    ),
    calendar: {
      ...CALENDAR_INSETS,
      range: [days[0]?.date ?? "", days.at(-1)?.date ?? ""],
      top: 16,
      bottom: 0,
      cellSize: "auto",
      splitLine: { show: false },
      // The cells of the series cover the days; beside them the grid is not seen.
      itemStyle: { color: "transparent", borderWidth: 0 },
      dayLabel: {
        firstDay: 1,
        color: theme.subtle,
        fontSize: 10,
        // Every other day: the letters of all seven would touch.
        nameMap: ["S", "M", "", "W", "", "F", ""],
      },
      monthLabel: { color: theme.subtle, fontSize: 10.5, align: "left", margin: 5 },
      yearLabel: { show: false },
    },
    series: [
      {
        type: "heatmap",
        coordinateSystem: "calendar",
        itemStyle: { borderColor: theme.surface, ...CELL },
        data: days.map((d) => [d.date, d.value]),
      },
    ],
  };
}

/** The weekday × hour heatmap option (rows Monday to Sunday). */
export function hourOption(
  theme: ChartTheme,
  cells: readonly HourValue[],
  format: (v: number) => string,
): ChartOption {
  const axis = { axisTick: { show: false }, axisLine: { show: false } };
  return {
    ...baseOption(theme),
    grid: labelledGrid({ left: 0, right: 0, top: 0, bottom: 0 }),
    xAxis: {
      ...axis,
      type: "category",
      data: Array.from({ length: 24 }, (_, h) => String(h).padStart(2, "0")),
      axisLabel: { color: theme.subtle, fontSize: 10.5, interval: 5, margin: 4 },
    },
    yAxis: {
      ...axis,
      type: "category",
      data: [...WEEKDAYS],
      inverse: true,
      axisLabel: { color: theme.subtle, fontSize: 10.5, interval: 0, margin: 6 },
    },
    tooltip: {
      ...tooltipStyle(theme),
      formatter: (p: unknown) => {
        const [hour, weekday, value] = ((p as ValueParam).value ?? [0, 0, 0]) as [
          number,
          number,
          number,
        ];
        const slot = `${WEEKDAYS[weekday] ?? ""} ${String(hour).padStart(2, "0")}:00`;
        return tooltipContent(slot, [{ label: format(value) }]);
      },
    },
    visualMap: levelScale(
      theme,
      cells.map((c) => c.value),
    ),
    series: [
      {
        type: "heatmap",
        data: cells.map((c) => [c.hour, c.weekday, c.value]),
        itemStyle: { borderColor: theme.surface, ...CELL },
      },
    ],
  };
}

/** The clicked calendar day, if the click landed on one. */
function clickedDate(p: ValueParam): string | undefined {
  return Array.isArray(p.value) && typeof p.value[0] === "string" ? p.value[0] : undefined;
}

/**
 * A year of local days as a calendar heatmap; click selects a day. In a card too narrow
 * for the year it scrolls sideways within the card, starting at the latest week.
 */
export function CalendarHeatmap({
  days,
  format,
  label,
  onSelectDate,
}: {
  days: readonly DayValue[];
  format: (v: number) => string;
  label: string;
  onSelectDate?: (date: string) => void;
}) {
  const theme = useChartTheme();
  const pane = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const element = pane.current;
    if (element !== null) element.scrollLeft = element.scrollWidth;
  }, []);
  const option = useChartOption(calendarOption, theme, days, format);
  const onClick =
    onSelectDate === undefined
      ? undefined
      : (p: ValueParam) => {
          const date = clickedDate(p);
          if (date !== undefined) onSelectDate(date);
        };
  return (
    <div
      ref={pane}
      data-chart-scroll
      role="group"
      aria-label={`${label}, scrollable`}
      tabIndex={0}
      className="overflow-x-auto"
    >
      <div style={{ minWidth: calendarMinWidth(days.length) }}>
        <Chart option={option} label={label} height={HEIGHT} onClick={onClick} />
      </div>
    </div>
  );
}

/** Tokens by local weekday (rows) and hour (columns). */
export function HourHeatmap({
  cells,
  format,
  label,
}: {
  cells: readonly HourValue[];
  format: (v: number) => string;
  label: string;
}) {
  const theme = useChartTheme();
  const option = useChartOption(hourOption, theme, cells, format);
  return <Chart option={option} label={label} height={HEIGHT} />;
}

/** What the colours of both heatmaps mean. */
export function HeatScale() {
  const colors = levelColors(useChartTheme());
  return (
    <span className="inline-flex items-center gap-0.75 text-[10.5px] text-subtle">
      Less
      {colors.map((color) => (
        <span
          key={color}
          aria-hidden
          className="size-2.25 rounded-[3px]"
          style={{ backgroundColor: color }}
        />
      ))}
      More
    </span>
  );
}

/** The table twin of {@link HourHeatmap}: busiest hours first. */
export function HourTable({
  cells,
  format,
  caption,
}: {
  cells: readonly HourValue[];
  format: (v: number) => string;
  caption: string;
}) {
  const rows = cells.filter((c) => c.value > 0).sort((a, b) => b.value - a.value);
  return (
    <DataTable
      caption={caption}
      rows={rows}
      rowKey={(r) => `${String(r.weekday)}-${String(r.hour)}`}
      columns={[
        { header: "Day", cell: (r) => WEEKDAYS[r.weekday] ?? "" },
        { header: "Hour", cell: (r) => `${String(r.hour).padStart(2, "0")}:00` },
        { header: "Value", numeric: true, cell: (r) => format(r.value) },
      ]}
    />
  );
}
