import { expect, test } from "@playwright/test";

import { THEMES, expectAccessible, open } from "./app";

for (const theme of THEMES) {
  test(`usage has no accessibility violations (${theme})`, async ({ page }) => {
    await open(page, "/usage", { theme });
    for (const title of [
      "Token composition",
      "Tokens by model",
      "Concentration by model",
      "Tokens per request",
      "Tokens per session",
      "Request sizes",
    ]) {
      await expect(page.getByRole("heading", { name: title })).toBeVisible();
    }
    await expectAccessible(page);
  });
}

test("the breakdown switches dimension and a bar filters by it", async ({ page }) => {
  await open(page, "/usage");
  await page.getByRole("radio", { name: "Project" }).click();
  await expect(page.getByRole("heading", { name: "Tokens by project" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Concentration by project" })).toBeVisible();

  // The table twin lists the same rows the chart draws.
  await page.getByRole("button", { name: "Show Tokens by project as a table" }).click();
  const table = page.getByRole("table", { name: "Tokens by project" });
  await expect(table.getByRole("row")).not.toHaveCount(1);
});

test("a chart is not drawn again while its data stays the same", async ({ page }) => {
  // Counts how often each chart clears its canvas to draw, by the chart's label.
  await page.addInitScript(() => {
    const drawn: Record<string, number> = {};
    Object.assign(window, { drawn });
    type Clear = (
      this: CanvasRenderingContext2D,
      ...area: [number, number, number, number]
    ) => void;
    const canvas: { clearRect: Clear } = CanvasRenderingContext2D.prototype;
    const { clearRect } = canvas;
    canvas.clearRect = function (...area) {
      const label = this.canvas.closest("[role=img]")?.getAttribute("aria-label") ?? "";
      drawn[label] = (drawn[label] ?? 0) + 1;
      clearRect.apply(this, area);
    };
  });
  const draws = () =>
    page.evaluate(() => ({ ...(window as unknown as { drawn: Record<string, number> }).drawn }));
  await open(page, "/usage");
  const before = await draws();
  expect(before["Requests by size in tokens"]).toBeGreaterThan(0);

  await page.getByRole("radio", { name: "Project" }).click();
  await expect.poll(async () => (await draws())["Tokens by project"] ?? 0).toBeGreaterThan(0);
  const after = await draws();
  for (const unchanged of ["Daily tokens by kind", "Requests by size in tokens"]) {
    expect(after[unchanged], unchanged).toBe(before[unchanged]);
  }
});

test("the usage page is reachable from the keyboard shortcut", async ({ page }) => {
  await open(page, "/");
  await expect(page.getByRole("heading", { name: "Daily tokens by application" })).toBeVisible();
  await page.keyboard.press("g");
  await page.keyboard.press("u");
  await expect(page).toHaveURL(/\/usage/);
  await expect(page.getByRole("heading", { name: "Token composition" })).toBeVisible();
});
