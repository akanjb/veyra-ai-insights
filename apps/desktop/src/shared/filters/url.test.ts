/** Filter changes against the real router, whose root route retains the filter keys. */
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  retainSearchParams,
} from "@tanstack/react-router";
import { describe, expect, it } from "vitest";

import { FILTER_KEYS, PAGE_KEY, filterState, toSearch, validateSearch } from "./filters";
import { replaceKeys } from "./url";

const OWNED = [...FILTER_KEYS, PAGE_KEY];

/** A router configured like the app's, opened at `url`. */
async function routerAt(url: string) {
  const root = createRootRoute({
    validateSearch,
    search: { middlewares: [retainSearchParams([...FILTER_KEYS])] },
  });
  const usage = createRoute({ getParentRoute: () => root, path: "/usage" });
  const sessions = createRoute({
    getParentRoute: () => root,
    path: "/sessions",
    validateSearch: (raw: Record<string, unknown>) =>
      raw[PAGE_KEY] === undefined ? {} : { page: Number(raw[PAGE_KEY]) },
  });
  const router = createRouter({
    routeTree: root.addChildren([usage, sessions]),
    history: createMemoryHistory({ initialEntries: [url] }),
  });
  await router.load();
  return router;
}

/**
 * The URL that navigating from `url` with `options` leads to. Built, not visited: the
 * router's Node build ignores `navigate`, which builds its URL the same way.
 */
async function urlAfter(url: string, options: Record<string, unknown>): Promise<string> {
  const router = await routerAt(url);
  return router.buildLocation({ ...options, _includeValidateSearch: true } as never).href;
}

/** The URL after setting the filters to `next` on the current page. */
function after(url: string, next: Record<string, unknown>): Promise<string> {
  return urlAfter(url, {
    to: ".",
    search: (previous: Record<string, unknown>) =>
      replaceKeys(previous, OWNED, toSearch(filterState(validateSearch(next)))),
  });
}

describe("replacing filters in the URL", () => {
  it("returns every filter to its default", async () => {
    expect(await after("/usage?range=7d", { range: "30d" })).toBe("/usage");
    expect(await after("/usage?m=cost", {})).toBe("/usage");
    expect(await after("/usage?cmp=none", {})).toBe("/usage");
    expect(await after("/usage?model=claude-opus-5-5&project=x", {})).toBe("/usage");
  });

  it("drops the bounds of a custom period with the period", async () => {
    const custom = "/usage?range=custom&from=2026-10-01&to=2026-10-31";
    expect(await after(custom, { range: "7d" })).toBe("/usage?range=7d");
  });

  it("returns a list to its first page", async () => {
    expect(await after("/sessions?page=5", { range: "today" })).toBe("/sessions?range=today");
  });
});

describe("moving between pages", () => {
  it("keeps the filters and leaves the page's own keys behind", async () => {
    expect(await urlAfter("/sessions?range=7d&page=2", { to: "/usage" })).toBe("/usage?range=7d");
  });
});
