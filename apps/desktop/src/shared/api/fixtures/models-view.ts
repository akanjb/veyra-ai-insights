/**
 * The Models & Providers response built from the synthetic dataset, shaped like the
 * core's. Only for development and UI tests: product numbers always come from the Rust
 * analytics engine.
 */
import type { Labelled, Matrix, ModelRow, Models, Scope } from "@veyra/contracts";

import {
  costPerMillionOutput,
  groupBy,
  largestFirst,
  localDay,
  measuresOf,
  select,
  tokensOf,
  type Flat,
  type Group,
} from "./aggregate";
import { fixtureLabel, type FixtureEvent } from "./dataset";
import { KEYS, daysOf } from "./views";

const TOP_MODELS = 12;

const totalOf = (events: readonly FixtureEvent[]) => events.reduce((n, e) => n + tokensOf(e), 0);

/** The groups of a dimension by tokens, largest first. */
const ranked = (selected: readonly Flat[], dimension: "model" | "provider" | "app") =>
  largestFirst(groupBy(selected, KEYS[dimension]).values(), (g) => totalOf(g.events));

const labelled = (groups: readonly Group[]): Labelled[] =>
  groups.map(({ key, label }) => ({ key, label }));

/** Tokens of each group by application. */
function matrix(rows: readonly Group[], columns: readonly Group[]): Matrix {
  return {
    rows: labelled(rows),
    columns: labelled(columns),
    values: rows.map((row) => {
      const own = new Set(row.events);
      return columns.map((column) => totalOf(column.events.filter((e) => own.has(e))));
    }),
  };
}

function modelRow(
  { key, label, provider, events }: Group,
  dayOf: (at: number) => string,
): ModelRow {
  const m = measuresOf(events);
  const input = events.reduce((n, e) => n + e.input + e.cacheRead + e.cacheWrite, 0);
  const read = events.reduce((n, e) => n + e.cacheRead, 0);
  const days = events.map((e) => dayOf(e.at)).sort();
  return {
    key,
    label,
    provider,
    providerLabel: provider === null ? "Unknown provider" : fixtureLabel(provider).label,
    measures: m,
    costPerMillionOutputNanoUsd: costPerMillionOutput(events),
    cacheHitRatio: input === 0 ? null : read / input,
    pricingCoverage: 1,
    firstDay: days[0] ?? "",
    lastDay: days.at(-1) ?? "",
  };
}

export function models(flat: readonly Flat[], scope: Scope): Models {
  const selected = select(flat, scope, scope.start, scope.end);
  const dates = daysOf(scope.start, scope.end);
  // Each event's local day, computed once: formatting a date is the expensive part.
  const days = new Map(selected.map((f) => [f.event.at, localDay(f.event.at, scope.timeZone)]));
  const dayOf = (at: number) => days.get(at) ?? localDay(at, scope.timeZone);
  const byModel = ranked(selected, "model");
  const byProvider = ranked(selected, "provider");
  const byApp = ranked(selected, "app");
  const top = byModel.slice(0, TOP_MODELS);
  const perDay = (events: readonly FixtureEvent[]) => {
    const totals = new Map<string, number>();
    for (const e of events) totals.set(dayOf(e.at), (totals.get(dayOf(e.at)) ?? 0) + tokensOf(e));
    return dates.map((date) => totals.get(date) ?? 0);
  };
  const providerDays = byProvider.map((g) => perDay(g.events));
  return {
    accuracy: selected.length > 0 ? "exact" : null,
    dates,
    providers: labelled(byProvider),
    providerShare: dates.map((date, day) => {
      const total = providerDays.reduce((n, series) => n + (series[day] ?? 0), 0);
      return {
        date,
        shares: providerDays.map((series) => (total === 0 ? 0 : (series[day] ?? 0) / total)),
      };
    }),
    leaderboard: byModel.map((g) => modelRow(g, dayOf)),
    apps: labelled(byApp),
    providerByApp: matrix(byProvider, byApp),
    modelByApp: matrix(top, byApp),
    timeline: top.map(({ events, ...named }) => ({
      ...named,
      tokens: perDay(events),
      total: totalOf(events),
    })),
    rateDefinition: "Fixture: cost per million output tokens.",
  };
}
