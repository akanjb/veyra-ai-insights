/**
 * The what-if response built from the synthetic dataset, shaped like the core's: each
 * model's tokens priced at another fixture model's rates. Only for development
 * and UI tests.
 */
import type { Scope, WhatIf, WhatIfChoice, WhatIfRow } from "@veyra/contracts";

import { ApiCallError } from "../api-errors";
import { groupBy, largestFirst, measuresOf, select, type Flat, type Group } from "./aggregate";
import { FIXTURE_MODELS, costOf, costParts, fixtureLabel } from "./dataset";
import { KEYS } from "./views";

/** What is assumed for a model with higher prices for long prompts. */
const BASE_RATE_USED =
  "The size of each prompt was not reported, so long-prompt price tiers could not apply and the base rate was used.";
const TIERED: ReadonlySet<string> = new Set(["claude-haiku-5-5"]);

const relative = (current: number, repriced: number) =>
  current === 0 ? null : (repriced - current) / current;

const CHOICES: WhatIfChoice[] = FIXTURE_MODELS.map(([id, provider]) => ({
  model: fixtureLabel(id),
  provider: fixtureLabel(provider),
}));

/** One model's tokens and cost, and the same tokens at the target's prices. */
function row({ events, ...named }: Group, target: string): WhatIfRow {
  const { tokens, costNanoUsd: current } = measuresOf(events);
  const repriced = events.reduce((n, e) => n + costOf(costParts(e, target)), 0);
  return {
    ...named,
    tokens,
    currentNanoUsd: current,
    repricedNanoUsd: repriced,
    change: relative(current, repriced),
  };
}

export function whatIf(flat: readonly Flat[], scope: Scope, model: string | null): WhatIf {
  const definition =
    "The tokens each model used in the period, priced at another model's current published rates at the standard service tier, beside their API-equivalent cost.";
  if (model === null) return { choices: CHOICES, comparison: null, definition };
  const choice = CHOICES.find((c) => c.model.key === model);
  if (choice === undefined) {
    throw new ApiCallError("get_what_if", {
      kind: "validation",
      message: `model "${model}" has no current published price`,
    });
  }
  const selected = select(flat, scope, scope.start, scope.end);
  const rows = largestFirst(
    [...groupBy(selected, KEYS.model).values()].map((group) => row(group, model)),
    (r) => r.currentNanoUsd,
  );
  const current = rows.reduce((t, r) => t + r.currentNanoUsd, 0);
  const repriced = rows.reduce((t, r) => t + r.repricedNanoUsd, 0);
  return {
    choices: CHOICES,
    comparison: {
      target: choice,
      currentNanoUsd: current,
      repricedNanoUsd: repriced,
      change: relative(current, repriced),
      tokensCompared: rows.reduce((t, r) => t + r.tokens, 0),
      tokensLeftOut: 0,
      rows,
      assumptions: TIERED.has(model) && rows.length > 0 ? [BASE_RATE_USED] : [],
    },
    definition,
  };
}
