/**
 * The sample client must answer like the core, or UI tests prove nothing. Both answer the
 * same requests over the same usage: this file writes both down in `usage.json`, the core's
 * test (`crates/veyra-app/tests/sample_client.rs`) answers them in `responses.json`, and
 * the sample client is compared with that here.
 *
 * After changing the usage or the requests: `pnpm test -u`, then run the core's test with
 * `UPDATE_SAMPLE_RESPONSES=1`.
 */
import type { CommandName, Scope, ScopeFilters } from "@veyra/contracts";
import { describe, expect, it } from "vitest";

import coreResponses from "../../../../../../tests/fixtures/sample-client/responses.json?raw";
import type { ApiClient, CommandRequest } from "../api-client";
import { FIXTURE_PROJECTS, generateSessions } from "./dataset";
import { createFixtureApiClient } from "./fixture-api-client";

/** Just after the days asked for, so both clients see the same complete month. */
const NOW = Date.UTC(2026, 11, 1);
const TIME_ZONE = "Asia/Kolkata";

/** Two weeks of sample usage, a few sessions of it through another provider. */
const sessions = generateSessions(NOW, 14).map((session) => ({
  ...session,
  events: session.events.map((event) =>
    session.id % 5 === 0 ? { ...event, provider: "openrouter" } : event,
  ),
}));

const filters = (changes: Partial<ScopeFilters> = {}): ScopeFilters => ({
  providers: [],
  models: [],
  apps: [],
  interfaces: [],
  projects: [],
  ...changes,
});

const week: Scope = {
  start: "2026-11-24",
  end: "2026-11-30",
  timeZone: TIME_ZONE,
  comparison: "previous",
  filters: filters(),
};
const narrowed: Scope = {
  ...week,
  timeZone: "America/New_York",
  comparison: "none",
  filters: filters({ interfaces: ["desktop"], models: ["claude-opus-5-5"] }),
};
/** A week before any usage. */
const empty: Scope = { ...week, start: "2026-10-01", end: "2026-10-07" };

interface Asked {
  command: CommandName;
  request: unknown;
}

const ask = <C extends CommandName>(command: C, request: CommandRequest<C>): Asked => ({
  command,
  request,
});

/** Every page that shows numbers, over one scope. */
const pages = (scope: Scope): Asked[] => [
  ask("get_overview", { scope, rankBy: "tokens" }),
  ask("get_usage", { scope }),
  ask("get_cost", { scope }),
  ask("get_cost_assumptions", { scope }),
  ask("get_what_if", { scope, model: "claude-haiku-5-5" }),
  ask("get_cache", { scope }),
  ask("get_models", { scope }),
  ask("get_activity", { scope }),
  ask("get_tools", { scope }),
  ask("list_projects", { scope }),
  ask("get_project", { scope, id: 1, rankBy: "cost" }),
  ask("list_sessions", { scope, sort: "tokens", page: 0, pageSize: 10 }),
];

const plain = { dropPaths: false, hashProjectNames: false };
const exportOf = (preset: CommandRequest<"preview_export">["preset"], redaction = plain) =>
  ask("preview_export", { scope: week, preset, format: "csv", redaction });

const subscription = {
  label: " Plan ",
  kind: "subscription",
  provider: null,
  amountNano: 20_000_000_000,
  currency: "usd",
  recurrence: "monthly",
  startsOn: "2026-11-10",
  endsOn: null,
} as const;
const budget = { label: "All", limitNanoUsd: 5_000_000_000, warnPercent: 80, projectId: null };
const wholeStore = { connectorId: null, start: null, end: null, timeZone: TIME_ZONE };

const REQUESTS: readonly Asked[] = [
  ...pages(week),
  ...pages(narrowed),
  ...pages(empty),
  ask("get_overview", { scope: week, rankBy: "requests" }),
  ask("get_what_if", { scope: week, model: null }),
  ask("list_sessions", { scope: week, sort: "lastActive", page: 1, pageSize: 5 }),
  ask("list_sessions", { scope: week, sort: "events", page: 99, pageSize: 5 }),
  ask("get_session", { id: sessions.find((s) => s.parentId !== null)?.parentId ?? 0 }),
  ask("get_session", { id: 9_999 }),
  ask("get_project", { scope: week, id: 99, rankBy: "tokens" }),
  ask("get_cost", { scope: { ...week, start: "2024-11-29" } }),
  exportOf("usageSummary"),
  exportOf("costSummary"),
  exportOf("byProject"),
  exportOf("byProject", { dropPaths: true, hashProjectNames: false }),
  exportOf("byModel"),
  exportOf("daily"),
  exportOf("weekly"),
  exportOf("monthly"),
  // What the user records and changes.
  ask("save_billing_entry", { id: null, entry: subscription }),
  ask("save_billing_entry", {
    id: null,
    entry: { ...subscription, label: "Credit", kind: "charge", recurrence: "once" },
  }),
  ask("save_budget", { id: null, budget }),
  ask("save_budget", { id: null, budget: { ...budget, label: "One", projectId: 1 } }),
  ask("save_budget", { id: null, budget: { ...budget, label: "x".repeat(81) } }),
  ask("get_billing", {}),
  ask("rename_project", { id: 1, name: " Renamed " }),
  ask("merge_project", { from: 2, into: 1 }),
  ask("merge_project", { from: 1, into: 2 }),
  ask("get_cost", { scope: week }),
  ask("list_projects", { scope: week }),
  ask("get_project", { scope: week, id: 2, rankBy: "tokens" }),
  ask("unmerge_project", { id: 2 }),
  ask("list_projects", { scope: week }),
  ask("preview_delete", { ...wholeStore, end: "2026-11-26" }),
  ask("preview_delete", { ...wholeStore, connectorId: "codex" }),
  ask("preview_delete", wholeStore),
];

/** One line per session and request, so a change shows as a readable difference. */
function lines(value: Record<string, unknown>): string {
  const parts = Object.entries(value).map(([key, part]) => {
    const text = Array.isArray(part)
      ? `[\n${part.map((item) => JSON.stringify(item)).join(",\n")}\n]`
      : JSON.stringify(part);
    return `${JSON.stringify(key)}: ${text}`;
  });
  return `{\n${parts.join(",\n")}\n}\n`;
}

/** The usage as the core's test stores it. The cost is left out: the core works it out. */
const stored = sessions.map((session) => ({
  key: session.key,
  parent: sessions.find((s) => s.id === session.parentId)?.key ?? null,
  app: session.app,
  interface: session.interface,
  project: session.project.path,
  events: session.events.map((event) => ({ ...event, costNanoUsd: undefined })),
}));

/**
 * What the sample data leaves out on purpose, by property. Explanations are worded for
 * people and the core's own tests cover them. The rest describes the price list, of which
 * the sample client has an invented one with old prices in it, to show how that looks.
 */
const LEFT_OUT = new Set(["definition", "definitions", "message"]);
const LEFT_OUT_OF: Partial<Record<CommandName, ReadonlySet<string>>> = {
  // The sample client offers its own models only, the core every model with a price.
  get_what_if: new Set(["choices"]),
  get_cost_assumptions: new Set([
    ...["catalogVersion", "staleAfterDays", "assumptions"],
    ...["id", "models", "tiers", "modifiers", "effectiveFrom", "effectiveUntil"],
    ...["sourceUrl", "verifiedAt", "isStale", "historyAssumed"],
  ]),
};

function comparable(command: CommandName, answer: unknown): unknown {
  const text = JSON.stringify(answer, (key, value: unknown) =>
    LEFT_OUT.has(key) || key.endsWith("Definition") || LEFT_OUT_OF[command]?.has(key)
      ? undefined
      : value,
  );
  return JSON.parse(text);
}

/** Where two answers differ, as `path: sample instead of core`. */
function differences(sample: unknown, core: unknown, path = ""): string[] {
  if (Object.is(sample, core)) return [];
  // Sums of fractions differ in the last digits by the order they are added in.
  if (typeof sample === "number" && typeof core === "number")
    if (Math.abs(sample - core) <= Math.abs(core) * 1e-9) return [];
  if (typeof sample !== "object" || typeof core !== "object" || sample === null || core === null)
    return [`${path}: ${JSON.stringify(sample)} instead of ${JSON.stringify(core)}`];
  const [a, b] = [new Map(Object.entries(sample)), new Map(Object.entries(core))];
  return [...new Set([...a.keys(), ...b.keys()])].flatMap((key) =>
    differences(a.get(key), b.get(key), `${path}/${key}`),
  );
}

async function answer(client: ApiClient, { command, request }: Asked): Promise<unknown> {
  try {
    return { ok: await client.call(command, request as CommandRequest<typeof command>) };
  } catch (error) {
    return { error: (error as { error: unknown }).error };
  }
}

describe("the sample client and the core", () => {
  it("are asked the same", async () => {
    const usage = lines({ projects: FIXTURE_PROJECTS, sessions: stored, requests: REQUESTS });
    await expect(usage).toMatchFileSnapshot(
      "../../../../../../tests/fixtures/sample-client/usage.json",
    );
  });

  it("answer the same", { timeout: 30_000 }, async () => {
    const core = JSON.parse(coreResponses) as unknown[];
    expect(core).toHaveLength(REQUESTS.length);
    const client = createFixtureApiClient({ now: NOW, sessions });
    // One after another: some requests change what later ones answer.
    for (const [index, asked] of REQUESTS.entries()) {
      const sample = comparable(asked.command, await answer(client, asked));
      const expected = comparable(asked.command, core[index]);
      const found = differences(sample, expected);
      expect.soft(found, `request ${String(index)}, ${asked.command}`).toEqual([]);
    }
  });
});
