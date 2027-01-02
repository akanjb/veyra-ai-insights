import { RankTable, Ranking, useChartTheme } from "../charts";
import type { Measure } from "../filters";
import { MEASURE } from "../format";
import { ChartCard, ChartFocus } from "../ui";

import { modelItems, trendInput, type UsageSummary } from "./summary-model";
import { TrendPanel, useHiddenApps } from "./trend-panel";

interface CardProps {
  summary: UsageSummary;
  measure: Measure;
}

/** The daily trend of a measure, stacked by application. */
export function TrendCard({
  summary,
  measure,
  onSelectDate,
}: CardProps & { onSelectDate: (date: string, until?: string) => void }) {
  return (
    <ChartFocus>
      <AppTrend summary={summary} measure={measure} onSelectDate={onSelectDate} />
    </ChartFocus>
  );
}

function AppTrend({
  summary,
  measure,
  onSelectDate,
}: CardProps & { onSelectDate: (date: string, until?: string) => void }) {
  const theme = useChartTheme();
  const { hidden, toggle } = useHiddenApps(summary.apps);
  const { apps, ...trend } = trendInput(summary, measure, theme, hidden);
  const meta = MEASURE[measure];
  return (
    <TrendPanel
      subject={`${meta.label.toLowerCase()} by application`}
      definition="Use per local day; click a day to narrow the period to it, and an application's name to hide or show it. The average is per day of the period up to today, days without usage included."
      accuracy={meta.estimated ? "estimated" : summary.composition.weakest}
      trend={trend}
      apps={apps}
      onToggleApp={toggle}
      format={meta.format}
      exact={meta.exact}
      onSelectDate={onSelectDate}
    />
  );
}

export function ModelMixCard({
  summary,
  measure,
  onSelect,
}: CardProps & { onSelect?: (model: string) => void }) {
  const theme = useChartTheme();
  const items = modelItems(summary, measure, theme);
  const meta = MEASURE[measure];
  return (
    <ChartCard
      title="Model mix"
      definition={`Top models by the selected measure, plus everything else merged exactly.${onSelect === undefined ? "" : " Click a model to filter by it."}`}
      accuracy={meta.estimated ? "estimated" : summary.composition.weakest}
      chart={
        <Ranking
          items={items}
          format={meta.format}
          label="Model mix"
          {...(onSelect === undefined ? {} : { onSelect })}
        />
      }
      table={
        <RankTable
          items={items}
          format={meta.exact}
          caption="Model mix"
          header="Model"
          onSelect={onSelect}
        />
      }
    />
  );
}
