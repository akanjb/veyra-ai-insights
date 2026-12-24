import { expect, test } from "@playwright/test";

import { open, settled } from "./app";

for (const [path, what] of [
  ["/projects/abc", "project"],
  ["/sessions/0", "session"],
] as const) {
  test(`${path} says that there is no such ${what}`, async ({ page }) => {
    await open(page, path);
    await expect(page.getByText(`This ${what} does not exist`)).toBeVisible();
  });
}

test("the address of a merged project leads to the project it is part of", async ({ page }) => {
  await open(page, "/projects");
  const table = page.getByRole("table", { name: "Projects" });
  await table.getByText("scratch", { exact: true }).click();
  await expect(page.getByRole("heading", { name: "scratch" })).toBeVisible();
  const before = new URL(page.url()).pathname;

  await page.getByRole("link", { name: "Projects", exact: true }).first().click();
  await page.getByRole("button", { name: "Merge scratch into another project" }).click();
  const dialog = page.getByRole("dialog", { name: "Merge project" });
  await dialog
    .getByLabel(/Merge .* into/)
    .selectOption({ label: "veyra (c:/users/dev/code/veyra)" });
  await dialog.getByRole("button", { name: "Merge" }).click();
  await expect(dialog).toBeHidden();

  await page.goBack();
  await settled(page);
  await expect(page.getByRole("heading", { name: "veyra", exact: true })).toBeVisible();
  expect(new URL(page.url()).pathname).not.toBe(before);
});

test("without a comparison the cost page shows no previous period", async ({ page }) => {
  await open(page, "/cost");
  const change = page.getByRole("heading", { name: /^Change from the previous period/ });
  await expect(change).toBeVisible();
  await page.keyboard.press("Control+k");
  await page.keyboard.type("Turn comparison off");
  await page.keyboard.press("Enter");
  await expect(change).toBeHidden();
  await settled(page);
});
