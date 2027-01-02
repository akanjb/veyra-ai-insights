import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import type { StartProblem } from "@veyra/contracts";
import "@fontsource-variable/inter";
import "@fontsource-variable/jetbrains-mono";

import { OutsideApp } from "@/app/outside-app";
import { router } from "@/app/router";
import { StartGate } from "@/app/start-gate";
import { initTheme } from "@/app/theme";
import {
  ApiClientProvider,
  createQueryClient,
  createTauriApiClient,
  isTauri,
  type ApiClient,
} from "@/shared/api";
import { adoptStyleNonce } from "@/shared/ui";
import "@/styles/global.css";

/**
 * The core over Tauri IPC in the app. The sample-data mode (dashboard development and UI
 * tests) has a synthetic client instead, which is never part of a production build. Any
 * other browser tab has no core and so no client: made-up numbers must never pass for
 * the user's own.
 */
async function createClient(): Promise<ApiClient | null> {
  if (isTauri()) return createTauriApiClient();
  if (import.meta.env.MODE === "fixtures") {
    const { createFixtureApiClient } = await import("@/shared/api/fixtures/fixture-api-client");
    const search = new URLSearchParams(window.location.search);
    return createFixtureApiClient({
      fresh: search.has("fresh"),
      firstOpen: search.has("firstOpen"),
      startProblem: search.get("start") as StartProblem | null,
    });
  }
  return null;
}

function Dashboard({ client }: { client: ApiClient }) {
  return (
    <ApiClientProvider client={client}>
      <QueryClientProvider client={queries}>
        <StartGate>
          <RouterProvider router={router} />
        </StartGate>
      </QueryClientProvider>
    </ApiClientProvider>
  );
}

initTheme();
adoptStyleNonce();
const root = document.getElementById("root");
if (root === null) throw new Error("Missing #root element");
const client = await createClient();
const queries = createQueryClient();

createRoot(root).render(
  <StrictMode>{client === null ? <OutsideApp /> : <Dashboard client={client} />}</StrictMode>,
);
