import { useCallback, useMemo, useState } from "react";
import { Outlet, useLocation, useNavigate } from "@tanstack/react-router";
import type { SourceSummary } from "@veyra/contracts";

import { Welcome } from "@/modules/sources";
import { useCommand, useCommandMutation, useLiveRefresh } from "@/shared/api";
import { useFilters, type Filters } from "@/shared/filters";
import { TipProvider } from "@/shared/ui";

import { ErrorBoundary } from "../error-boundary";
import { pageFor, type PageHeading } from "../navigation";
import { SCOPED_ACTION_PREFIX, actions, type Action } from "./actions";
import { CommandPalette, ShortcutHelp } from "./command-palette";
import { Header } from "./header";
import { QueryBar } from "./query-bar";
import { Sidebar } from "./sidebar";
import { useShortcuts } from "./use-shortcuts";
import { useSidebar } from "./use-sidebar";

/** Open/closed state of the shell's panels. */
function usePanels() {
  const sidebar = useSidebar();
  const [palette, setPalette] = useState(false);
  const [help, setHelp] = useState(false);
  const openPalette = useCallback(() => {
    setPalette(true);
  }, []);
  return { ...sidebar, palette, setPalette, openPalette, help, setHelp };
}

/** The action list for the palette and shortcuts. */
function useActions(filters: Filters, panels: ReturnType<typeof usePanels>): Action[] {
  const navigate = useNavigate();
  const { mutate: rescan } = useCommandMutation("request_rescan");
  const { toggleSidebar, setHelp } = panels;
  return useMemo(
    () =>
      actions({
        filters,
        navigate: (to) => {
          // The root route keeps the filters; the page's own search keys stay behind.
          void navigate({ to } as never);
        },
        toggleSidebar,
        openHelp: () => {
          setHelp(true);
        },
        rescan: () => {
          rescan({});
        },
      }),
    [filters, navigate, rescan, toggleSidebar, setHelp],
  );
}

/** Whether to welcome the user instead of showing a page: no source is enabled yet. */
function useFirstRun(sources: readonly SourceSummary[] | undefined, page: PageHeading) {
  const [skipped, setSkipped] = useState(false);
  const skip = useCallback(() => {
    setSkipped(true);
  }, []);
  const none = sources !== undefined && !sources.some((s) => s.enabled);
  return { firstRun: none && !skipped && page.to !== "/sources", skip };
}

/** Says that the numbers are made up, in the mode for dashboard development and UI tests. */
function SampleDataNotice() {
  if (import.meta.env.MODE !== "fixtures") return null;
  return (
    <p
      role="note"
      className="border-b border-border bg-raised px-6 py-1.5 text-center text-xs text-text"
    >
      <strong className="font-semibold">Sample data.</strong> These numbers are made up. Open the
      Veyra app to see your own usage.
    </p>
  );
}

/** The product frame: sidebar, header, query bar, page, palette and shortcuts. */
export function AppShell() {
  const lastChange = useLiveRefresh();
  const sources = useCommand("list_sources", {}).data?.sources;
  const filters = useFilters();
  const { pathname } = useLocation();
  const page = pageFor(pathname);
  const panels = usePanels();
  const list = useActions(filters, panels);
  useShortcuts(
    page.scoped ? list : list.filter((a) => !a.id.startsWith(SCOPED_ACTION_PREFIX)),
    panels.openPalette,
  );
  const { firstRun, skip } = useFirstRun(sources, page);
  return (
    <TipProvider delayDuration={250}>
      <a
        href="#main"
        className="sr-only focus:not-sr-only focus:absolute focus:top-2 focus:left-2 focus:z-50 focus:rounded-control focus:bg-raised focus:px-3 focus:py-2"
      >
        Skip to content
      </a>
      <div className="flex h-screen overflow-hidden">
        <Sidebar collapsed={panels.collapsed} onToggle={panels.toggleSidebar} />
        <div className="flex min-w-0 flex-1 flex-col">
          <SampleDataNotice />
          <Header
            page={page}
            sources={sources ?? []}
            lastChange={lastChange}
            onOpenPalette={panels.openPalette}
          />
          {page.scoped && !firstRun ? <QueryBar filters={filters} /> : null}
          {/* The only page scroller. It is positioned so absolutely placed content, such as
              screen-reader captions, stays inside it instead of stretching the document. */}
          <main
            id="main"
            tabIndex={-1}
            className="relative min-h-0 flex-1 overflow-auto overscroll-contain px-6 py-5"
          >
            <ErrorBoundary key={pathname}>
              {firstRun ? <Welcome sources={sources ?? []} onSkip={skip} /> : <Outlet />}
            </ErrorBoundary>
          </main>
        </div>
      </div>
      <CommandPalette open={panels.palette} onOpenChange={panels.setPalette} actions={list} />
      <ShortcutHelp open={panels.help} onOpenChange={panels.setHelp} actions={list} />
    </TipProvider>
  );
}
