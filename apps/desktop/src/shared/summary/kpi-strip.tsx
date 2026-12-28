import type { OverviewKpis } from "@veyra/contracts";

import type { Measure } from "../filters";
import { MEASURE, fmt } from "../format";
import { KpiGrid, KpiTile, Tip } from "../ui";

import { dailyTotals, type UsageSummary } from "./summary-model";

type KpiKey = keyof OverviewKpis;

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

/** The KPI behind each chart measure. */
const HERO: Readonly<Record<Measure, KpiKey>> = {
  tokens: "tokens",
  cost: "costNanoUsd",
  requests: "requests",
};

const ORDER: readonly KpiKey[] = [
  "tokens",
  "costNanoUsd",
  "requests",
  "sessions",
  "activeMs",
  "cacheHitRatio",
];

/** The Tokens tile's two parts, so that repeated context is not taken for new work. */
function SplitNote({ split }: { split: NonNullable<UsageSummary["tokenSplit"]> }) {
  const { format } = MEASURE.tokens;
  return (
    <Tip content="Every request sends the whole conversation again. The provider reads most of the earlier part from its cache, at a fraction of the normal input price. New tokens are everything else: what the model wrote and the input it had to process.">
      <p tabIndex={0} className="text-xs text-muted">
        <span data-numeric className="font-medium text-text">
          {format(split.fresh)}
        </span>{" "}
        new, <span data-numeric>{format(split.reread)}</span> re-read from cache
      </p>
    </Tip>
  );
}

/** One hero number for the selected measure, then the supporting tiles (§3). */
export function KpiStrip({ summary, measure }: { summary: UsageSummary; measure: Measure }) {
  const hero = HERO[measure];
  const tile = (key: KpiKey, isHero: boolean) => {
    const meta = TILES[key];
    return (
      <KpiTile
        key={key}
        label={meta.label}
        kpi={summary.kpis[key]}
        format={meta.format}
        {...(meta.exact === undefined ? {} : { exact: meta.exact })}
        {...(meta.derived === true ? { accuracy: "derived" as const } : {})}
        hero={isHero}
        {...(isHero ? { trend: dailyTotals(summary, measure) } : {})}
        {...(key === "tokens" && summary.tokenSplit !== null
          ? { note: <SplitNote split={summary.tokenSplit} /> }
          : {})}
      />
    );
  };
  return (
    <KpiGrid>
      {tile(hero, true)}
      {ORDER.filter((k) => k !== hero).map((k) => tile(k, false))}
    </KpiGrid>
  );
}
