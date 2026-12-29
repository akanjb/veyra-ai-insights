/** How a group's cost divides into its token kinds, for the sample Cost page. */
import type { CostMix } from "@veyra/contracts";

import { measuresOf, tokensOf } from "./aggregate";
import type { FixtureEvent } from "./dataset";

/** Each event's cost split over its token kinds in proportion to the tokens. */
export function mix(
  label: string,
  key: string | null,
  provider: string | null,
  events: FixtureEvent[],
) {
  const whole = measuresOf(events).costNanoUsd;
  const part = (pick: (e: FixtureEvent) => number) => {
    const nanoUsd = Math.round(
      events.reduce((n, e) => n + (e.costNanoUsd * pick(e)) / Math.max(tokensOf(e), 1), 0),
    );
    return { nanoUsd, share: whole === 0 ? 0 : nanoUsd / whole };
  };
  return {
    key,
    label,
    provider,
    input: part((e) => e.input),
    cacheRead: part((e) => e.cacheRead),
    cacheWrite: part((e) => e.cacheWrite),
    output: part((e) => e.output),
    webSearch: part(() => 0),
  } satisfies CostMix;
}
