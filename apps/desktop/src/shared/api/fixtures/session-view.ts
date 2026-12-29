/** One session of the synthetic dataset, shaped like the core's response. */
import type { SessionDetail } from "@veyra/contracts";

import { ApiCallError } from "../api-errors";
import { bySession, sessionRow, tokensOf, type Flat } from "./aggregate";
import { fixtureLabel } from "./dataset";

/** A session as the other pages show it: in its project of now, without deleted usage. */
export function sessionDetail(flat: readonly Flat[], id: number): SessionDetail {
  const stored = [...bySession(flat).values()].flatMap((own) =>
    own[0] === undefined ? [] : [{ session: own[0].session, events: own.map((f) => f.event) }],
  );
  const found = stored.find((s) => s.session.id === id);
  if (found === undefined) {
    throw new ApiCallError("get_session", {
      kind: "notFound",
      message: `session ${String(id)} does not exist`,
    });
  }
  return {
    session: sessionRow(found.session, found.events),
    events: found.events.map((e) => ({
      at: e.at,
      provider: e.provider,
      model: fixtureLabel(e.model),
      tokens: {
        input: e.input,
        cacheRead: e.cacheRead,
        cacheWrite: e.cacheWrite,
        output: e.output,
        reasoning: e.reasoning,
        total: tokensOf(e),
      },
      costNanoUsd: e.costNanoUsd,
      accuracy: "exact",
      tools: e.tools,
    })),
    subagents: stored
      .filter((s) => s.session.parentId === id)
      .map((s) => sessionRow(s.session, s.events)),
  };
}
