import { useMemo } from "react";

import { labelledGrid, nameAxis, valueAxis } from "./axes";
import { Chart, baseOption, tooltipStyle, type ChartOption } from "./chart";
import { DataTable } from "./table";
import { useChartTheme, type ChartTheme } from "./theme";
import { tooltipContent } from "./tooltip";

/** One bar of a waterfall: a total, or a change from the bar before. */
export interface WaterfallBar {
  label: string;
  /** For a total, its value; for a change, the amount added (negative removes). */
  value: number;
  kind: "total" | "change";
  color: string;
}

type Format = (v: number) => string;

/** Each bar's floating range: where it starts and where it ends. */
export function waterfallRanges(bars: readonly WaterfallBar[]): { low: number; high: number }[] {
  let running = 0;
  return bars.map((bar) => {
    if (bar.kind === "total") {
      running = bar.value;
      return { low: Math.min(0, bar.value), high: Math.max(0, bar.value) };
    }
    const start = running;
    running += bar.value;
    return { low: Math.min(start, running), high: Math.max(start, running) };
  });
}

export function waterfallOption(
  theme: ChartTheme,
  bars: readonly WaterfallBar[],
  format: Format,
  signed: Format,
): ChartOption {
  const ranges = waterfallRanges(bars);
  return {
    ...baseOption(theme),
    grid: labelledGrid({ left: 4, right: 12, top: 4, bottom: 4 }),
    xAxis: valueAxis(theme, format),
    // Reads top to bottom, from the starting total to the end total.
    yAxis: {
      ...nameAxis(
        theme,
        bars.map((b) => b.label),
      ),
      inverse: true,
    },
    tooltip: {
      ...tooltipStyle(theme),
      trigger: "item",
      formatter: (p: unknown) => {
        const bar = bars[(p as { dataIndex?: number }).dataIndex ?? -1];
        if (bar === undefined) return "";
        const value = bar.kind === "total" ? format(bar.value) : signed(bar.value);
        return tooltipContent(bar.label, [{ label: value, color: bar.color }]);
      },
    },
    series: [
      {
        // The invisible base each visible bar floats on.
        type: "bar",
        stack: "waterfall",
        silent: true,
        itemStyle: { color: "transparent" },
        data: ranges.map((r) => r.low),
      },
      {
        type: "bar",
        stack: "waterfall",
        barMaxWidth: 18,
        data: ranges.map((r, i) => ({
          value: r.high - r.low,
          itemStyle: { color: bars[i]?.color, borderRadius: 2 },
        })),
      },
    ],
  };
}

/** A waterfall, one row per step: a starting total, the changes from it, and the end total. */
export function WaterfallChart({
  bars,
  format,
  signed,
  label,
}: {
  bars: readonly WaterfallBar[];
  /** Formats totals and axis values. */
  format: Format;
  /** Formats changes with their sign. */
  signed: Format;
  label: string;
}) {
  const theme = useChartTheme();
  const option = useMemo(
    () => waterfallOption(theme, bars, format, signed),
    [theme, bars, format, signed],
  );
  return <Chart option={option} label={label} height={Math.max(140, bars.length * 30 + 32)} />;
}

/** The table twin of {@link WaterfallChart}. */
export function WaterfallTable({
  bars,
  format,
  signed,
  caption,
}: {
  bars: readonly WaterfallBar[];
  format: Format;
  signed: Format;
  caption: string;
}) {
  return (
    <DataTable
      caption={caption}
      rows={bars}
      rowKey={(b, i) => `${b.label}-${String(i)}`}
      columns={[
        { header: "Step", cell: (b) => <span className="break-all">{b.label}</span> },
        {
          header: "Amount",
          numeric: true,
          cell: (b) => (b.kind === "total" ? format(b.value) : signed(b.value)),
        },
      ]}
    />
  );
}
