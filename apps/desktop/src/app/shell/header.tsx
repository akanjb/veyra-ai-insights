import { useEffect, useState, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import type { SourceSummary } from "@veyra/contracts";
import { Download, Search, SlidersHorizontal } from "lucide-react";

import { HealthDot, overallHealth } from "@/modules/sources";
import { useCommand } from "@/shared/api";
import { ExportDialog, defaultPreset } from "@/shared/export";
import { clearDimensions, rankMeasure, toScope, toggleValue, type Filters } from "@/shared/filters";
import { fmt } from "@/shared/format";
import { Button, CoverageMeter, Kbd, Tip } from "@/shared/ui";

import type { PageHeading } from "../navigation";
import { activeFilters, filterOptions } from "./filter-options";
import { FiltersSheet } from "./filters-sheet";
import { ActiveFilters, QueryControls } from "./query-controls";

/** Re-renders periodically so relative times ("12s ago") stay current. */
function useNow(intervalMs: number): number {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => {
      setNow(Date.now());
    }, intervalMs);
    return () => {
      clearInterval(timer);
    };
  }, [intervalMs]);
  return now;
}

/** How fresh the data is, whether its sources are healthy, and how accurate it is. */
function Status({
  sources,
  lastChange,
  coverage,
}: {
  sources: readonly SourceSummary[];
  lastChange: number | null;
  coverage: ReactNode;
}) {
  const now = useNow(15_000);
  const enabled = sources.filter((s) => s.enabled);
  const status = overallHealth(sources);
  const updated = Math.max(lastChange ?? 0, ...enabled.map((s) => s.lastSuccessAt ?? 0));
  return (
    <div className="flex flex-wrap items-center gap-x-1.5 text-[11.5px] text-subtle">
      <HealthDot tone={status.tone} />
      {updated > 0 ? (
        <>
          <span data-numeric>Updated {fmt.ago(updated, now)}</span>
          <span aria-hidden>·</span>
        </>
      ) : null}
      <Tip content="Open Sources & Health">
        <Link to="/sources" className="hover:text-text">
          {status.label}
        </Link>
      </Tip>
      {coverage}
    </div>
  );
}

/** The period, comparison, filters and export of a page that shows usage. */
function ScopeControls({ page, filters }: { page: PageHeading; filters: Filters }) {
  const [filtering, setFiltering] = useState(false);
  const [exporting, setExporting] = useState(false);
  const { state, setState } = filters;
  const { options, active } = useFilterChoices(filters);
  const openFilters = () => {
    setFiltering(true);
  };
  return (
    <>
      <QueryControls filters={filters} onCustomPeriod={openFilters} />
      <Button onClick={openFilters}>
        <SlidersHorizontal size={14} aria-hidden />
        Filters{active.length > 0 ? ` (${String(active.length)})` : ""}
      </Button>
      <FiltersSheet
        open={filtering}
        onOpenChange={setFiltering}
        state={state}
        options={options}
        onChange={setState}
      />
      <Button
        variant="primary"
        className="order-last"
        onClick={() => {
          setExporting(true);
        }}
        aria-label="Export report"
      >
        <Download size={14} aria-hidden />
        Export
      </Button>
      {exporting && page.to !== null ? (
        <ExportDialog
          initialPreset={defaultPreset(page.to)}
          onClose={() => {
            setExporting(false);
          }}
        />
      ) : null}
    </>
  );
}

/** Filter choices from the unfiltered period, so filtering never hides alternatives. */
function useFilterChoices({ state, today, timeZone }: Filters) {
  const unfiltered = toScope(clearDimensions(state), today, timeZone);
  const options = filterOptions(
    useCommand("get_overview", { scope: unfiltered, rankBy: rankMeasure(state.measure) }).data,
  );
  return { options, active: activeFilters(state, options) };
}

/** The accuracy of what the page shows. */
function Coverage({ filters }: { filters: Filters }) {
  const composition = useCommand("get_overview", {
    scope: filters.scope,
    rankBy: rankMeasure(filters.state.measure),
  }).data?.composition;
  return (
    <>
      <span aria-hidden>·</span>
      <CoverageMeter composition={composition} />
    </>
  );
}

function FilterRow({ filters }: { filters: Filters }) {
  const { state, setState } = filters;
  return (
    <ActiveFilters
      filters={useFilterChoices(filters).active}
      onRemove={(filter) => {
        setState(toggleValue(state, filter.dimension, filter.value));
      }}
    />
  );
}

/**
 * Page title and status, and everything that decides what the page shows (§2.2), in one row.
 * Its edges line up with the page's cards.
 */
export function Header({
  page,
  filters,
  sources,
  lastChange,
  onOpenPalette,
}: {
  page: PageHeading;
  filters: Filters;
  sources: readonly SourceSummary[];
  lastChange: number | null;
  onOpenPalette: () => void;
}) {
  return (
    <header className="@container/header grid shrink-0 gap-2.5 px-5 pt-4 pb-3.5">
      <div className="flex flex-wrap items-center gap-x-2 gap-y-2.5">
        <div className="min-w-40 flex-1">
          <h1 className="truncate text-[21px] leading-tight font-bold tracking-[-0.03em]">
            <span title={page.purpose}>{page.title}</span>
          </h1>
          <Status
            sources={sources}
            lastChange={lastChange}
            coverage={page.scoped ? <Coverage filters={filters} /> : null}
          />
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          {page.scoped ? <ScopeControls page={page} filters={filters} /> : null}
          <Button
            onClick={onOpenPalette}
            // Contains the visible text, so speech users can say what they see (WCAG 2.5.3).
            aria-label="Open command palette with Ctrl K"
          >
            <Search size={14} aria-hidden />
            {/* The shortcut shows where there is room for it. */}
            <span className="hidden @min-[940px]/header:inline">
              <Kbd>Ctrl K</Kbd>
            </span>
          </Button>
        </div>
      </div>
      {page.scoped ? <FilterRow filters={filters} /> : null}
    </header>
  );
}
