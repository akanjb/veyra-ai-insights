import { expect, test, type Page } from "@playwright/test";

import { expectAccessible } from "./app";

const FIRST = "/?firstOpen";

/** The logo of the sidebar, which the opening screen stands in for. */
const mark = (page: Page) => page.locator("[data-brand-mark]");
/** The foot of the logo's left line, which moves while the logo does. */
const foot = (page: Page) => mark(page).locator('line[data-part="left"]').getAttribute("x1");

test("the first open greets with the large logo, which settles into the sidebar", async ({
  page,
}) => {
  await page.goto(FIRST);
  // The dashboard opens below the greeting.
  await expect(page.locator("html")).toHaveAttribute("data-opening", "");
  await expect(page.getByRole("heading", { name: "Overview" })).toBeAttached();
  await expect(mark(page)).toBeHidden();
  await expect(page.locator("html")).not.toHaveAttribute("data-opening", "");
  await expect(mark(page)).toBeVisible();
  // The sidebar does not play its own animation after it.
  expect(await foot(page)).toBe("512");
});

for (const [how, skip] of [
  ["a key press", (page: Page) => page.keyboard.press("Enter")],
  ["a click", (page: Page) => page.mouse.click(400, 300)],
] as const) {
  test(`${how} skips the greeting`, async ({ page }) => {
    await page.goto(FIRST);
    await expect(page.locator("html")).toHaveAttribute("data-opening", "");
    await skip(page);
    // Well before the greeting would end by itself, after 4 s.
    await expect(mark(page)).toBeVisible({ timeout: 2500 });
  });
}

test("a start that fails shows why at once", async ({ page }) => {
  await page.goto("/?firstOpen&start=damaged");
  await expect(page.getByRole("heading", { name: "Veyra's database is damaged" })).toBeVisible();
  await expect(page.locator("html")).not.toHaveAttribute("data-opening", "");
});

test("a later open plays the animation once in the sidebar", async ({ page }) => {
  await page.goto("/");
  await expect(mark(page)).toBeVisible();
  await expect(page.locator("html")).not.toHaveAttribute("data-opening", "");
  await expect.poll(() => foot(page)).not.toBe("512");
  await expectAccessible(page);
  await expect.poll(() => foot(page)).toBe("512");
  // Moving to another page does not play it again.
  await page.getByRole("link", { name: "Usage" }).click();
  await expect(page.getByRole("heading", { name: "Usage" })).toBeVisible();
  await page.waitForTimeout(1200);
  expect(await foot(page)).toBe("512");
});

test.describe("with reduced motion", () => {
  test.use({ contextOptions: { reducedMotion: "reduce" } });
  test("there is no greeting and the logo stands still", async ({ page }) => {
    await page.goto(FIRST);
    await expect(mark(page)).toBeVisible();
    await expect(page.locator("html")).not.toHaveAttribute("data-opening", "");
    await page.waitForTimeout(1200);
    expect(await foot(page)).toBe("512");
  });
});
