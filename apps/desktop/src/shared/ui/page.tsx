/** Building blocks every analytics page shares (docs/planning/03-ux.md §3). */
import type { MouseEvent, ReactNode } from "react";

import { Card, EmptyState } from "./card";
import { Skeleton, cn } from "./primitives";

/**
 * The page's figures in one quiet strip, divided by hairlines: all in one row where a page
 * is wide enough, then three, two or one in a row, the last row always filled. A figure is
 * never narrower than its text.
 */
export function KpiGrid({ children }: { children: ReactNode }) {
  return (
    <div className="flex flex-wrap gap-px overflow-hidden rounded-card border border-border bg-border shadow-card">
      {children}
    </div>
  );
}

/** Placeholders shaped like a page: a strip of figures, the chart card and two cards. */
export function PageSkeleton({ label }: { label: string }) {
  return (
    <div className="@container/page grid gap-3.5" aria-busy="true" aria-label={label}>
      <Skeleton className="h-22.5" />
      <Skeleton className="h-87 rounded-feature" />
      <CardGrid>
        <Skeleton className="h-65.5" />
        <Skeleton className="h-65.5" />
      </CardGrid>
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
      className={cn(
        "@container/page rise-in grid gap-3.5 transition-opacity delay-150",
        refreshing && "opacity-50",
      )}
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

/** Two cards side by side where the page has room for them, else stacked. */
export function CardGrid({ children }: { children: ReactNode }) {
  return <div className="grid gap-3.5 @min-[980px]/page:grid-cols-2">{children}</div>;
}
