import type { Kpi } from "@veyra/contracts";
import type { ReactNode } from "react";

import { fmt } from "../format";
import { AccuracyMark, type AccuracyLabel } from "./accuracy";
import { Tip, cn } from "./primitives";

/** More days than this only blur in a line this small. */
const SPARK_POINTS = 20;

/** A tiny trend line; decorative (the values are shown in full elsewhere). */
export function Sparkline({
  values,
  className,
}: {
  values: readonly number[];
  className?: string;
}) {
  const every = Math.max(1, Math.floor(values.length / SPARK_POINTS));
  const shown = values.filter((_, i) => (values.length - 1 - i) % every === 0);
  if (shown.length < 2) return null;
  const min = Math.min(...shown);
  const range = Math.max(...shown) - min || 1;
  const points = shown.map(
    (v, i) =>
      `${((i * 100) / (shown.length - 1)).toFixed(2)},${(16 - ((v - min) / range) * 14).toFixed(2)}`,
  );
  return (
    <svg
      viewBox="0 0 100 18"
      preserveAspectRatio="none"
      aria-hidden
      className={cn("h-4.5 w-full min-w-0", className)}
    >
      <polyline
        points={points.join(" ")}
        fill="none"
        stroke="currentColor"
        strokeWidth="1.6"
        strokeLinecap="round"
        strokeLinejoin="round"
        vectorEffect="non-scaling-stroke"
      />
    </svg>
  );
}

/**
 * The change since the previous period. In a neutral colour on purpose: more usage is
 * neither good nor bad (semantic colours are for states only).
 */
function Change({ kpi }: { kpi: Kpi }) {
  if (kpi.change === null) return null;
  const [arrow, word] =
    kpi.change > 0 ? ["↑", "up"] : kpi.change < 0 ? ["↓", "down"] : ["→", "unchanged,"];
  return (
    <span data-numeric className="whitespace-nowrap">
      <span aria-hidden>{arrow} </span>
      <span className="sr-only">{word} </span>
      {fmt.percent(Math.abs(kpi.change))}
      <span className="sr-only"> versus the previous period</span>
    </span>
  );
}

interface KpiTileProps {
  label: string;
  kpi: Kpi;
  format: (value: number | null) => string;
  /** Full-precision value shown on hover. */
  exact?: (value: number | null) => string;
  accuracy?: AccuracyLabel | null;
  /** The first figure is wider than the others where all share one row. */
  hero?: boolean;
  trend?: readonly number[] | undefined;
  /** What the value is made of, in place of its trend. */
  note?: ReactNode;
  /** More about the figure, after its definition. */
  details?: ReactNode;
  /** Whether the page shows this figure over time; only figures that can be chosen say so. */
  chosen?: boolean | undefined;
  onChoose?: (() => void) | undefined;
}

/** What a figure means and its full value, on hover and focus. */
function Details({ kpi, format, exact = format, details }: KpiTileProps) {
  return (
    <span className="grid gap-1">
      <span>{kpi.definition}</span>
      {details}
      <span data-numeric className="text-muted">
        {exact(kpi.value)}
        {kpi.previous === null ? null : `, before ${exact(kpi.previous)}`}
        {kpi.change === null && kpi.previous !== null ? " (no change to show from zero)" : null}
      </span>
    </span>
  );
}

/** More characters than this need a smaller size to fit a figure's place in the strip. */
const LONG_VALUE = 10;

/** One figure of a {@link KpiGrid}; a button where the page's chart can show it. */
export function KpiTile(props: KpiTileProps) {
  const { label, kpi, format, accuracy, hero = false, trend, note, chosen, onChoose } = props;
  const value = format(kpi.value);
  const className = cn(
    "group/figure relative flex h-22.5 max-w-full grow basis-full flex-col justify-center bg-surface px-3.75 text-left whitespace-nowrap focus-visible:-outline-offset-2 @min-[360px]/page:basis-[40%] @min-[640px]/page:basis-[30%] @min-[980px]/page:basis-0",
    hero && "@min-[980px]/page:grow-[1.5]",
  );
  const content = (
    <>
      <span className="flex items-center gap-1.5 text-[11.5px] font-semibold text-subtle group-aria-pressed/figure:text-text">
        <span>{label}</span>
        <AccuracyMark kind={accuracy === undefined ? kpi.accuracy : accuracy} />
      </span>
      <span
        data-numeric
        className={cn(
          "leading-snug font-bold tracking-[-0.03em]",
          value.length > LONG_VALUE ? "text-[18px]" : "text-[21px]",
        )}
      >
        {value}
      </span>
      <span className="flex h-4.5 items-center gap-2 text-[11px] text-muted">
        <Change kpi={kpi} />
        {note !== undefined ? (
          <span className="min-w-0 truncate">{note}</span>
        ) : trend === undefined ? null : (
          <Sparkline
            values={trend}
            className="flex-1 text-(--data-other) group-aria-pressed/figure:text-accent"
          />
        )}
      </span>
    </>
  );
  return (
    <Tip content={<Details {...props} />}>
      {onChoose === undefined ? (
        <div tabIndex={0} className={className}>
          {content}
        </div>
      ) : (
        <button
          type="button"
          aria-pressed={chosen === true}
          onClick={onChoose}
          className={cn(
            className,
            "transition-colors duration-150 hover:bg-gray-3",
            // The logo's line marks the figure the page shows.
            "after:absolute after:inset-x-0 after:bottom-0 after:h-0.75 after:origin-left after:scale-x-0 after:bg-(image:--brand-line) after:transition-transform after:duration-350 after:ease-out aria-pressed:after:scale-x-100",
          )}
        >
          {content}
        </button>
      )}
    </Tip>
  );
}
