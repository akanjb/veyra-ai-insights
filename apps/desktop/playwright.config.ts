/**
 * UI tests of the dashboard in a browser, against the synthetic fixture client (the
 * same one `pnpm dev:sample` serves). They cover the M3 journeys, keyboard use and automated
 * accessibility checks in both themes; the Rust core has its own tests.
 *
 * Projects:
 * - `dev`: the dev server, for journeys and accessibility;
 * - `layout-*`: the layout guards, once per window size;
 * - `webkit` (CI only): the layout guards in the engine macOS and Linux use;
 * - `production-csp`: a production build (fixture mode) served with the Content Security
 *   Policy of tauri.conf.json, to catch what only the strict policy blocks;
 * - `outside-app`: the build the app ships, opened in a browser tab.
 *
 * `PLAYWRIGHT_CHANNEL` picks an installed browser (e.g. `msedge`) instead of the
 * bundled Chromium, so a local run needs no browser download.
 */
import { defineConfig, devices } from "@playwright/test";

const CI = process.env["CI"] !== undefined;
const channel = process.env["PLAYWRIGHT_CHANNEL"];
const viewport = { width: 1440, height: 900 };
// The device preset has a viewport of its own, so ours comes after it.
const browser = {
  ...devices["Desktop Chrome"],
  viewport,
  ...(channel === undefined ? {} : { channel }),
};

/** The smallest window (tauri.conf.json), a common laptop and a large monitor. */
const WINDOWS = [
  { width: 960, height: 640 },
  { width: 1366, height: 768 },
  { width: 1920, height: 1080 },
];
const LAYOUT = "layout.spec.ts";

const DEV_URL = "http://127.0.0.1:1420";
const CSP_URL = "http://127.0.0.1:4181";
const SHIPPED_URL = "http://127.0.0.1:4182";

export default defineConfig({
  testDir: "e2e",
  fullyParallel: false,
  workers: 1,
  forbidOnly: CI,
  retries: CI ? 1 : 0,
  // Failures (with axe's explanation) are printed, so the CI log is the report.
  reporter: "list",
  // The dev server compiles on first request, which can take a while on a cold start.
  timeout: 60_000,
  expect: { timeout: 10_000 },
  use: {
    navigationTimeout: 45_000,
    trace: "retain-on-failure",
  },
  projects: [
    {
      name: "dev",
      testIgnore: ["csp.spec.ts", "outside-app.spec.ts", LAYOUT],
      use: { ...browser, baseURL: DEV_URL },
    },
    ...WINDOWS.map((size) => ({
      name: `layout-${String(size.width)}x${String(size.height)}`,
      testMatch: LAYOUT,
      use: { ...browser, viewport: size, baseURL: DEV_URL },
    })),
    ...(CI
      ? [
          {
            name: "webkit",
            testMatch: LAYOUT,
            use: { ...devices["Desktop Safari"], viewport, baseURL: DEV_URL },
          },
        ]
      : []),
    {
      name: "production-csp",
      testMatch: "csp.spec.ts",
      use: { ...browser, baseURL: CSP_URL },
    },
    {
      name: "outside-app",
      testMatch: "outside-app.spec.ts",
      use: { ...browser, baseURL: SHIPPED_URL },
    },
  ],
  webServer: [
    {
      command: "pnpm dev:sample",
      url: DEV_URL,
      reuseExistingServer: !CI,
      timeout: 120_000,
    },
    {
      command:
        "pnpm exec vite build --mode fixtures --outDir dist-fixtures --emptyOutDir && node ../../tooling/csp/serve-with-csp.js dist-fixtures 4181",
      url: CSP_URL,
      reuseExistingServer: false,
      timeout: 180_000,
    },
    {
      command: "pnpm build && node ../../tooling/csp/serve-with-csp.js dist 4182",
      url: SHIPPED_URL,
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
});
