import type { Scope, ScopeFilters } from "@veyra/contracts";
import { beforeEach, describe, expect, it } from "vitest";

import type { ApiClient } from "../api-client";
import { createFixtureApiClient } from "./fixture-api-client";

const NOW = Date.UTC(2026, 10, 20, 12);
const NO_FILTERS: ScopeFilters = {
  providers: [],
  models: [],
  apps: [],
  interfaces: [],
  projects: [],
};

const scope = (changes: Partial<Scope> = {}): Scope => ({
  start: "2026-11-01",
  end: "2026-11-20",
  timeZone: "UTC",
  comparison: "previous",
  filters: NO_FILTERS,
  ...changes,
});

/** The sample client must follow the rules of the core, or UI tests prove nothing. */
describe("createFixtureApiClient", () => {
  let client: ApiClient;
  beforeEach(() => {
    client = createFixtureApiClient({ now: NOW });
  });

  const overview = () => client.call("get_overview", { scope: scope(), rankBy: "tokens" });
  const budget = (label: string, projectId: number | null) =>
    client.call("save_budget", {
      id: null,
      budget: { label, limitNanoUsd: 1_000_000_000, warnPercent: 80, projectId },
    });

  it("compares the cache hit ratio and reports what caching saved", async () => {
    const { kpis, highlights } = await overview();
    const cache = await client.call("get_cache", { scope: scope() });
    expect(kpis.cacheHitRatio.previous).toBe(cache.kpis.hitRatio.previous);
    expect(kpis.cacheHitRatio.previous).not.toBeNull();
    expect(highlights).toContainEqual({
      kind: "cacheSaved",
      netNanoUsd: cache.kpis.netBenefitNanoUsd.value,
    });
  });

  it("reads periods of 1 to 731 days", async () => {
    const cost = (start: string) => client.call("get_cost", { scope: scope({ start }) });
    await expect(cost("2024-11-20")).resolves.toBeDefined();
    for (const refused of ["2024-11-19", "2026-11-21"])
      await expect(cost(refused)).rejects.toMatchObject({ error: { kind: "validation" } });
  });

  it("limits the label of a budget and keeps the budget to its project", async () => {
    await expect(budget("x".repeat(81), null)).rejects.toMatchObject({
      error: { kind: "validation" },
    });
    await budget("Everything", null);
    await budget("One project", 2);
    const project = { ...NO_FILTERS, projects: ["2"] };
    const { budgets, month } = await client.call("get_cost", {
      scope: scope({ filters: project }),
    });
    const [all, one] = budgets;
    expect(one?.project?.key).toBe("2");
    expect(one?.monthToDateNanoUsd).toBe(month.monthToDateNanoUsd);
    expect(all?.monthToDateNanoUsd).toBeGreaterThan(month.monthToDateNanoUsd);
    expect([all?.matchesScope, one?.matchesScope]).toEqual([false, true]);
  });

  it("shows a project whatever project the filter names", async () => {
    const detail = (filters: ScopeFilters) =>
      client.call("get_project", { scope: scope({ filters }), id: 1, rankBy: "tokens" });
    const shown = await detail({ ...NO_FILTERS, projects: ["2"] });
    expect(shown).toEqual(await detail(NO_FILTERS));
    expect(shown.kpis.tokens.value).toBeGreaterThan(0);
  });

  it("shows a session under its project's new name, and not once it is deleted", async () => {
    const [first] = (
      await client.call("list_sessions", { scope: scope(), sort: "cost", page: 0, pageSize: 1 })
    ).rows;
    if (first?.project == null) throw new Error("the sample data has sessions with a project");
    const session = () => client.call("get_session", { id: first.id });
    await client.call("rename_project", { id: first.project.id, name: "Renamed" });
    expect((await session()).session.project?.label).toBe("Renamed");

    const everything = { connectorId: null, start: null, end: null, timeZone: "UTC" };
    const { events } = await client.call("preview_delete", everything);
    await client.call("delete_data", { scope: everything, expectedEvents: events });
    await expect(session()).rejects.toMatchObject({ error: { kind: "notFound" } });
    const { sources } = await client.call("list_sources", {});
    expect(sources.map((s) => s.events)).toEqual([0]);
  });
});
