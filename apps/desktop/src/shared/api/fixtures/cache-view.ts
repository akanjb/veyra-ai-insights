/**
 * The Cache response built from the synthetic dataset, shaped like the core's. Only for
 * development and UI tests: product numbers always come from the Rust analytics engine.
 */
import type { Cache, CacheSession, RatioRow, Scope, TtlRow } from "@veyra/contracts";

import {
  bySession,
  groupBy,
  kpi,
  largestFirst,
  previousRange,
  select,
  type Flat,
} from "./aggregate";
import { cacheTotals, netCacheBenefit, type CacheTotals } from "./cache-figures";
import { fixtureLabel } from "./dataset";
import { KEYS, byLocalDay, daysOf } from "./views";

const ratio = (part: number, whole: number) => (whole === 0 ? null : part / whole);

function kpis(now: CacheTotals, then: CacheTotals | null, reported: boolean): Cache["kpis"] {
  const value = (pick: (t: CacheTotals) => number | null) => (reported ? pick(now) : null);
  const before = (pick: (t: CacheTotals) => number | null) => (then === null ? null : pick(then));
  const tile = (pick: (t: CacheTotals) => number | null, definition: string, money: boolean) => ({
    ...kpi(value(pick), before(pick), definition),
    ...(money ? { accuracy: "estimated" as const } : {}),
  });
  return {
    netBenefitNanoUsd: tile(netCacheBenefit, "Fixture: saving minus overhead.", true),
    grossSavingNanoUsd: tile((t) => t.saving, "Fixture: input-rate cost avoided by reads.", true),
    writeOverheadNanoUsd: tile((t) => t.overhead, "Fixture: extra cost of writes.", true),
    hitRatio: tile((t) => ratio(t.read, t.input), "Fixture: reads over input.", false),
    reuseRatio: tile((t) => ratio(t.read, t.write), "Fixture: reads per written token.", false),
  };
}

/** The groups of a dimension by a kind of token, largest first. */
function groupsBy(
  selected: readonly Flat[],
  dimension: "model" | "project",
  amount: (t: CacheTotals) => number,
) {
  const groups = [...groupBy(selected, KEYS[dimension]).values()];
  return largestFirst(
    groups.map(({ events, ...named }) => ({ ...named, t: cacheTotals(events) })),
    (g) => amount(g.t),
  );
}

function ratioRows(selected: readonly Flat[], dimension: "model" | "project"): RatioRow[] {
  return groupsBy(selected, dimension, (t) => t.input).map(({ key, label, provider, t }) => ({
    key,
    label,
    provider,
    hitRatio: ratio(t.read, t.input),
    inputTokens: t.input,
    cacheRead: t.read,
    isOther: false,
  }));
}

function ttlRows(selected: readonly Flat[]): TtlRow[] {
  return groupsBy(selected, "model", (t) => t.write)
    .filter(({ t }) => t.write > 0)
    .map(({ key, label, provider, t }) => ({
      key,
      label,
      provider,
      short: t.write,
      long: 0,
      unspecified: 0,
      reads: t.read,
    }));
}

function losses(selected: readonly Flat[]): CacheSession[] {
  return [...bySession(selected).values()]
    .map((flat) => {
      const session = flat[0]?.session;
      const t = cacheTotals(flat.map((f) => f.event));
      return { flat, session, t, net: netCacheBenefit(t) };
    })
    .filter((s) => s.session !== undefined && s.net < 0)
    .sort((a, b) => a.net - b.net)
    .slice(0, 10)
    .map(({ flat, session, t, net }) => ({
      id: session?.id ?? 0,
      app: "Claude Code",
      project: session?.project ?? null,
      models: [...new Set(flat.map((f) => f.event.model))].map(fixtureLabel),
      endedAt: Math.max(...flat.map((f) => f.event.at)),
      cacheWrite: t.write,
      cacheRead: t.read,
      reuseRatio: ratio(t.read, t.write),
      netBenefitNanoUsd: net,
    }));
}

export function cache(flat: readonly Flat[], scope: Scope): Cache {
  const selected = select(flat, scope, scope.start, scope.end);
  const prev = previousRange(scope.start, scope.end);
  const before = scope.comparison === "previous" ? select(flat, scope, prev.start, prev.end) : null;
  const byDay = byLocalDay(selected, scope.timeZone);
  const reported = selected.length > 0;
  return {
    kpis: kpis(
      cacheTotals(selected.map((f) => f.event)),
      before === null || before.length === 0 ? null : cacheTotals(before.map((f) => f.event)),
      reported,
    ),
    accuracy: reported ? "exact" : null,
    pricingCoverage: reported ? 1 : null,
    coverageDefinition: "Fixture: every model is priced.",
    daily: daysOf(scope.start, scope.end).map((date) => {
      const t = cacheTotals(byDay.get(date)?.events ?? []);
      return { date, reads: t.read, writes: t.write };
    }),
    byModel: ratioRows(selected, "model"),
    byProject: ratioRows(selected, "project"),
    writesByModel: ttlRows(selected),
    inefficient: losses(selected),
    inefficientDefinition: "Fixture: sessions whose writes cost more than their reads saved.",
  };
}
