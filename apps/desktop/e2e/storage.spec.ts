import { expect, test } from "@playwright/test";

import { THEMES, expectAccessible, open } from "./app";

for (const theme of THEMES) {
  test(`storage has no accessibility violations (${theme})`, async ({ page }) => {
    await open(page, "/storage", { theme });
    await expect(page.getByRole("table", { name: "Events recorded per month" })).toBeVisible();
    await expectAccessible(page);
  });
}

test("a backup can be taken and previewed before restoring", async ({ page }) => {
  await open(page, "/storage");
  await expect(page.getByText("No backups yet.")).toBeVisible();
  await page.getByRole("button", { name: "Back up now" }).click();
  const backups = page.getByRole("list", { name: "Backups" });
  await expect(backups.getByRole("listitem")).toHaveCount(1);

  await backups.getByRole("button", { name: /^Restore the backup of/ }).click();
  const dialog = page.getByRole("dialog", { name: "Restore backup" });
  await expect(dialog.getByText("Stored now")).toBeVisible();
  await expectAccessible(page);
  await dialog.getByRole("button", { name: "Restore and restart" }).click();
  await expect(dialog.getByRole("status")).toHaveText("Restarting…");
});

test("deleting usage asks for exactly the events it counted", async ({ page }) => {
  await page.clock.install();
  await open(page, "/storage");
  const card = page.getByRole("region", { name: "Delete stored usage" });
  const count = card.getByRole("status");
  const remove = card.getByRole("button", { name: "Delete…" });
  await expect(count).toHaveText(/events match/);
  const everything = await count.textContent();

  // While a changed scope is being counted, nothing can be deleted.
  await page.clock.pauseAt(new Date(Date.now() + 60 * 60 * 1000));
  const today = new Date().toISOString().slice(0, 10);
  await card.getByLabel("From (optional)").fill(today);
  await expect(count).toHaveText("Counting…");
  await expect(remove).toBeDisabled();
  await page.clock.resume();
  await expect(count).toHaveText(/match/);
  await expect(count).not.toHaveText(everything ?? "");

  await card.getByLabel("From (optional)").fill("");
  await expect(count).toHaveText(everything ?? "");
  await remove.click();
  const dialog = page.getByRole("dialog", { name: "Delete stored usage" });
  const events = (everything ?? "").split(" ")[0] ?? "";
  await expect(dialog).toContainText(`${events} events`);

  // Closing waits for the result.
  await page.clock.pauseAt(new Date(Date.now() + 2 * 60 * 60 * 1000));
  await dialog.getByRole("button", { name: "Back up and delete" }).click();
  // Long enough to show that it is waiting, too short for the reply.
  await page.clock.runFor(10);
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeDisabled();
  await expect(dialog.getByRole("status")).toContainText("asks once more in its own window");
  await page.keyboard.press("Escape");
  await expect(dialog).toBeVisible();
  await page.clock.resume();
  await expect(dialog.getByRole("status")).toHaveText(`Deleted ${events} events.`);
  await dialog.getByRole("button", { name: "Close" }).click();
  await expect(page.getByText(/stored events deleted after a backup/)).toBeVisible();
  await expect(page.getByText("Before a deletion")).toBeVisible();
  await expect(count).toHaveText("Nothing stored matches.");
});
