/** Shared steps of the UI tests: opening the dashboard and checking accessibility. */
import AxeBuilder from "@axe-core/playwright";
import { expect, type Page } from "@playwright/test";

/** Every page of the dashboard, with one of each detail page. */
export const PAGES = [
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

export type Theme = "light" | "dark";
export const THEMES: readonly Theme[] = ["light", "dark"];

/** The key the app remembers its theme under (src/app/theme.ts). */
const THEME_KEY = "veyra.theme";

/**
 * Waits until the page shows its content: the route's code has loaded and no placeholder
 * is left.
 */
export async function settled(page: Page): Promise<void> {
  const main = page.locator("main");
  await expect(main.locator(":scope > *").first()).toBeVisible();
  await expect(main.locator("[data-loading], [aria-busy='true']")).toHaveCount(0);
}

/**
 * Opens a dashboard path in a theme and waits for its content. `fresh` starts like a
 * first run: the source is detected but not yet enabled.
 */
export async function open(
  page: Page,
  path: string,
  { theme = "dark", fresh = false }: { theme?: Theme; fresh?: boolean } = {},
): Promise<void> {
  await page.addInitScript(
    ([key, value]) => {
      localStorage.setItem(key, value);
    },
    [THEME_KEY, theme] as const,
  );
  const url = fresh ? `${path}${path.includes("?") ? "&" : "?"}fresh` : path;
  await page.goto(url);
  await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
  await expect(page.getByRole("navigation", { name: "Pages" })).toBeVisible();
  await settled(page);
}

/** Waits until what fades in when a page opens is in full colour; loops such as a shimmer go on. */
async function entered(page: Page): Promise<void> {
  await page.waitForFunction(() =>
    document
      .getAnimations()
      .every((a) => a.playState !== "running" || a.effect?.getTiming().iterations === Infinity),
  );
}

/** Fails on any WCAG 2.2 A/AA violation found by axe on the current page. */
export async function expectAccessible(page: Page): Promise<void> {
  await entered(page);
  const results = await new AxeBuilder({ page })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
    .analyze();
  const summary = results.violations.flatMap((v) =>
    v.nodes.map(
      (n) =>
        `${v.id} (${v.impact ?? "n/a"}) at ${n.target.join(" ")}: ${n.html.slice(0, 160)} — ${n.failureSummary ?? ""}`,
    ),
  );
  expect(summary).toEqual([]);
}

/** How far the document and the page can scroll beyond their frames. */
export async function overflow(page: Page) {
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
