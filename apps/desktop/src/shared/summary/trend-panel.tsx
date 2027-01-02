import { useState } from "react";

import { StackedTrend, TrendTable, type TrendKind } from "../charts";
import { createPreference } from "../preference";
import { ChartCard, Segmented, Switch, cn, type AccuracyLabel } from "../ui";

import type { Trend, TrendApp } from "./summary-model";
import { inSteps, type SteppedTrend } from "./trend-steps";

const averageLine = createPreference("veyra.average-line", ["on", "off"], "on");
const trendKind = createPreference("veyra.chart-kind", ["area", "bars"], "area");

/** How the chart names its steps, by their length. */
const STEP = {
  day: { title: "Daily", per: "a day", definition: "" },
  week: {
    title: "Weekly",
    per: "a week",
    definition:
      " So long a period is drawn by week, each the sum of its days; a click narrows the period to that week. The table has every day.",
  },
} as const satisfies Record<SteppedTrend["step"], object>;

const KINDS: readonly { value: TrendKind; label: string }[] = [
  { value: "area", label: "Area" },
  { value: "bars", label: "Bars" },
];

/** The applications of the chart; each name shows or hides its own. */
function Legend({
  apps,
  onToggle,
}: {
  apps: readonly TrendApp[];
  onToggle: (key: string) => void;
}) {
  return apps.map((app) => (
    <button
      key={app.key}
      type="button"
      aria-pressed={app.shown}
      onClick={() => {
        onToggle(app.key);
      }}
      className={cn(
        "inline-flex items-center gap-1.5 rounded-full px-2 py-0.75 transition-[background-color,opacity] duration-150 hover:bg-gray-3",
        app.shown ? "" : "line-through opacity-60",
      )}
    >
      <span aria-hidden className="size-2 rounded-full" style={{ backgroundColor: app.color }} />
      {app.label}
    </button>
  ));
}

type Format = (v: number | null) => string;

/** The average, and whether the chart draws it as a line. */
function Average({
  value,
  per,
  format,
  exact,
}: {
  value: number | null;
  per: string;
  format: Format;
  exact: Format;
}) {
  return (
    <>
      <span className="ml-auto pl-2" title={exact(value)}>
        Average <span data-numeric>{format(value)}</span> {per}
      </span>
      <Switch
        label="Average line"
        checked={averageLine.use() === "on"}
        onCheckedChange={(on) => {
          averageLine.set(on ? "on" : "off");
        }}
      />
    </>
  );
}

/** What the chart shows, above it: the applications, and the average of a step. */
function Controls({
  apps,
  onToggleApp,
  ...average
}: {
  apps: readonly TrendApp[];
  onToggleApp: ((key: string) => void) | undefined;
} & Parameters<typeof Average>[0]) {
  return (
    <div className="-ml-2 flex min-h-7.5 flex-wrap items-center gap-x-1.5 gap-y-1 text-[11.5px] text-muted">
      {onToggleApp === undefined ? null : <Legend apps={apps} onToggle={onToggleApp} />}
      <Average {...average} />
    </div>
  );
}

/**
 * The chart card's content: a measure over the days of the period, its average, and how it
 * is drawn. The choices are remembered and shared by every page that has the chart.
 */
export function TrendPanel({
  subject,
  definition,
  accuracy,
  trend,
  apps = [],
  onToggleApp,
  format,
  exact,
  onSelectDate,
}: {
  /** What is counted per day or week, such as "tokens by application". */
  subject: string;
  definition: string;
  accuracy: AccuracyLabel | null;
  trend: Trend;
  apps?: readonly TrendApp[];
  onToggleApp?: (key: string) => void;
  format: Format;
  exact: Format;
  onSelectDate: (date: string, until?: string) => void;
}) {
  const showsAverage = averageLine.use() === "on";
  const kind = trendKind.use();
  const { step, average, ...drawn } = inSteps(trend);
  const { dates, series, totals } = trend;
  const title = `${STEP[step].title} ${subject}`;
  return (
    <ChartCard
      title={title}
      definition={definition + STEP[step].definition}
      accuracy={accuracy}
      actions={<Segmented label="Draw as" value={kind} options={KINDS} onChange={trendKind.set} />}
      controls={
        <Controls {...{ apps, onToggleApp, format, exact }} value={average} per={STEP[step].per} />
      }
      chart={
        // Another measure, period or kind is another drawing; it draws itself anew.
        <div key={[title, kind, dates[0], dates.length].join()} className="draw-in mt-1.5">
          <StackedTrend
            {...drawn}
            onSelectDate={onSelectDate}
            format={format}
            label={title}
            height={248}
            kind={kind}
            ribbon
            average={showsAverage ? average : null}
          />
        </div>
      }
      table={
        <TrendTable
          {...{ dates, series, totals, onSelectDate }}
          format={exact}
          caption={`${STEP.day.title} ${subject}`}
        />
      }
    />
  );
}

/** The applications the user hid, of which at least one always stays. */
export function useHiddenApps(apps: readonly { key: string }[]) {
  const [hidden, setHidden] = useState<ReadonlySet<string>>(new Set());
  const toggle = (key: string) => {
    const next = new Set(hidden);
    if (!next.delete(key)) next.add(key);
    if (apps.some((app) => !next.has(app.key))) setHidden(next);
  };
  // Another period may have none of the applications that are left.
  const applies = apps.some((app) => !hidden.has(app.key));
  return { hidden: applies ? hidden : new Set<string>(), toggle };
}
