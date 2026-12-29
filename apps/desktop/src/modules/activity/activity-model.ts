/**
 * Maps the Activity response to chart inputs. Pure: no React, and no formulas beyond
 * selecting and arranging what the core computed.
 */
import type { Activity } from "@veyra/contracts";

import {
  WEEKDAYS,
  type ChartTheme,
  type GroupSeries,
  type Groups,
  type HistogramBin,
  type RankItem,
} from "@/shared/charts";

/** Which session length the distribution shows. */
export type LengthMeasure = "active" | "wall";

/** Whether the period has any activity. */
export function hasActivity(activity: Activity): boolean {
  return activity.daily.some((d) => d.sessions > 0);
}

/** Active and wall time side by side per day. */
export function dailyInput(activity: Activity, theme: ChartTheme) {
  const series: GroupSeries[] = [
    {
      name: "Active time",
      color: theme.data[2] ?? theme.accent,
      values: activity.daily.map((d) => d.activeMs),
    },
    {
      name: "Wall time",
      color: theme.data[5] ?? theme.accent,
      values: activity.daily.map((d) => d.wallMs),
    },
  ];
  const groups: Groups = { kind: "days", dates: activity.daily.map((d) => d.date) };
  return { groups, series };
}

/** Sessions per length range, by the chosen measure. */
export function lengthBins(activity: Activity, measure: LengthMeasure): HistogramBin[] {
  return activity.sessionLengths.map((b) => ({
    lower: b.lowerMs,
    upper: b.upperMs,
    count: measure === "active" ? b.byActive : b.byWall,
    share: measure === "active" ? b.activeShare : b.wallShare,
  }));
}

/** The local hours of the day with the most tokens, over every weekday. */
export function peakHours(activity: Activity, theme: ChartTheme): RankItem[] {
  return activity.peakHours.map(({ hour, tokens, share }) => ({
    key: null,
    label: `${String(hour).padStart(2, "0")}:00–${String((hour + 1) % 24).padStart(2, "0")}:00`,
    value: tokens,
    share,
    color: theme.data[2] ?? theme.accent,
  }));
}

/** The weekdays with the most tokens, over every hour. */
export function busiestWeekdays(activity: Activity, theme: ChartTheme): RankItem[] {
  return activity.busiestWeekdays.map(({ weekday, tokens, share }) => ({
    key: null,
    label: WEEKDAYS[weekday] ?? "",
    value: tokens,
    share,
    color: theme.data[3] ?? theme.accent,
  }));
}
