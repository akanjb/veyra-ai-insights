import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import type { StartProblem } from "@veyra/contracts";
import "@fontsource-variable/inter";
import "@fontsource-variable/jetbrains-mono";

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
 * The core over Tauri IPC in the app. In a plain browser (development and UI tests only)
 * a synthetic fixture client stands in; it is never part of a production build.
 */
async function createClient(): Promise<ApiClient> {
  if (isTauri()) return createTauriApiClient();
  if (import.meta.env.DEV || import.meta.env.MODE === "fixtures") {
    const { createFixtureApiClient } = await import("@/shared/api/fixtures/fixture-api-client");
    const search = new URLSearchParams(window.location.search);
    return createFixtureApiClient({
      fresh: search.has("fresh"),
      startProblem: search.get("start") as StartProblem | null,
    });
  }
  throw new Error("Veyra must run inside its desktop application.");
}

initTheme();
adoptStyleNonce();
const root = document.getElementById("root");
if (root === null) throw new Error("Missing #root element");
const client = await createClient();
const queries = createQueryClient();

createRoot(root).render(
  <StrictMode>
    <ApiClientProvider client={client}>
      <QueryClientProvider client={queries}>
        <StartGate>
          <RouterProvider router={router} />
        </StartGate>
      </QueryClientProvider>
    </ApiClientProvider>
  </StrictMode>,
);
