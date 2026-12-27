/** Source health in plain language, and its indicator: the single definition of both. */
import type { SourceSummary } from "@veyra/contracts";

import { fmt } from "@/shared/format";
import { cn } from "@/shared/ui";

export type HealthTone = "ok" | "warn" | "off";

/** Enabled sources are read every few minutes while the app runs. */
const STALE_AFTER_MS = 24 * 60 * 60_000;

export function health(
  source: SourceSummary,
  now: number = Date.now(),
): { label: string; tone: HealthTone } {
  if (!source.enabled) return { label: "Not enabled", tone: "off" };
  if (source.lastError !== null) return { label: "Last scan failed", tone: "warn" };
  if (source.lastSuccessAt === null) return { label: "Reading for the first time", tone: "off" };
  const read = fmt.ago(source.lastSuccessAt, now);
  return now - source.lastSuccessAt > STALE_AFTER_MS
    ? { label: `Last read ${read}`, tone: "warn" }
    : { label: `Up to date · ${read}`, tone: "ok" };
}

/**
 * The health of several sources together: nothing enabled, any problem, a first read that
 * is not over yet (so the numbers are still growing), or all well.
 */
export function overallHealth(sources: readonly SourceSummary[]): {
  label: string;
  tone: HealthTone;
} {
  const enabled = sources.filter((s) => s.enabled);
  if (enabled.length === 0) return { label: "No sources enabled", tone: "off" };
  const count = `${String(enabled.length)} ${enabled.length === 1 ? "source" : "sources"}`;
  const tones = enabled.map((s) => health(s).tone);
  if (tones.includes("warn")) return { label: `${count} · needs attention`, tone: "warn" };
  if (tones.includes("off")) return { label: `${count} · first read in progress`, tone: "off" };
  return { label: count, tone: "ok" };
}

const TONE_CLASS: Readonly<Record<HealthTone, string>> = {
  ok: "bg-success",
  warn: "bg-warning",
  off: "bg-gray-6",
};

/** A status dot; the surrounding text always states the tone in words. */
export function HealthDot({ tone }: { tone: HealthTone }) {
  return <span className={cn("size-2 shrink-0 rounded-full", TONE_CLASS[tone])} aria-hidden />;
}
