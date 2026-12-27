/** The build the app ships, opened in a browser tab, where there is no core to ask. */
import { expect, test } from "@playwright/test";

import { THEMES, expectAccessible, overflow } from "./app";

for (const theme of THEMES) {
  test(`a browser tab says where the usage is and shows no numbers (${theme})`, async ({
    page,
  }) => {
    await page.addInitScript((value) => {
      localStorage.setItem("veyra.theme", value);
    }, theme);
    await page.setViewportSize({ width: 360, height: 640 });
    await page.goto("/");
    const main = page.getByRole("main");
    await expect(
      main.getByRole("heading", { name: "Open the Veyra app to see your usage" }),
    ).toBeVisible();
    await expect(main).not.toContainText(/\d/);
    await expect(page.getByRole("navigation", { name: "Pages" })).toHaveCount(0);
    expect((await overflow(page)).horizontal).toBe(0);
    await expectAccessible(page);
  });
}
