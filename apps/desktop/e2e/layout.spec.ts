/**
 * Layout guards for every page, run once per window size (the `layout-*` projects of
 * playwright.config.ts): the app frame never scrolls (only its own panes do), nothing
 * overflows sideways, pages keep their height, and heatmaps stay inside their cards and
 * legible.
 */
import { expect, test, type Page } from "@playwright/test";

import { open } from "./app";

const PAGES = [
  "/",
  "/usage",
  "/cost",
  "/cache",
  "/models",
  "/activity",
  "/tools",
  "/projects",
  "/projects/1",
  "/sessions",
  "/sessions/1",
  "/sources",
  "/storage",
  "/settings",
] as const;

/** Long enough for a layout that feeds back on itself to show. */
const STABLE_MS = 500;

/** How far the document and the page can scroll beyond their frames. */
async function overflow(page: Page) {
  return page.evaluate(() => {
    const root = document.documentElement;
    const main = document.querySelector("main");
    return {
      vertical: root.scrollHeight - window.innerHeight,
      horizontal: root.scrollWidth - window.innerWidth,
      mainHorizontal: main === null ? 0 : main.scrollWidth - main.clientWidth,
    };
  });
}

/** Scroll positions of the document and the page, and how much of the page is left below. */
async function scrollState(page: Page) {
  return page.evaluate(() => {
    const main = document.querySelector("main");
    const left = main === null ? 0 : main.scrollHeight - main.clientHeight - main.scrollTop;
    return { document: window.scrollY, left: Math.round(left) };
  });
}

const pageHeight = (page: Page) => page.locator("main").evaluate((main) => main.scrollHeight);

for (const path of PAGES) {
  test(`${path} scrolls only inside its own pane`, async ({ page }) => {
    await open(page, path);
    expect(await overflow(page)).toEqual({ vertical: 0, horizontal: 0, mainHorizontal: 0 });

    const height = await pageHeight(page);
    await page.waitForTimeout(STABLE_MS);
    expect(await pageHeight(page), "the page keeps its height").toBe(height);

    // Wheel well past the end: the page reaches its end and the frame stays put.
    await page.locator("main").hover({ position: { x: 4, y: 4 } });
    const steps = Math.ceil(height / 800) + 3;
    for (let i = 0; i < steps; i += 1) await page.mouse.wheel(0, 800);
    await expect.poll(() => scrollState(page)).toEqual({ document: 0, left: 0 });
    expect(await overflow(page)).toEqual({ vertical: 0, horizontal: 0, mainHorizontal: 0 });
  });
}

for (const path of ["/", "/activity"]) {
  test(`heatmaps on ${path} stay inside their cards`, async ({ page }) => {
    await open(page, path);
    for (const [title, chart] of [
      ["Activity calendar", "Tokens per day over the last year"],
      ["Hours of the week", "Tokens by weekday and hour"],
    ] as const) {
      const card = page.getByRole("region", { name: title });
      const image = card.getByRole("img", { name: chart });
      await image.scrollIntoViewIfNeeded();
      const cardBox = await card.boundingBox();
      // The chart, or the pane that scrolls it when it is wider than its card.
      const shown = await image.evaluate((element) => {
        const box = (element.closest("[data-chart-scroll]") ?? element).getBoundingClientRect();
        return { left: box.left, right: box.right };
      });
      if (cardBox === null) throw new Error(`${title} is not shown`);
      expect.soft(shown.left, `${title}: left`).toBeGreaterThanOrEqual(cardBox.x);
      expect.soft(shown.right, `${title}: right`).toBeLessThanOrEqual(cardBox.x + cardBox.width);
    }
    // 53 weeks at 9 pixels or more each.
    const calendar = page.getByRole("img", { name: "Tokens per day over the last year" });
    const width = (await calendar.boundingBox())?.width ?? 0;
    expect(width, "calendar width").toBeGreaterThanOrEqual(53 * 9);
  });
}

test("a treemap box shows and selects the project it is drawn for", async ({ page }) => {
  await open(page, "/");
  const card = page.getByRole("region", { name: "Projects", exact: true });
  const map = card.getByRole("img", { name: "Usage by project" });
  await map.scrollIntoViewIfNeeded();
  // The largest project fills the top left corner.
  await map.hover({ position: { x: 24, y: 24 } });
  // The tooltip's first bold text is the name of the box under the pointer.
  const title = map.locator("b").first();
  await expect(title).toBeVisible();
  const shown = await title.textContent();
  await map.click({ position: { x: 24, y: 24 } });

  await expect(page).toHaveURL(/project=/);
  await expect(page.getByRole("button", { name: `Remove filter ${shown ?? ""}` })).toBeVisible();
});

test("the sidebar follows the window width until it is toggled", async ({ page }) => {
  const full = page.getByRole("button", { name: "Collapse sidebar" });
  const rail = page.getByRole("button", { name: "Expand sidebar" });
  await page.setViewportSize({ width: 1280, height: 800 });
  await open(page, "/");
  await expect(full).toBeVisible();
  await page.setViewportSize({ width: 960, height: 640 });
  await expect(rail).toBeVisible();
  await page.setViewportSize({ width: 1280, height: 800 });
  await expect(full).toBeVisible();

  await full.click();
  await page.setViewportSize({ width: 960, height: 640 });
  await page.setViewportSize({ width: 1280, height: 800 });
  await expect(rail).toBeVisible();
});
