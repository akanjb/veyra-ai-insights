/** What caching saved and cost in the synthetic dataset. */
import type { FixtureEvent } from "./dataset";

/** Fixture prices per token, in nano-USD: input, cache read and 5-minute cache write. */
const INPUT_NANO = 3_000;
const READ_NANO = 300;
const WRITE_NANO = 3_750;

export interface CacheTotals {
  input: number;
  read: number;
  write: number;
}

export function cacheTotals(events: readonly FixtureEvent[]): CacheTotals {
  return events.reduce<CacheTotals>(
    (t, e) => ({
      input: t.input + e.input + e.cacheRead + e.cacheWrite,
      read: t.read + e.cacheRead,
      write: t.write + e.cacheWrite,
    }),
    { input: 0, read: 0, write: 0 },
  );
}

export const cacheSaving = (t: CacheTotals) => t.read * (INPUT_NANO - READ_NANO);
export const cacheOverhead = (t: CacheTotals) => t.write * (WRITE_NANO - INPUT_NANO);
export const netCacheBenefit = (t: CacheTotals) => cacheSaving(t) - cacheOverhead(t);
