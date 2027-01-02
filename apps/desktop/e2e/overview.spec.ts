import { expect, test } from "@playwright/test";

import { THEMES, expectAccessible, open } from "./app";

for (const theme of THEMES) {
  test(`the overview has no accessibility violations (${theme})`, async ({ page }) => {
    await open(page, "/", { theme });
    await expect(page.getByRole("heading", { name: "Daily tokens by application" })).toBeVisible();
    await expect(
      page.getByRole("list", { name: "Highlights" }).getByText("Busiest day"),
    ).toBeVisible();
    await expectAccessible(page);
  });
}

test("a period change is a history entry that Back undoes", async ({ page }) => {
  await open(page, "/");
  await page.getByRole("button", { name: "Period: Last 30 days" }).click();
  await page.getByRole("menuitemradio", { name: "Last 7 days" }).click();
  await expect(page).toHaveURL(/range=7d/);
  await expect(page.getByRole("button", { name: "Period: Last 7 days" })).toBeVisible();

  await page.goBack();
  await expect(page).not.toHaveURL(/range=/);
  await expect(page.getByRole("button", { name: "Period: Last 30 days" })).toBeVisible();
});

test("a filter chosen in the sheet shows as a named chip and survives navigation", async ({
  page,
}) => {
  await open(page, "/");
  await page.getByRole("button", { name: "Filters" }).click();
  const sheet = page.getByRole("dialog", { name: "Filters" });
  await sheet.getByText("Claude Opus 5.5", { exact: true }).click();
  await page.keyboard.press("Escape");
  await expect(page).toHaveURL(/model=claude-opus-5-5/);
  await expect(page.getByRole("button", { name: "Remove filter Claude Opus 5.5" })).toBeVisible();

  await page
    .getByRole("navigation", { name: "Pages" })
    .getByRole("link", { name: "Sessions" })
    .click();
  await expect(page).toHaveURL(/\/sessions\?.*model=claude-opus-5-5/);
});

test("results of the previous filter are marked and ignore clicks while new ones load", async ({
  page,
}) => {
  await page.clock.install();
  await open(page, "/");
  const body = page.locator("main [aria-busy]").first();
  const project = page.getByRole("region", { name: "Projects" });
  await page.clock.pauseAt(new Date(Date.now() + 60 * 60 * 1000));
  await page.getByRole("button", { name: "Period: Last 30 days" }).click();
  await page.getByRole("menuitemradio", { name: "Last 7 days" }).click();
  await expect(body).toHaveAttribute("aria-busy", "true");
  await project.getByRole("button", { name: /table/i }).click();
  await expect(project.getByRole("table")).toHaveCount(0);

  await page.clock.resume();
  await expect(body).toHaveAttribute("aria-busy", "false");
});

test("sample data is labelled", async ({ page }) => {
  await open(page, "/");
  await expect(page.getByRole("note").filter({ hasText: "Sample data." })).toBeVisible();
});

test("a window left open past midnight moves on to the new day", async ({ page }) => {
  await page.clock.install({ time: new Date(2026, 10, 6, 23, 58) });
  await open(page, "/");
  await page.getByRole("button", { name: "Show Daily tokens by application as a table" }).click();
  const newestDay = page
    .getByRole("table", { name: "Daily tokens by application" })
    .locator("tbody tr")
    .first();
  await expect(newestDay).toContainText(/6 Nov|Nov 6/);
  await page.clock.fastForward("05:00");
  await expect(newestDay).toContainText(/7 Nov|Nov 7/);
});

test("the Tokens tile tells new tokens from context read again", async ({ page }) => {
  await open(page, "/");
  await expect(page.getByText(/ new · .+ re-read from cache$/)).toBeVisible();
});

test("choosing a figure shows it in the chart, and Back undoes it", async ({ page }) => {
  await open(page, "/");
  const main = page.locator("main");
  await expect(main.getByRole("button", { name: /^Tokens/ })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await main.getByRole("button", { name: /^Sessions/ }).click();
  await expect(page).toHaveURL(/m=sessions/);
  await expect(page.getByRole("heading", { name: "Daily sessions" })).toBeVisible();
  await page.goBack();
  await expect(page.getByRole("heading", { name: "Daily tokens by application" })).toBeVisible();
});

test("a click anywhere above a day narrows the period to it", async ({ page }) => {
  await open(page, "/");
  const chart = page.getByRole("img", { name: "Daily tokens by application" });
  const box = await chart.boundingBox();
  await chart.click({ position: { x: (box?.width ?? 0) / 2, y: 40 } });
  await expect(page).toHaveURL(/range=custom/);
});

test("a year is drawn by week, and a click narrows the period to one", async ({ page }) => {
  await open(page, "/?range=1y");
  await expect(page.getByText(/^Average .+ a week$/)).toBeVisible();
  const chart = page.getByRole("img", { name: "Weekly tokens by application" });
  const box = await chart.boundingBox();
  // The sample has usage in the last months only.
  await chart.click({ position: { x: (box?.width ?? 0) * 0.9, y: 40 } });
  await expect(page).toHaveURL(/range=custom/);
  const chosen = new URL(page.url()).searchParams;
  const [from, to] = [chosen.get("from") ?? "", chosen.get("to") ?? ""];
  expect((Date.parse(to) - Date.parse(from)) / 86_400_000).toBe(6);
  await expect(page.getByRole("heading", { name: "Daily tokens by application" })).toBeVisible();
});

test("the model card also shows the flow and the kinds of tokens, each as a table", async ({
  page,
}) => {
  await open(page, "/");
  for (const [view, title, table] of [
    ["Flow", "Token flow", "Tokens by application and model"],
    ["Types", "Token types", "Tokens by kind"],
  ] as const) {
    await page.getByRole("radio", { name: view, exact: true }).click();
    const card = page.getByRole("region", { name: title });
    await card.getByRole("button", { name: `Show ${title} as a table` }).click();
    await expect(card.getByRole("table", { name: table })).toBeVisible();
    await card.getByRole("button", { name: `Show ${title} as a chart` }).click();
  }
});

test("the chart card can be white in the light theme", async ({ page }) => {
  await open(page, "/settings");
  await page.getByRole("radio", { name: "White" }).click();
  await open(page, "/");
  await expect(page.locator("[data-chart-card=white]")).toBeVisible();
  await expectAccessible(page);
});

test("the average line can be turned off, and stays off", async ({ page }) => {
  await open(page, "/");
  const average = page.getByRole("switch", { name: "Average line" });
  await expect(average).toBeChecked();
  await average.click();
  await open(page, "/projects/1");
  await expect(average).not.toBeChecked();
});
