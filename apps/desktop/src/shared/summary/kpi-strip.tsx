import type { OverviewKpis } from "@veyra/contracts";

import { rankMeasure, type PageMeasure } from "../filters";
import { MEASURE, fmt } from "../format";
import { KpiGrid, KpiTile } from "../ui";

import { dailyTotals, type UsageSummary } from "./summary-model";

export type KpiKey = keyof OverviewKpis;

/** Each headline tile: its label and formatting. Measures reuse the measure registry. */
const TILES: Readonly<
  Record<
    KpiKey,
    {
      label: string;
      format: (v: number | null) => string;
      exact?: (v: number | null) => string;
      derived?: boolean;
    }
  >
> = {
  tokens: {
    label: MEASURE.tokens.label,
    format: MEASURE.tokens.format,
    exact: MEASURE.tokens.exact,
  },
  costNanoUsd: {
    label: MEASURE.cost.label,
    format: MEASURE.cost.format,
    exact: MEASURE.cost.exact,
  },
  requests: {
    label: MEASURE.requests.label,
    format: MEASURE.requests.format,
    exact: MEASURE.requests.exact,
  },
  sessions: { label: "Sessions", format: (v) => fmt.integer(v) },
  activeMs: { label: "Active time", format: (v) => fmt.duration(v), derived: true },
  cacheHitRatio: { label: "Cache hit ratio", format: (v) => fmt.percent(v) },
};

/** The figures the page's chart can show over time. */
const MEASURE_OF: Partial<Record<KpiKey, PageMeasure>> = {
  tokens: "tokens",
  costNanoUsd: "cost",
  requests: "requests",
  sessions: "sessions",
};

const ORDER: readonly KpiKey[] = [
  "tokens",
  "costNanoUsd",
  "requests",
  "sessions",
  "activeMs",
  "cacheHitRatio",
];

/** The two parts of the tokens, so that repeated context is not taken for new work. */
function SplitNote({ split }: { split: NonNullable<UsageSummary["tokenSplit"]> }) {
  const { format } = MEASURE.tokens;
  return (
    <span className="text-subtle">
      {format(split.fresh)} new · {format(split.reread)} re-read
      <span className="sr-only"> from cache</span>
    </span>
  );
}

const SPLIT_DETAILS =
  "Every request sends the whole conversation again. The provider reads most of the earlier part from its cache, at a fraction of the normal input price: these are re-read tokens. New tokens are everything else: what the model wrote and the input it had to process.";

/** The trend line of a figure: from the summary where it has one, else as given. */
function trendOf(
  key: KpiKey,
  summary: UsageSummary,
  trends: Partial<Record<KpiKey, readonly number[]>>,
): readonly number[] | undefined {
  const measure = MEASURE_OF[key];
  if (measure === undefined || rankMeasure(measure) !== measure) return trends[key];
  return dailyTotals(summary, measure);
}

/**
 * The headline figures (§3). Choosing one that is a measure shows it in the page's chart;
 * `measures` are those the page has a chart for.
 */
export function KpiStrip({
  summary,
  measure,
  measures,
  trends = {},
  onMeasure,
}: {
  summary: UsageSummary;
  measure: PageMeasure;
  measures: readonly PageMeasure[];
  /** Values per day of the figures the summary only has in total. */
  trends?: Partial<Record<KpiKey, readonly number[]>>;
  onMeasure: (measure: PageMeasure) => void;
}) {
  return (
    <KpiGrid>
      {ORDER.map((key) => {
        const meta = TILES[key];
        const own = MEASURE_OF[key];
        const choice = own !== undefined && measures.includes(own) ? own : undefined;
        const split = key === "tokens" ? summary.tokenSplit : null;
        return (
          <KpiTile
            key={key}
            label={meta.label}
            kpi={summary.kpis[key]}
            format={meta.format}
            {...(meta.exact === undefined ? {} : { exact: meta.exact })}
            {...(meta.derived === true ? { accuracy: "derived" as const } : {})}
            hero={key === "tokens"}
            trend={trendOf(key, summary, trends)}
            {...(split === null
              ? {}
              : { note: <SplitNote split={split} />, details: SPLIT_DETAILS })}
            {...(choice === undefined
              ? {}
              : {
                  chosen: choice === measure,
                  onChoose: () => {
                    onMeasure(choice);
                  },
                })}
          />
        );
      })}
    </KpiGrid>
  );
}
