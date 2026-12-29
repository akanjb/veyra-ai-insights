/** What caching saved and cost in the synthetic dataset, at each model's prices. */
import { costParts, type FixtureEvent } from "./dataset";

export interface CacheTotals {
  input: number;
  read: number;
  write: number;
  /** What the reads would have cost more as ordinary input, in nano-USD. */
  saving: number;
  /** What the writes cost more than ordinary input, in nano-USD. */
  overhead: number;
}

export function cacheTotals(events: readonly FixtureEvent[]): CacheTotals {
  const totals: CacheTotals = { input: 0, read: 0, write: 0, saving: 0, overhead: 0 };
  for (const e of events) {
    const paid = costParts(e, e.model);
    const asInput = (tokens: number) =>
      costParts({ input: tokens, cacheRead: 0, cacheWrite: 0, output: 0 }, e.model).input;
    totals.input += e.input + e.cacheRead + e.cacheWrite;
    totals.read += e.cacheRead;
    totals.write += e.cacheWrite;
    totals.saving += asInput(e.cacheRead) - paid.cacheRead;
    totals.overhead += paid.cacheWrite - asInput(e.cacheWrite);
  }
  return totals;
}

export const netCacheBenefit = (t: CacheTotals) => t.saving - t.overhead;
