/**
 * Aggregations over the synthetic dataset, shaped like the core's responses. They exist
 * only to feed the UI realistic data in development and tests; product numbers always
 * come from the Rust analytics engine.
 */
import type { Kpi, Measures, RankRow, Scope, SessionRow } from "@veyra/contracts";

import { addDays, daysInclusive } from "../../filters/dates";
import { fixtureLabel, type FixtureEvent, type FixtureSession } from "./dataset";

export const IDLE_MS = 300_000;

export interface Flat {
  session: FixtureSession;
  event: FixtureEvent;
}

/** Every real UTC offset is a multiple of 15 minutes, so a local day never splits one. */
const BUCKET_MS = 900_000;
const formatters = new Map<string, Intl.DateTimeFormat>();
const days = new Map<string, string>();

/** The local day (`YYYY-MM-DD`) of an instant, with formatters and results cached. */
export function localDay(at: number, timeZone: string): string {
  const key = `${timeZone}|${String(Math.floor(at / BUCKET_MS))}`;
  const known = days.get(key);
  if (known !== undefined) return known;
  let formatter = formatters.get(timeZone);
  if (formatter === undefined) {
    formatter = new Intl.DateTimeFormat("en-CA", {
      timeZone,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
    });
    formatters.set(timeZone, formatter);
  }
  const day = formatter.format(at);
  days.set(key, day);
  return day;
}

export function localHourWeekday(at: number, timeZone: string): { weekday: number; hour: number } {
  const parts = new Intl.DateTimeFormat("en-US", {
    timeZone,
    weekday: "short",
    hour: "numeric",
    hourCycle: "h23",
  }).formatToParts(at);
  const weekday = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].indexOf(
    parts.find((p) => p.type === "weekday")?.value ?? "Mon",
  );
  return { weekday, hour: Number(parts.find((p) => p.type === "hour")?.value ?? 0) };
}

export const tokensOf = (e: FixtureEvent): number =>
  e.input + e.cacheRead + e.cacheWrite + e.output;

/** Measures whose cost is known: every fixture model has a price. */
export type PricedMeasures = Measures & { costNanoUsd: number };

export function measuresOf(events: readonly FixtureEvent[]): PricedMeasures {
  return events.reduce<PricedMeasures>(
    (m, e) => ({
      tokens: m.tokens + tokensOf(e),
      costNanoUsd: m.costNanoUsd + e.costNanoUsd,
      requests: m.requests + 1,
    }),
    { tokens: 0, costNanoUsd: 0, requests: 0 },
  );
}

/** Cost per million output tokens, `null` without output. */
export function costPerMillionOutput(events: readonly FixtureEvent[]): number | null {
  const output = events.reduce((n, e) => n + e.output, 0);
  return output === 0 ? null : Math.round((measuresOf(events).costNanoUsd * 1e6) / output);
}

/** Events in `[start, end]` (local days) matching the scope's filters. */
export function select(flat: readonly Flat[], scope: Scope, start: string, end: string): Flat[] {
  const f = scope.filters;
  const allowed = (list: string[], value: string) => list.length === 0 || list.includes(value);
  return flat.filter(({ session, event }) => {
    const day = localDay(event.at, scope.timeZone);
    return (
      day >= start &&
      day <= end &&
      allowed(f.models, event.model) &&
      allowed(f.providers, event.provider) &&
      allowed(f.apps, session.app) &&
      allowed(f.interfaces, session.interface) &&
      allowed(f.projects, String(session.project.id))
    );
  });
}

/** The comparison range: the same number of days immediately before. */
export function previousRange(start: string, end: string): { start: string; end: string } {
  const length = daysInclusive(start, end);
  return { start: addDays(start, -length), end: addDays(end, -length) };
}

/** The time covered by at least one of the intervals. */
function unionLength(intervals: readonly (readonly [number, number])[]): number {
  let length = 0;
  let covered = -Infinity;
  for (const [from, to] of [...intervals].sort((a, b) => a[0] - b[0])) {
    length += Math.max(0, to - Math.max(from, covered));
    covered = Math.max(covered, to);
  }
  return length;
}

/** Distinct sessions, their union of capped gaps, and the time from first to last request. */
export function activity(flat: readonly Flat[]): {
  sessions: number;
  activeMs: number;
  wallMs: number;
} {
  const bySession = new Map<number, number[]>();
  for (const { session, event } of flat) {
    const times = bySession.get(session.id) ?? [];
    times.push(event.at);
    bySession.set(session.id, times);
  }
  const intervals: [number, number][] = [];
  const spans: [number, number][] = [];
  for (const times of bySession.values()) {
    times.sort((a, b) => a - b);
    spans.push([times[0] ?? 0, times.at(-1) ?? 0]);
    for (let i = 1; i < times.length; i += 1) {
      const from = times[i - 1] ?? 0;
      intervals.push([from, from + Math.min((times[i] ?? 0) - from, IDLE_MS)]);
    }
  }
  return {
    sessions: bySession.size,
    activeMs: unionLength(intervals),
    wallMs: unionLength(spans),
  };
}

/** A KPI; the change is undefined when either value is unknown or the previous is zero. */
export function kpi(value: number | null, previous: number | null, definition: string): Kpi {
  return {
    value,
    previous,
    change:
      value === null || previous === null || previous === 0 ? null : (value - previous) / previous,
    accuracy: value === null ? null : "exact",
    definition,
  };
}

/** What a group of usage is called: its filter key, its label and, for models, a provider. */
export interface Named {
  key: string;
  label: string;
  provider: string | null;
}

export interface Group extends Named {
  events: FixtureEvent[];
}

/** Identifies a group. A model served by two providers is two groups, like the core's. */
const groupId = ({ key, provider }: Pick<RankRow, "key" | "provider">) =>
  provider === null ? (key ?? "") : `${provider}/${key ?? ""}`;

/** Groups events by what `describe` says they belong to, by the group's id. */
export function groupBy(
  selected: readonly Flat[],
  describe: (f: Flat) => Named,
): Map<string, Group> {
  const groups = new Map<string, Group>();
  for (const f of selected) {
    const named = describe(f);
    const id = groupId(named);
    const group = groups.get(id);
    if (group === undefined) groups.set(id, { ...named, events: [f.event] });
    else group.events.push(f.event);
  }
  return groups;
}

/** Groups by an amount, largest first; equal ones by id, like the core's. */
export function largestFirst<T extends Pick<RankRow, "key" | "provider">>(
  groups: Iterable<T>,
  amount: (group: T) => number,
): T[] {
  return [...groups].sort((a, b) => amount(b) - amount(a) || (groupId(a) < groupId(b) ? -1 : 1));
}

/** Top `n` groups by a measure (tokens unless given) plus an exact "Other". */
export function rank(
  groups: Map<string, Group>,
  n: number,
  scopeTotal: number,
  pick: (m: PricedMeasures) => number = (m) => m.tokens,
): RankRow[] {
  const rows = largestFirst(
    [...groups.values()].map((g) => ({ ...g, measures: measuresOf(g.events) })),
    (g) => pick(g.measures),
  );
  const share = (m: PricedMeasures) => (scopeTotal === 0 ? 0 : pick(m) / scopeTotal);
  const top: RankRow[] = rows.slice(0, n).map((r) => ({
    key: r.key,
    label: r.label,
    provider: r.provider,
    measures: r.measures,
    share: share(r.measures),
    groupCount: 1,
    isOther: false,
  }));
  const rest = rows.slice(n);
  if (rest.length > 0) {
    const measures = measuresOf(rest.flatMap((r) => r.events));
    top.push({
      key: null,
      label: "Other",
      provider: null,
      measures,
      share: share(measures),
      groupCount: rest.length,
      isOther: true,
    });
  }
  return top;
}

export function sessionRow(session: FixtureSession, events: readonly FixtureEvent[]): SessionRow {
  const times = events.map((e) => e.at).sort((a, b) => a - b);
  const flat = events.map((event) => ({ session, event }));
  return {
    id: session.id,
    key: session.key,
    app: session.app,
    project: session.project,
    models: [...new Set(events.map((e) => e.model))].sort().map(fixtureLabel),
    isSubagent: session.parentId !== null,
    parentId: session.parentId,
    startedAt: times[0] ?? 0,
    endedAt: times.at(-1) ?? 0,
    activeMs: activity(flat).activeMs,
    events: events.length,
    measures: measuresOf(events),
    unpricedRequests: 0,
    costAssumptions: false,
    accuracy: "exact",
  };
}

/** Events grouped by session, in the order given. */
export function bySession(flat: readonly Flat[]): Map<number, Flat[]> {
  const sessions = new Map<number, Flat[]>();
  for (const f of flat) {
    const list = sessions.get(f.session.id) ?? [];
    list.push(f);
    sessions.set(f.session.id, list);
  }
  return sessions;
}
