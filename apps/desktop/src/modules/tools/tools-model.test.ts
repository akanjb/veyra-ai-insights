import type { Tools } from "@veyra/contracts";
import { describe, expect, it } from "vitest";

import { TEST_THEME as theme } from "@/shared/charts/test-theme";

import { hasToolCalls, kindSeries, toolItems, toolLabel } from "./tools-model";

const counts = (calls: number, failed = 0, withOutcome = calls) => ({
  calls,
  failed,
  withOutcome,
  failureRate: withOutcome === 0 ? null : failed / withOutcome,
});

const tools = {
  kinds: [
    { kind: "shell", counts: counts(3, 1) },
    { kind: "mcp", counts: counts(1) },
  ],
  daily: [
    { date: "2026-11-07", calls: [1, 0], total: 1 },
    { date: "2026-11-08", calls: [2, 1], total: 3 },
  ],
  tools: [
    {
      name: "Bash",
      label: "Bash",
      mcpServer: null,
      kind: "shell",
      counts: counts(3, 1),
      share: 0.75,
    },
    {
      name: "mcp__github__get_issue",
      label: "get_issue",
      mcpServer: "github",
      kind: "mcp",
      counts: counts(1),
      share: 0.25,
    },
  ],
} as unknown as Tools;

describe("tools model", () => {
  it("stacks calls per kind and day", () => {
    const { dates, series, totals } = kindSeries(tools, theme);
    expect(totals).toEqual([1, 3]);
    expect(dates).toEqual(["2026-11-07", "2026-11-08"]);
    expect(series.map((s) => s.name)).toEqual(["Shell", "MCP tools"]);
    expect(series[1]?.values).toEqual([0, 1]);
    expect(series[0]?.color).not.toBe(series[1]?.color);
  });

  it("ranks tools with their server and share of all calls", () => {
    const items = toolItems(tools, theme);
    expect(items.map((i) => i.label)).toEqual(["Bash", "get_issue (github)"]);
    expect(items[0]?.share).toBe(0.75);
    expect(tools.tools.map(toolLabel)).toEqual(["Bash", "get_issue (github)"]);
  });

  it("knows whether any tool was called", () => {
    expect(hasToolCalls(tools)).toBe(true);
    expect(hasToolCalls({ ...tools, kinds: [] })).toBe(false);
  });
});
