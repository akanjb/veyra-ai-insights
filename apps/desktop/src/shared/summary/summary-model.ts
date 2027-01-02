/**
 * Maps a usage summary (the Overview, or one project's detail) to chart inputs for the
 * selected measure. Pure: no React, no formulas beyond selecting and normalising what the
 * core computed.
 */
import type { Overview } from "@veyra/contracts";

import {
  appColors,
  type ChartTheme,
  type RankItem,
  type TrendSeries,
  type TrendTotals,
} from "../charts";
import type { Measure } from "../filters";
import { MEASURE } from "../format";
import { rankItems } from "../rankings";

/** What the Overview and a project detail have in common. */
export type UsageSummary = Pick<
  Overview,
  "kpis" | "composition" | "apps" | "daily" | "dailyAverage" | "tokenSplit" | "models"
>;
/** Whether the scope has any recorded usage. */
export function hasUsage(summary: UsageSummary): boolean {
  return summary.daily.some(({ total }) => total.requests > 0 || total.tokens > 0);
}

/** An application in the trend, which its name in the legend shows or hides. */
export interface TrendApp {
  key: string;
  label: string;
  color: string;
  shown: boolean;
}

/** What a trend shows over the days, whatever it counts. */
export interface Trend {
  dates: readonly string[];
  series: readonly TrendSeries[];
  totals: TrendTotals;
  /** Per day of the period up to today, days without usage included. */
  average: number | null;
}

const sum = (values: readonly (number | null)[]) =>
  values.reduce<number>((total, v) => total + (v ?? 0), 0);

/** The totals and the average of the applications that are shown, from the core's for all. */
function shownPart(all: Pick<Trend, "totals" | "average">, series: readonly TrendSeries[]) {
  const totals = all.totals.map((_, day) => {
    const values = series.map((s) => s.values[day] ?? null);
    return values.includes(null) ? null : sum(values);
  });
  const whole = sum(all.totals);
  const part = series.reduce((total, s) => total + sum(s.values), 0);
  const average = all.average === null || whole === 0 ? all.average : all.average * (part / whole);
  return { totals, average };
}

/** The stacked daily trend: one series per application not hidden, in the core's order. */
export function trendInput(
  summary: UsageSummary,
  measure: Measure,
  theme: ChartTheme,
  hidden: ReadonlySet<string> = new Set(),
): Trend & { apps: TrendApp[] } {
  const pick = MEASURE[measure].pick;
  const colors = appColors(
    theme,
    summary.apps.map((app) => app.key),
  );
  const apps = summary.apps.map((app) => ({
    key: app.key,
    label: app.label,
    color: colors.get(app.key) ?? theme.other,
    shown: !hidden.has(app.key),
  }));
  const series = apps.flatMap((app, i) =>
    app.shown
      ? {
          name: app.label,
          color: app.color,
          values: summary.daily.map((d) =>
            pick(d.values[i] ?? { tokens: 0, costNanoUsd: 0, requests: 0 }),
          ),
        }
      : [],
  );
  const all = {
    totals: summary.daily.map((d) => pick(d.total)),
    average: pick(summary.dailyAverage),
  };
  return {
    dates: summary.daily.map((d) => d.date),
    apps,
    series,
    ...(series.length === apps.length ? all : shownPart(all, series)),
  };
}

/** Daily totals of the measure, for its trend line. */
export function dailyTotals(summary: UsageSummary, measure: Measure): number[] {
  const pick = MEASURE[measure].pick;
  return summary.daily.map((d) => pick(d.total) ?? 0);
}

/** Model mix with provider identity colours (models tinted within their provider). */
export function modelItems(summary: UsageSummary, measure: Measure, theme: ChartTheme): RankItem[] {
  return rankItems(
    summary.models,
    { pick: MEASURE[measure].pick, coloring: "model", noun: "models" },
    theme,
  );
}
