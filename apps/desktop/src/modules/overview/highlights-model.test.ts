import { describe, expect, it } from "vitest";

import { fmt } from "@/shared/format";

import { highlightText } from "./highlights-model";

describe("highlight wording", () => {
  it("phrases each kind from its figures", () => {
    const day = highlightText({ kind: "busiestDay", date: "2026-11-08", tokens: 1_200_000 });
    expect(day.label).toBe("Busiest day");
    expect(day.name).toBe(fmt.shortDay("2026-11-08"));
    expect(day.value).toBe(fmt.compact(1_200_000));
    expect(day.full).toMatch(/2026.* tokens$/);
    expect(
      highlightText({
        kind: "topModel",
        label: "Claude Opus 5.5",
        provider: "anthropic",
        share: 0.6,
      }),
    ).toEqual({
      label: "Top model",
      name: "Opus 5.5",
      value: "60%",
      full: "Claude Opus 5.5: 60% of tokens",
    });
    expect(highlightText({ kind: "topProject", key: "3", label: "veyra", share: 0.25 })).toEqual({
      label: "Top project",
      name: "veyra",
      value: "25%",
      full: "veyra: 25% of tokens",
    });
    expect(highlightText({ kind: "cacheSaved", netNanoUsd: 4_000_000_000 }).value).toBe("≈$4.00");
    expect(highlightText({ kind: "costChange", change: -0.1 })).toEqual({
      label: "Cost vs previous",
      value: "−10%",
      full: "−10% vs previous period",
    });
  });
});
