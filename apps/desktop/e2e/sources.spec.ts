import { expect, test } from "@playwright/test";

import { THEMES, expectAccessible, open } from "./app";

test("UC-01 first run: the privacy promise, consent, then data", async ({ page }) => {
  await open(page, "/", { fresh: true });
  await expect(page.getByRole("heading", { name: "Welcome to Veyra" })).toBeVisible();
  await expect(page.getByText("Prompts, responses or conversation text")).toBeVisible();
  await expect(page.getByRole("link", { name: "No sources enabled" })).toBeVisible();
  await expectAccessible(page);

  await page.getByRole("switch", { name: "Read Claude Code usage" }).click();
  await expect(page.getByRole("heading", { name: "Welcome to Veyra" })).toBeHidden();
  await expect(page.getByRole("link", { name: "1 source" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Daily tokens by application" })).toBeVisible();
});

test("skipping consent shows unknown values, never zeros", async ({ page }) => {
  await open(page, "/", { fresh: true });
  await page.getByRole("button", { name: "Not now" }).click();
  await expect(page.getByText("No usage recorded in this period")).toBeVisible();
  for (const label of ["Tokens", "Requests", "Cache hit ratio"]) {
    const tile = page.locator("main div").filter({ has: page.getByText(label, { exact: true }) });
    await expect(tile.last().locator("[data-numeric]").first(), label).toHaveText("—");
  }
});

for (const theme of THEMES) {
  test(`sources and health has no accessibility violations (${theme})`, async ({ page }) => {
    await open(page, "/sources", { theme });
    await page.getByText(/problems? found in the last 7 days/).click();
    await expect(page.getByText("Lines that are not valid JSON")).toBeVisible();
    // What the source can report, and the supported tools not found on this device.
    await expect(page.getByText("Counted within output; not reported separately")).toBeVisible();
    await expect(
      page.getByText("Codex, Gemini CLI, OpenCode, GitHub Copilot CLI, Antigravity"),
    ).toBeVisible();
    await expectAccessible(page);
  });
}
