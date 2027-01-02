/**
 * Maps the Overview, and the details that load after it, to chart inputs. Pure: no formulas
 * beyond selecting and adding up what the core computed.
 */
import type { ActivityDay, Models, Overview, TokenMixPoint } from "@veyra/contracts";

import {
  appColors,
  rankedColor,
  type ChartTheme,
  type FlowData,
  type FlowNode,
  type RankItem,
} from "@/shared/charts";
import type { Measure } from "@/shared/filters";
import { MEASURE } from "@/shared/format";
import { rankItems } from "@/shared/rankings";
import { modelItems, type Trend } from "@/shared/summary";

/** Project distribution, largest first; the colour says how much, the name which one. */
export function projectItems(overview: Overview, measure: Measure, theme: ChartTheme): RankItem[] {
  return rankItems(
    overview.projects,
    { pick: MEASURE[measure].pick, coloring: "category", noun: "projects" },
    theme,
  ).map((item, rank) => ({ ...item, color: rankedColor(theme, rank) }));
}

/** A model's own name; the maker's is left out where there is little room. */
export const shortModelName = (label: string) => label.replace(/^Claude /, "");

/** Sessions per day. A session belongs to several applications, so it is one series. */
export function sessionsTrend(
  daily: readonly ActivityDay[],
  today: string,
  theme: ChartTheme,
): Trend {
  const values = daily.map((d) => d.sessions);
  const past = daily.filter((d) => d.date <= today);
  return {
    dates: daily.map((d) => d.date),
    series: [{ name: "Sessions", color: theme.data[0] ?? theme.accent, values }],
    totals: values,
    average: past.length === 0 ? null : past.reduce((sum, d) => sum + d.sessions, 0) / past.length,
  };
}

/** The share of each day's input that came from the cache; days without input are left out. */
export function cacheHitTrend(days: readonly TokenMixPoint[]): number[] {
  return days
    .map((d) => ({ input: d.total - d.output, hits: d.cacheRead }))
    .filter(({ input }) => input > 0)
    .map(({ input, hits }) => hits / input);
}

/** The period's tokens by kind, in the order a request uses them. */
export function tokenKinds(days: readonly TokenMixPoint[]) {
  const total = (pick: (d: TokenMixPoint) => number) => days.reduce((sum, d) => sum + pick(d), 0);
  return [
    { label: "Cache reads", value: total((d) => d.cacheRead) },
    { label: "Cache writes", value: total((d) => d.cacheWrite) },
    { label: "Input (uncached)", value: total((d) => d.inputUncached) },
    { label: "Output", value: total((d) => d.output) },
  ];
}

/** More models than this would leave ribbons too thin to follow. */
const FLOW_MODELS = 6;

/** Which applications use which models, in tokens; the models have their colour in the mix. */
export function tokenFlow(
  matrix: Models["modelByApp"],
  overview: Overview,
  theme: ChartTheme,
): FlowData {
  const appColor = appColors(
    theme,
    overview.apps.map((app) => app.key),
  );
  const modelColor = new Map(modelItems(overview, "tokens", theme).map((i) => [i.key, i.color]));
  const from: FlowNode[] = matrix.columns.map((app) => ({
    label: app.label,
    color: appColor.get(app.key) ?? theme.other,
  }));
  const named = matrix.rows.length > FLOW_MODELS ? FLOW_MODELS - 1 : matrix.rows.length;
  const to: FlowNode[] = matrix.rows.slice(0, named).map((model) => ({
    label: model.label,
    color: modelColor.get(model.key) ?? theme.other,
  }));
  const rest = matrix.rows.length - named;
  if (rest > 0) to.push({ label: `Other (${String(rest)} models)`, color: theme.other });

  const amount = (app: number, model: number) =>
    model < named
      ? (matrix.values[model]?.[app] ?? 0)
      : matrix.values.slice(named).reduce((sum, row) => sum + (row[app] ?? 0), 0);
  const links = from.flatMap((_, app) =>
    to.map((__, model) => ({ from: app, to: model, value: amount(app, model) })),
  );
  return { from, to, links: links.filter((link) => link.value > 0) };
}
