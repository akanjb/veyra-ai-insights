/** How a group's cost divides into its token kinds, for the sample Cost page. */
import type { CostMix } from "@veyra/contracts";

import { measuresOf, type Named } from "./aggregate";
import { costParts, type CostParts, type FixtureEvent } from "./dataset";

/** Each kind of token at its price, with its share of the group's cost. */
export function mix(
  { key, label, provider }: Omit<Named, "key"> & { key: string | null },
  events: readonly FixtureEvent[],
): CostMix {
  const whole = measuresOf(events).costNanoUsd;
  const part = (kind: keyof CostParts) => {
    const nanoUsd = events.reduce((n, e) => n + costParts(e, e.model)[kind], 0);
    return { nanoUsd, share: whole === 0 ? 0 : nanoUsd / whole };
  };
  return {
    key,
    label,
    provider,
    input: part("input"),
    cacheRead: part("cacheRead"),
    cacheWrite: part("cacheWrite"),
    output: part("output"),
    webSearch: { nanoUsd: 0, share: 0 },
  };
}
