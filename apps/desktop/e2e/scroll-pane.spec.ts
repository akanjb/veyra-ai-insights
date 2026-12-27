/** The page's own scroll bar: it reacts to the pointer and moves the page. */
import { expect, test, type Page } from "@playwright/test";

import { open } from "./app";

const scrollTop = (page: Page) => page.locator("main").evaluate((main) => main.scrollTop);

/** The scroll bar beside the page, its thumb and the part of the thumb that is drawn. */
function scrollBar(page: Page) {
  const bar = page.locator("main + [data-orientation='vertical']");
  const thumb = bar.locator("[data-state='visible']");
  return { bar, thumb, drawn: thumb.locator("span") };
}

async function center(locator: ReturnType<typeof scrollBar>["thumb"]) {
  const box = await locator.boundingBox();
  if (box === null) throw new Error("not shown");
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

test("the scroll bar widens under the pointer and drags the page", async ({ page }) => {
  await open(page, "/");
  const { thumb, drawn } = scrollBar(page);
  const width = async () => (await drawn.boundingBox())?.width ?? 0;
  const resting = await width();

  const { x, y } = await center(thumb);
  await page.mouse.move(x, y);
  await expect.poll(width).toBeGreaterThan(resting * 1.2);

  await page.mouse.down();
  await page.mouse.move(x, y + 120, { steps: 4 });
  await page.mouse.up();
  expect(await scrollTop(page)).toBeGreaterThan(120);
});

test("pressing the track goes there", async ({ page }) => {
  await open(page, "/");
  const { bar, thumb } = scrollBar(page);
  // The bar is added a moment before it has measured the page, and cannot scroll until then.
  await expect(thumb).toBeVisible();
  const box = await bar.boundingBox();
  if (box === null) throw new Error("no scroll bar");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height - 6);
  const left = await page
    .locator("main")
    .evaluate((main) => main.scrollHeight - main.clientHeight - main.scrollTop);
  expect(left).toBeLessThan(2);
});

test("a page that fits has no scroll bar", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 4000 });
  await open(page, "/settings");
  await expect(scrollBar(page).bar).toHaveCount(0);
});
