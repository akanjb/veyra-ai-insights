/** Building blocks every analytics page shares (docs/planning/03-ux.md §3). */
import type { MouseEvent, ReactNode } from "react";

import { Card, EmptyState } from "./card";
import { HERO_SPAN } from "./metrics";
import { Skeleton, cn } from "./primitives";

/**
 * The KPI strip: one row on large screens for any number of tiles, the first of which is
 * the hero and twice as wide.
 */
export function KpiGrid({ children }: { children: ReactNode }) {
  return (
    <div className="grid grid-cols-2 gap-3 md:grid-cols-3 xl:auto-cols-fr xl:grid-flow-col xl:grid-cols-none">
      {children}
    </div>
  );
}

/** Placeholders shaped like a page: a KPI strip of `tiles` and a primary chart. */
export function PageSkeleton({ label, tiles = 6 }: { label: string; tiles?: number }) {
  return (
    <div className="grid gap-4" aria-busy="true" aria-label={label}>
      <KpiGrid>
        {Array.from({ length: tiles }, (_, i) => (
          <Skeleton key={i} className={cn("h-28", i === 0 && HERO_SPAN)} />
        ))}
      </KpiGrid>
      <Skeleton className="h-80" />
    </div>
  );
}

function ignoreClick(event: MouseEvent) {
  event.preventDefault();
  event.stopPropagation();
}

/**
 * A page's content. While `refreshing` it still shows the previous filter's results, so it
 * is dimmed, marked busy and ignores clicks: they would act on rows of the old scope.
 */
export function PageBody({ refreshing, children }: { refreshing: boolean; children: ReactNode }) {
  return (
    <div
      className={cn("grid gap-4 transition-opacity delay-150", refreshing && "opacity-50")}
      aria-busy={refreshing}
      onClickCapture={refreshing ? ignoreClick : undefined}
    >
      {children}
    </div>
  );
}

/** Shown in place of a page's charts when the scope holds no usage. */
export function NoUsageCard({ title = "Usage" }: { title?: string }) {
  return (
    <Card title={title}>
      <EmptyState title="No usage recorded in this period">
        Try a longer period, remove filters, or check that a source is enabled under Sources &amp;
        Health.
      </EmptyState>
    </Card>
  );
}

/** In place of a detail page whose address names nothing that is stored. */
export function NotFound({ what }: { what: "project" | "session" }) {
  return (
    <EmptyState title={`This ${what} does not exist`}>
      The address may be incomplete, or the {what} was deleted.
    </EmptyState>
  );
}

/** Usage exists, but this page has nothing to show for it; says why. */
export function NothingToShowCard({
  title,
  reason,
  children,
}: {
  title: string;
  reason: string;
  children: ReactNode;
}) {
  return (
    <Card title={title}>
      <EmptyState title={reason}>{children}</EmptyState>
    </Card>
  );
}

/** Two cards side by side on wide screens, stacked below 1280 px. */
export function CardGrid({ children }: { children: ReactNode }) {
  return <div className="grid gap-4 xl:grid-cols-2">{children}</div>;
}
