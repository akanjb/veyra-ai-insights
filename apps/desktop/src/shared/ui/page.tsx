/** Building blocks every analytics page shares (docs/planning/03-ux.md §3). */
import type { MouseEvent, ReactNode } from "react";

import { Card, EmptyState } from "./card";
import { Skeleton, cn } from "./primitives";

/** The KPI strip: the first tile is the hero, wider on large screens. */
export function KpiGrid({ children }: { children: ReactNode }) {
  return (
    <div className="grid grid-cols-2 gap-3 md:grid-cols-3 xl:grid-cols-[minmax(0,2fr)_repeat(5,minmax(0,1fr))]">
      {children}
    </div>
  );
}

/** Placeholders shaped like a page: a KPI strip and a primary chart. */
export function PageSkeleton({ label }: { label: string }) {
  return (
    <div className="grid gap-4" aria-busy="true" aria-label={label}>
      <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
        {Array.from({ length: 4 }, (_, i) => (
          <Skeleton key={i} className="h-28" />
        ))}
      </div>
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

/** Two cards side by side on wide screens, stacked below 1100 px. */
export function CardGrid({ children }: { children: ReactNode }) {
  return <div className="grid gap-4 xl:grid-cols-2">{children}</div>;
}
