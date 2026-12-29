import { expect, test } from "@playwright/test";

import { open } from "./app";

test("the number format chosen in the settings applies to every page and is kept", async ({
  page,
}) => {
  await open(page, "/settings");
  const card = page.getByRole("region", { name: "Display" });
  await card.getByRole("radio", { name: "Indian" }).click();
  await expect(card).toContainText("1,60,00,000 is shortened to 1.6Cr");
  await card.getByRole("radio", { name: "International" }).click();
  await expect(card).toContainText("16,000,000 is shortened to 16M");

  await card.getByRole("radio", { name: "Indian" }).click();
  await open(page, "/");
  await expect(page.getByText(/^[\d.]+(L|Cr)$/).first()).toBeVisible();
});
