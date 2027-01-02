import { useState } from "react";

import { fmt } from "../format";
import { cn } from "../ui";
import { Chart, baseOption, type ChartOption } from "./chart";
import { byIndex, itemTooltip, selectItem, type RankChartProps, type RankItem } from "./ranking";
import { useChartTheme, type ChartTheme } from "./theme";
import { useChartOption } from "./use-chart-option";

/** The size of the ring, in pixels. */
const SIZE = 164;

export function donutOption(
  theme: ChartTheme,
  items: readonly RankItem[],
  format: RankChartProps["format"],
): ChartOption {
  return {
    ...baseOption(theme),
    tooltip: itemTooltip(theme, byIndex(items), format),
    series: [
      {
        type: "pie",
        radius: [57, 74],
        padAngle: items.length > 1 ? 1.5 : 0,
        label: { show: false },
        labelLine: { show: false },
        emphasis: { focus: "self", scaleSize: 3 },
        blur: { itemStyle: { opacity: 0.25 } },
        data: items.map((item) => ({
          name: item.label,
          value: item.value ?? 0,
          itemStyle: { color: item.color },
        })),
      },
    ],
  };
}

/** One line of the legend; a button where choosing it filters the page. */
function LegendItem({
  item,
  hot,
  onHover,
  onSelect,
}: {
  item: RankItem;
  hot: boolean;
  onHover: (over: boolean) => void;
  onSelect: RankChartProps["onSelect"];
}) {
  const { key } = item;
  const Row = onSelect === undefined || key === null ? "div" : "button";
  return (
    <li>
      <Row
        {...(Row === "button"
          ? {
              type: "button" as const,
              onClick: () => {
                if (key !== null) onSelect?.(key);
              },
            }
          : {})}
        onPointerEnter={() => {
          onHover(true);
        }}
        onPointerLeave={() => {
          onHover(false);
        }}
        className={cn(
          "grid w-full grid-cols-[8px_minmax(0,1fr)_auto] items-center gap-2.25 rounded-control px-2 py-1 text-left text-xs text-muted focus-visible:-outline-offset-2",
          hot && "bg-gray-3",
        )}
      >
        <span aria-hidden className="size-2 rounded-full" style={{ backgroundColor: item.color }} />
        <span className="truncate" title={item.label}>
          {item.label}
        </span>
        <b data-numeric className="font-semibold text-text">
          {fmt.percent(item.share)}
        </b>
      </Row>
    </li>
  );
}

/** Parts of a whole as a ring around its total, with the shares beside it. */
export function Donut({
  items,
  format,
  label,
  total,
  unit,
  onSelect,
}: RankChartProps & { total: string; unit: string }) {
  const [hot, setHot] = useState<number | null>(null);
  const option = useChartOption(donutOption, useChartTheme(), items, format);
  return (
    <div className="flex min-h-50.5 flex-wrap items-center justify-center gap-x-4.5 gap-y-3">
      <div className="relative shrink-0" style={{ width: SIZE }}>
        <Chart
          option={option}
          label={label}
          height={SIZE}
          highlighted={hot}
          onHover={setHot}
          onClick={selectItem(byIndex(items), onSelect)}
        />
        <div className="pointer-events-none absolute inset-0 grid place-content-center text-center">
          <b
            data-numeric
            className={cn("font-bold tracking-tight", total.length > 7 ? "text-md" : "text-lg")}
          >
            {total}
          </b>
          <span className="text-[11px] text-subtle">{unit}</span>
        </div>
      </div>
      <ul
        tabIndex={0}
        aria-label={`${label}: shares`}
        className="max-h-50.5 min-w-40 flex-1 overflow-y-auto"
      >
        {items.map((item, i) => (
          <LegendItem
            key={`${item.key ?? "other"}-${String(i)}`}
            item={item}
            hot={hot === i}
            onHover={(over) => {
              setHot(over ? i : null);
            }}
            onSelect={onSelect}
          />
        ))}
      </ul>
    </div>
  );
}
