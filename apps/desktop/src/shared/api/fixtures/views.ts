/** Responses built from the synthetic dataset, shaped like the core's. */
import type {
  BreakdownDimension,
  CalendarDay,
  DailyPoint,
  Highlight,
  HourCell,
  Labelled,
  Overview,
  RankBy,
  RankRow,
  Scope,
  SessionList,
  SessionsRequest,
} from "@veyra/contracts";

import { addDays } from "../../filters/dates";
import {
  activity,
  groupBy,
  kpi,
  localDay,
  localHourWeekday,
  measuresOf,
  previousRange,
  rank,
  select,
  sessionRow,
  tokensOf,
  type Flat,
  type Group,
  type Named,
  type PricedMeasures,
} from "./aggregate";
import { cacheTotals, netCacheBenefit } from "./cache-figures";
import { fixtureLabel, type FixtureEvent } from "./dataset";

/** Keys with their display names, sorted by name (like the core). */
function labelled(keys: readonly string[]): Labelled[] {
  return keys.map(fixtureLabel).sort((a, b) => a.label.localeCompare(b.label));
}

export function daysOf(start: string, end: string): string[] {
  const days: string[] = [];
  for (let d = start; d <= end; d = addDays(d, 1)) days.push(d);
  return days;
}

/** How each dimension keys and names a group. */
export const KEYS: Readonly<Record<BreakdownDimension, (f: Flat) => Named>> = {
  model: (f) => ({ ...fixtureLabel(f.event.model), provider: f.event.provider }),
  provider: (f) => ({ ...fixtureLabel(f.event.provider), provider: null }),
  app: (f) => ({ ...fixtureLabel(f.session.app), provider: null }),
  interface: (f) => ({ ...fixtureLabel(f.session.interface), provider: null }),
  project: (f) => ({
    key: String(f.session.project.id),
    label: f.session.project.label,
    provider: null,
  }),
  device: () => ({ key: "", label: "This device", provider: null }),
};

/** Groups events by their local day. */
export function byLocalDay(selected: readonly Flat[], timeZone: string): Map<string, Group> {
  return groupBy(selected, (f) => ({
    key: localDay(f.event.at, timeZone),
    label: "",
    provider: null,
  }));
}

/** One period's headline values, `null` where nothing was reported (like the core). */
export function headline(period: readonly Flat[]) {
  const sums = measuresOf(period.map((f) => f.event));
  const act = activity(period);
  const read = period.reduce((n, f) => n + f.event.cacheRead, 0);
  const prompt = period.reduce(
    (n, f) => n + f.event.input + f.event.cacheRead + f.event.cacheWrite,
    0,
  );
  const reported = period.length > 0;
  return {
    tokens: reported ? sums.tokens : null,
    costNanoUsd: sums.costNanoUsd,
    requests: reported ? sums.requests : null,
    sessions: act.sessions,
    activeMs: act.activeMs,
    cacheHitRatio: prompt === 0 ? null : read / prompt,
  };
}

function kpis(selected: readonly Flat[], before: readonly Flat[] | null): Overview["kpis"] {
  const now = headline(selected);
  const then = before === null ? null : headline(before);
  return {
    tokens: kpi(now.tokens, then?.tokens ?? null, "Fixture: all prompt and output tokens."),
    costNanoUsd: {
      ...kpi(now.costNanoUsd, then?.costNanoUsd ?? null, "Fixture: API-equivalent cost."),
      accuracy: "estimated",
    },
    requests: kpi(now.requests, then?.requests ?? null, "Fixture: model API calls."),
    sessions: {
      ...kpi(now.sessions, then?.sessions ?? null, "Fixture: distinct sessions."),
      accuracy: selected.length > 0 ? "exact" : null,
    },
    activeMs: {
      ...kpi(now.activeMs, then?.activeMs ?? null, "Fixture: capped request gaps."),
      accuracy: null,
    },
    cacheHitRatio: kpi(
      now.cacheHitRatio,
      then?.cacheHitRatio ?? null,
      "Fixture: cache reads over prompt tokens.",
    ),
  };
}

function composition(hasData: boolean): Overview["composition"] {
  return {
    exact: hasData ? 1 : 0,
    providerReported: 0,
    partial: 0,
    estimated: 0,
    unsupported: 0,
    weakest: hasData ? "exact" : null,
    pricingCoverage: hasData ? 1 : null,
  };
}

/** Each day's usage by application, in the order of `apps`. */
function daily(selected: readonly Flat[], scope: Scope, apps: readonly Labelled[]): DailyPoint[] {
  const appOf = new Map(selected.map((f) => [f.event, f.session.app]));
  const byDay = byLocalDay(selected, scope.timeZone);
  return daysOf(scope.start, scope.end).map((date) => {
    const events = byDay.get(date)?.events ?? [];
    const values = apps.map(({ key }) => measuresOf(events.filter((e) => appOf.get(e) === key)));
    return { date, values, total: measuresOf(events) };
  });
}

/** The period's usage per day. The sample periods hold no days still to come. */
function dailyAverage(totals: PricedMeasures, days: number): PricedMeasures {
  return {
    tokens: Math.round(totals.tokens / days),
    costNanoUsd: Math.round(totals.costNanoUsd / days),
    requests: Math.round(totals.requests / days),
  };
}

/** New tokens apart from context read again from a cache; `null` without usage. */
function tokenSplit(selected: readonly Flat[]): Overview["tokenSplit"] {
  if (selected.length === 0) return null;
  const reread = selected.reduce((n, f) => n + f.event.cacheRead, 0);
  return { fresh: selected.reduce((n, f) => n + tokensOf(f.event), 0) - reread, reread };
}

/** The measure each ranking order reads. */
const RANKED: Readonly<Record<RankBy, (m: PricedMeasures) => number>> = {
  tokens: (m) => m.tokens,
  cost: (m) => m.costNanoUsd,
  requests: (m) => m.requests,
};

export function overview(flat: readonly Flat[], scope: Scope, rankBy: RankBy): Overview {
  const selected = select(flat, scope, scope.start, scope.end);
  const prev = previousRange(scope.start, scope.end);
  const before = scope.comparison === "previous" ? select(flat, scope, prev.start, prev.end) : null;
  const totals = measuresOf(selected.map((f) => f.event));
  const ranked = (groups: Parameters<typeof rank>[0], n: number, by: RankBy) =>
    rank(groups, n, RANKED[by](totals), RANKED[by]);
  const byModel = groupBy(selected, KEYS.model);
  const byProject = groupBy(selected, KEYS.project);
  const apps = labelled([...new Set(selected.map((f) => f.session.app))]);
  const days = daily(selected, scope, apps);
  const figures = kpis(selected, before);
  return {
    kpis: figures,
    composition: composition(selected.length > 0),
    apps,
    providers: labelled([...new Set(selected.map((f) => f.event.provider))]),
    daily: days,
    dailyAverage: dailyAverage(totals, days.length),
    tokenSplit: tokenSplit(selected),
    models: ranked(byModel, 8, rankBy),
    projects: ranked(byProject, 30, rankBy),
    calendar: calendar(flat, scope),
    hours: hours(selected, scope.timeZone),
    highlights: highlights(
      days,
      ranked(byModel, 8, "tokens"),
      ranked(byProject, 30, "tokens"),
      netCacheBenefit(cacheTotals(selected.map((f) => f.event))),
      figures.costNanoUsd.change,
    ),
  };
}

/** The first named row of a ranking with a share, like the core's. */
function leader(rows: readonly RankRow[]): RankRow | undefined {
  return rows.find((r) => !r.isOther && r.key !== null && r.share > 0);
}

/** Like the core's: busiest day, top model and project, cache saving, and change in cost. */
function highlights(
  days: readonly DailyPoint[],
  models: readonly RankRow[],
  projects: readonly RankRow[],
  cacheBenefit: number,
  costChange: number | null,
): Highlight[] {
  const found: Highlight[] = [];
  let busiest: { date: string; tokens: number } | null = null;
  for (const d of days) {
    const total = d.values.reduce((n, m) => n + m.tokens, 0);
    if (total > 0 && (busiest === null || total > busiest.tokens))
      busiest = { date: d.date, tokens: total };
  }
  if (busiest !== null) found.push({ kind: "busiestDay", ...busiest });
  const model = leader(models);
  if (model !== undefined)
    found.push({
      kind: "topModel",
      label: model.label,
      provider: model.provider,
      share: model.share,
    });
  const project = leader(projects);
  if (project !== undefined && project.key !== null)
    found.push({
      kind: "topProject",
      key: project.key,
      label: project.label,
      share: project.share,
    });
  if (cacheBenefit > 0) found.push({ kind: "cacheSaved", netNanoUsd: cacheBenefit });
  if (costChange !== null) found.push({ kind: "costChange", change: costChange });
  return found;
}

export function calendar(flat: readonly Flat[], scope: Scope): CalendarDay[] {
  const start = addDays(scope.end, -364);
  const totals = new Map<string, number>();
  for (const { event } of select(flat, scope, start, scope.end)) {
    const day = localDay(event.at, scope.timeZone);
    totals.set(day, (totals.get(day) ?? 0) + tokensOf(event));
  }
  return daysOf(start, scope.end).map((date) => ({ date, tokens: totals.get(date) ?? 0 }));
}

export function hours(selected: readonly Flat[], timeZone: string): HourCell[] {
  const grid = Array.from({ length: 7 }, () => Array<number>(24).fill(0));
  for (const { event } of selected) {
    const { weekday, hour } = localHourWeekday(event.at, timeZone);
    const row = grid[weekday];
    if (row !== undefined) row[hour] = (row[hour] ?? 0) + tokensOf(event);
  }
  return grid.flatMap((row, weekday) => row.map((tokens, hour) => ({ weekday, hour, tokens })));
}

type Row = SessionList["rows"][number];

const SORT_VALUE: Readonly<Record<SessionsRequest["sort"], (r: Row) => number>> = {
  lastActive: (r) => r.endedAt,
  tokens: (r) => r.measures.tokens,
  cost: (r) => r.measures.costNanoUsd ?? 0,
  events: (r) => r.events,
};

export function sessions(flat: readonly Flat[], request: SessionsRequest): SessionList {
  const selected = select(flat, request.scope, request.scope.start, request.scope.end);
  const bySession = new Map<number, { session: Flat["session"]; events: FixtureEvent[] }>();
  for (const { session, event } of selected) {
    const entry = bySession.get(session.id) ?? { session, events: [] };
    entry.events.push(event);
    bySession.set(session.id, entry);
  }
  const rows = [...bySession.values()].map((s) => sessionRow(s.session, s.events));
  const value = SORT_VALUE[request.sort];
  rows.sort((a, b) => value(b) - value(a) || b.id - a.id);
  const last = Math.max(0, Math.ceil(rows.length / request.pageSize) - 1);
  const page = Math.min(request.page, last);
  const from = page * request.pageSize;
  return { total: rows.length, page, rows: rows.slice(from, from + request.pageSize) };
}
