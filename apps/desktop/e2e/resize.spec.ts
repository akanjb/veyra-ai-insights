/**
 * What was drawn for one window size must not hold a page open at another: no page scrolls
 * sideways after the window is maximised or made as narrow as a phone.
 */
import { expect, test } from "@playwright/test";

import { open, overflow, PAGES } from "./app";

const WIDTHS = [1366, 768, 390] as const;

for (const path of PAGES) {
  test(`${path} fits the window after it is resized`, async ({ page }) => {
    await page.setViewportSize({ width: 960, height: 640 });
    await open(page, path);
    for (const width of WIDTHS) {
      await page.setViewportSize({ width, height: 800 });
      await expect
        .poll(() => overflow(page), { message: `at ${String(width)} pixels` })
        .toEqual({ vertical: 0, horizontal: 0, mainHorizontal: 0 });
    }
  });
}
