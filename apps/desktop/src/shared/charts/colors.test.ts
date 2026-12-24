import { describe, expect, it } from "vitest";

import { categoryColor, modelColors, modelKey, providerColor, readableOn, tint } from "./colors";
import { TEST_THEME } from "./test-theme";

const theme = { ...TEST_THEME, subtle: "#222222" };

describe("identity colours", () => {
  it("gives each provider a fixed hue", () => {
    expect(providerColor(theme, "anthropic")).toBe("#d0602a");
    expect(providerColor(theme, "openai")).toBe("#0e8f7e");
    expect(providerColor(theme, "google")).toBe("#3567d6");
    expect(providerColor(theme, "mistral", 0)).toBe(categoryColor(theme, 0));
  });

  it("keeps categories off the provider hues", () => {
    expect(categoryColor(theme, 0)).toBe("#b5179e");
  });

  it("tells categories beyond the palette apart", () => {
    const colors = Array.from({ length: 21 }, (_, i) => categoryColor(theme, i));
    expect(new Set(colors).size).toBe(21);
  });

  it("tints later models of a provider within its hue", () => {
    const colors = modelColors(theme, [
      { id: "claude-opus-5-5", provider: "anthropic" },
      { id: "gpt-6", provider: "openai" },
      { id: "claude-sonnet-5-5", provider: "anthropic" },
    ]);
    expect(colors.get("anthropic/claude-opus-5-5")).toBe("#d0602a");
    expect(colors.get("openai/gpt-6")).toBe("#0e8f7e");
    expect(colors.get("anthropic/claude-sonnet-5-5")).toBe(tint("#d0602a", 0.2625, "#ffffff"));
  });

  it("keeps every model of a long list, and one model of two providers, apart", () => {
    const models = [
      ...Array.from({ length: 8 }, (_, i) => ({ id: `m${String(i)}`, provider: "openai" })),
      { id: "m0", provider: "azure" },
    ];
    const colors = modelColors(theme, models);
    expect(new Set(models.map((m) => colors.get(modelKey(m)))).size).toBe(9);
  });

  it("mixes colours channel by channel", () => {
    expect(tint("#000000", 0.5, "#ffffff")).toBe("#808080");
    expect(tint("not a colour", 0.5, "#ffffff")).toBe("not a colour");
  });
});

describe("label contrast", () => {
  it("puts dark text on light fills and white text on dark fills", () => {
    expect(readableOn("#d9b44a")).toBe("#0b0d11");
    expect(readableOn("#3567d6")).toBe("#ffffff");
    // A mid tone of the sequential ramp: white would only reach 3.8:1.
    expect(readableOn("#627ce6")).toBe("#0b0d11");
  });
});
