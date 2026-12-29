/**
 * Maps the Cost response to chart inputs. Pure: no React, and no formulas beyond
 * selecting and arranging what the core computed. The three cost kinds are only ever
 * shown side by side; nothing here adds one kind to another (ADR-004).
 */
import type {
  BreakdownDimension,
  BudgetLevel,
  BudgetStatus,
  Cost,
  CostBreakdown,
  CostKpis,
  Waterfall,
} from "@veyra/contracts";

import {
  modelColors,
  modelKey,
  otherColor,
  type ChartTheme,
  type LineSeries,
  type RankItem,
  type SharePart,
  type ShareRow,
  type Threshold,
  type TrendSeries,
  type WaterfallBar,
} from "@/shared/charts";
import type { DimensionKey } from "@/shared/filters";
import { rankItems, type RankColoring } from "@/shared/rankings";

/** How each tile reads and formats its number. */
export type TileFormat = "estimate" | "recorded" | "ratio";

export const TILES: readonly { key: keyof CostKpis; label: string; format: TileFormat }[] = [
  { key: "apiEquivalentNanoUsd", label: "API-equivalent cost", format: "estimate" },
  { key: "subscriptionSpendNanoUsd", label: "Subscription spend", format: "recorded" },
  { key: "actualChargeNanoUsd", label: "Actual charges", format: "recorded" },
  { key: "pricingCoverage", label: "Pricing coverage", format: "ratio" },
  { key: "costPerRequestNanoUsd", label: "Cost per request", format: "estimate" },
  { key: "costPerMillionOutputNanoUsd", label: "Cost per 1M output", format: "estimate" },
];

/** How each breakdown is labelled, coloured and filtered. */
export const BREAKDOWN: Readonly<
  Partial<
    Record<
      BreakdownDimension,
      { label: string; noun: string; coloring: RankColoring; filter: DimensionKey }
    >
  >
> = {
  model: { label: "Model", noun: "models", coloring: "model", filter: "models" },
  provider: { label: "Provider", noun: "providers", coloring: "category", filter: "providers" },
  app: { label: "Application", noun: "applications", coloring: "category", filter: "apps" },
  project: { label: "Project", noun: "projects", coloring: "category", filter: "projects" },
};

/** What there is to show: costs, usage none of which has a price, or no usage. */
export function costState(cost: Cost): "priced" | "unpriced" | "unused" {
  if (cost.kpis.pricingCoverage.value === null) return "unused";
  return cost.kpis.apiEquivalentNanoUsd.value === null ? "unpriced" : "priced";
}

/** The models with usage but no published price, by name. */
export function unpricedModels(cost: Cost): string[] {
  const rows = breakdownOf(cost, "model")?.rows ?? [];
  return rows.filter((r) => r.measures.costNanoUsd === null && !r.isOther).map((r) => r.label);
}

/**
 * The value framing (03-ux.md §4): subscription spend beside what the same usage would
 * cost at API rates, as a comparison and never as a total. `null` without subscriptions.
 */
export function valueFraming(cost: Cost): { subscription: number; apiEquivalent: number } | null {
  const subscription = cost.kpis.subscriptionSpendNanoUsd.value ?? 0;
  if (subscription <= 0) return null;
  return { subscription, apiEquivalent: cost.kpis.apiEquivalentNanoUsd.value ?? 0 };
}

/** Daily cost bars with the running total on its own axis. */
export function dailyInput(cost: Cost, theme: ChartTheme) {
  const bars: TrendSeries = {
    name: "API-equivalent cost",
    color: theme.data[0] ?? theme.accent,
    values: cost.daily.map((d) => d.apiEquivalentNanoUsd),
  };
  const running: TrendSeries = {
    name: "Running total",
    color: theme.text,
    values: cost.daily.map((d) => d.cumulativeNanoUsd),
  };
  return { dates: cost.daily.map((d) => d.date), series: [bars], overlay: running };
}

/** The running total of this period and of the previous one, day by day. */
export function cumulativeInput(cost: Cost, theme: ChartTheme) {
  const series: LineSeries[] = [
    {
      name: "This period",
      color: theme.data[0] ?? theme.accent,
      values: cost.daily.map((d) => d.cumulativeNanoUsd),
    },
    {
      name: "Previous period",
      color: theme.subtle,
      values: cost.daily.map((d) => d.previousCumulativeNanoUsd),
      dashed: true,
    },
  ];
  return { dates: cost.daily.map((d) => d.date), series };
}

/** Budgets that cover the usage the outlook shows, drawn as threshold lines on it. */
function budgetLines(budgets: readonly BudgetStatus[], theme: ChartTheme): Threshold[] {
  return budgets
    .filter((b) => b.matchesScope)
    .map((b) => ({ label: b.label, value: b.limitNanoUsd, color: theme.danger }));
}

/** Month to date (solid), the projection to month end (dashed) and the budget lines. */
export function outlookInput(cost: Cost, theme: ChartTheme) {
  const { month } = cost;
  const series: LineSeries[] = [
    {
      name: "Month to date",
      color: theme.data[0] ?? theme.accent,
      values: month.days.map((d) => d.cumulativeNanoUsd),
    },
    {
      name: "Projection",
      color: theme.data[0] ?? theme.accent,
      values: month.days.map((d) => d.projectedNanoUsd),
      dashed: true,
    },
  ];
  return {
    dates: month.days.map((d) => d.date),
    series,
    thresholds: budgetLines(cost.budgets, theme),
  };
}

export function breakdownOf(cost: Cost, dimension: BreakdownDimension): CostBreakdown | undefined {
  return cost.breakdowns.find((b) => b.dimension === dimension);
}

/** A breakdown's rows as chart items by cost, "Other" last. */
export function breakdownItems(breakdown: CostBreakdown, theme: ChartTheme): RankItem[] {
  const meta = BREAKDOWN[breakdown.dimension];
  return rankItems(
    breakdown.rows,
    {
      pick: (m) => m.costNanoUsd,
      coloring: meta?.coloring ?? "category",
      noun: meta?.noun ?? "groups",
    },
    theme,
  );
}

/** Whether any of the cost is for web searches; few people have any. */
function hasSearches(cost: Cost): boolean {
  return cost.composition.some((m) => m.webSearch.nanoUsd > 0);
}

/**
 * The token kinds cost divides into, in the Usage page's colours, and web searches when
 * there were any.
 */
export function compositionParts(cost: Cost, theme: ChartTheme): SharePart[] {
  const color = (slot: number) => theme.data[slot] ?? theme.accent;
  return [
    { name: "Input (uncached)", color: color(2) },
    { name: "Cache reads", color: color(6) },
    { name: "Cache writes", color: color(4) },
    { name: "Output", color: color(3) },
    ...(hasSearches(cost) ? [{ name: "Web searches", color: color(5) }] : []),
  ];
}

/** One row per group: its cost by token kind, aligned with {@link compositionParts}. */
export function compositionRows(cost: Cost): ShareRow[] {
  const searches = hasSearches(cost);
  return cost.composition.map((m) => {
    const parts = [
      m.input,
      m.cacheRead,
      m.cacheWrite,
      m.output,
      ...(searches ? [m.webSearch] : []),
    ];
    return {
      label: m.label,
      amounts: parts.map((p) => p.nanoUsd),
      shares: parts.map((p) => p.share),
    };
  });
}

/** Effective rates as dots, in the core's order (highest first), in model colours. */
export function rateItems(cost: Cost, theme: ChartTheme): RankItem[] {
  const colors = modelColors(
    theme,
    cost.rates
      .filter((r) => r.key !== null)
      .map((r) => ({ id: r.key ?? "", provider: r.provider })),
  );
  return cost.rates.map((r) => ({
    key: r.key,
    label: r.label,
    value: r.costPerMillionOutputNanoUsd,
    share: 0,
    color:
      (r.key === null ? undefined : colors.get(modelKey({ id: r.key, provider: r.provider }))) ??
      otherColor(theme),
  }));
}

/** The previous total, each change, and the current total. */
export function waterfallBars(waterfall: Waterfall, theme: ChartTheme): WaterfallBar[] {
  const rise = theme.data[0] ?? theme.accent;
  const fall = theme.data[1] ?? theme.accent;
  return [
    {
      label: "Previous period",
      value: waterfall.previousNanoUsd,
      kind: "total",
      color: theme.subtle,
    },
    ...waterfall.steps.map((s) => ({
      label: s.isOther ? `Other (${String(s.groupCount)})` : s.label,
      value: s.changeNanoUsd,
      kind: "change" as const,
      color: s.changeNanoUsd >= 0 ? rise : fall,
    })),
    { label: "This period", value: waterfall.currentNanoUsd, kind: "total", color: theme.text },
  ];
}

/** How far a budget is used (0–1, capped at 1 for the meter). */
export function budgetUse(budget: BudgetStatus): number {
  if (budget.limitNanoUsd <= 0) return 0;
  return Math.min(1, budget.monthToDateNanoUsd / budget.limitNanoUsd);
}

/** The words for a budget level; colour is never the only signal. */
export const LEVEL_LABEL: Readonly<Record<BudgetLevel, string>> = {
  within: "Within budget",
  warning: "Near the limit",
  over: "Over budget",
};
