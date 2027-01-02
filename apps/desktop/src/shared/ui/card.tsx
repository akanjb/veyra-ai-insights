import { useState, type ReactNode } from "react";
import { Info, Table2, LineChart, TriangleAlert } from "lucide-react";

import { userMessage } from "../api";
import { AccuracyBadge, accuracyHint, type AccuracyLabel } from "./accuracy";
import { ChartSurface, chartCardStyle, useChartSurface } from "./chart-surface";
import { Button, Tip, cn } from "./primitives";

interface CardProps {
  title: string;
  /** The metric definition, shown from the ⓘ icon. */
  definition?: string;
  accuracy?: AccuracyLabel | null;
  actions?: ReactNode;
  className?: string;
  children: ReactNode;
}

/**
 * Makes the card in it the chart card, the one focal point of a page: the logo's own deep
 * surface, or white if that is chosen in Settings.
 */
export function ChartFocus({ children }: { children: ReactNode }) {
  return <ChartSurface value={chartCardStyle.use()}>{children}</ChartSurface>;
}

function CardHeader({
  title,
  definition,
  accuracy = null,
  actions,
  focal,
}: Omit<CardProps, "children" | "className"> & { focal: boolean }) {
  // Exact is the rule, so it is said with the definition; only what is not exact stands out.
  const exact = accuracy === "exact" && definition !== undefined;
  return (
    // Actions that do not fit beside the title move below it.
    <header
      className={cn(
        "flex flex-wrap items-center gap-x-2 gap-y-1 py-2",
        focal ? "min-h-13 pr-4.5 pl-5" : "min-h-11.5 pr-2.5 pl-4",
      )}
    >
      <div className="flex max-w-full min-w-0 items-center gap-2">
        <h2
          className={cn(
            "min-w-0 font-semibold tracking-[-0.01em]",
            focal ? "text-[15px]" : "text-[13.5px]",
          )}
        >
          {title}
        </h2>
        {definition === undefined ? null : (
          <Tip content={exact ? `${definition} ${accuracyHint("exact")}` : definition}>
            <button
              type="button"
              aria-label={`About ${title}`}
              className="text-subtle hover:text-text"
            >
              <Info size={14} aria-hidden />
            </button>
          </Tip>
        )}
        <AccuracyBadge kind={exact ? null : accuracy} />
      </div>
      <div className="ml-auto flex max-w-full flex-wrap items-center justify-end gap-1">
        {actions}
      </div>
    </header>
  );
}

/** A dashboard card: title, definition, accuracy and actions over its content. */
export function Card({ className, children, ...header }: CardProps) {
  const surface = useChartSurface();
  const focal = surface !== null;
  return (
    <section
      aria-label={header.title}
      data-chart-card={surface ?? undefined}
      className={cn(
        "flex min-w-0 flex-col border",
        focal
          ? "rounded-feature border-(--chart-card-edge) bg-surface bg-(image:--chart-card-fill) text-text shadow-(--chart-card-shadow)"
          : "rounded-card border-border bg-surface shadow-card",
        className,
      )}
    >
      <CardHeader {...header} focal={focal} />
      <div className={cn("min-h-0 flex-1", focal ? "px-5 pr-4.5 pb-3" : "px-4 pb-3.5")}>
        {children}
      </div>
    </section>
  );
}

/**
 * A card body that shows a chart or its table twin (every chart has one: §5.2).
 * `chart` and `table` render the same data.
 */
export function ChartCard(
  props: Omit<CardProps, "children"> & {
    /** What the chart shows, in a row above it that the table keeps too. */
    controls?: ReactNode;
    chart: ReactNode;
    table: ReactNode;
  },
) {
  const [asTable, setAsTable] = useState(false);
  return (
    <Card
      {...props}
      actions={
        <>
          {props.actions}
          <Tip content={asTable ? "Show chart" : "Show table"}>
            <Button
              variant="ghost"
              size="sm"
              aria-label={
                asTable ? `Show ${props.title} as a chart` : `Show ${props.title} as a table`
              }
              aria-pressed={asTable}
              onClick={() => {
                setAsTable((v) => !v);
              }}
            >
              {asTable ? <LineChart size={14} aria-hidden /> : <Table2 size={14} aria-hidden />}
            </Button>
          </Tip>
        </>
      }
    >
      {props.controls}
      {asTable ? <div className="max-h-80 overflow-auto">{props.table}</div> : props.chart}
    </Card>
  );
}

export function EmptyState({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="grid place-items-center gap-1 py-10 text-center">
      <p className="text-sm font-medium">{title}</p>
      {children === undefined ? null : (
        <div className="max-w-md text-sm text-muted">{children}</div>
      )}
    </div>
  );
}

/** A card-level error with retry; shows the correlation id for support, never internals. */
export function ErrorState({ error, onRetry }: { error: Error; onRetry?: () => void }) {
  return (
    <div role="alert" className="grid place-items-center gap-2 py-8 text-center">
      <TriangleAlert size={18} className="text-warning" aria-hidden />
      <p className="max-w-md text-sm text-muted">{userMessage(error)}</p>
      {onRetry === undefined ? null : (
        <Button size="sm" onClick={onRetry}>
          Retry
        </Button>
      )}
    </div>
  );
}
