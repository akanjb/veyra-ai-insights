import { describe, expect, it } from "vitest";

import { nextTheme, type ThemePreference } from "./theme";

describe("theme button", () => {
  it("steps through every preference and returns to the first", () => {
    const seen: ThemePreference[] = [];
    let theme: ThemePreference = "system";
    for (let i = 0; i < 3; i += 1) {
      theme = nextTheme(theme);
      seen.push(theme);
    }
    expect(seen).toEqual(["light", "dark", "system"]);
  });
});
