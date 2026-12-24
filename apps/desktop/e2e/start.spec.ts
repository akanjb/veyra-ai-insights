import { expect, test } from "@playwright/test";

import { THEMES, expectAccessible } from "./app";

for (const theme of THEMES) {
  test(`a damaged database offers its backups (${theme})`, async ({ page }) => {
    await page.addInitScript((value) => {
      localStorage.setItem("veyra.theme", value);
    }, theme);
    await page.setViewportSize({ width: 360, height: 640 });
    await page.goto("/?start=damaged");
    await expect(page.getByRole("heading", { name: "Veyra's database is damaged" })).toBeVisible();
    await expect(page.getByRole("navigation", { name: "Pages" })).toBeHidden();
    await expectAccessible(page);
    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    expect(overflow).toBe(0);
  });
}

test("a backup is restored without an open database", async ({ page }) => {
  await page.goto("/?start=damaged");
  await page
    .getByRole("button", { name: /^Restore the backup of/ })
    .first()
    .click();
  const dialog = page.getByRole("dialog", { name: "Restore backup" });
  await expect(dialog.getByText("Unknown: the database could not be opened")).toBeVisible();
  await dialog.getByRole("button", { name: "Restore and restart" }).click();
  await expect(dialog.getByRole("status")).toHaveText("Restarting…");
});

test("starting afresh is confirmed first", async ({ page }) => {
  await page.goto("/?start=damaged");
  await page.getByRole("button", { name: "Start with an empty database…" }).click();
  const dialog = page.getByRole("dialog", { name: "Start with an empty database" });
  await dialog.getByRole("button", { name: "Start afresh and restart" }).click();
  await expect(dialog.getByRole("button", { name: "Restarting…" })).toBeDisabled();
});

test("a second copy of Veyra offers nothing that would disturb the first", async ({ page }) => {
  await page.goto("/?start=alreadyRunning");
  await expect(page.getByRole("heading", { name: "Veyra is already running" })).toBeVisible();
  await expect(page.getByRole("button", { name: /Restore|empty database/ })).toHaveCount(0);
});
