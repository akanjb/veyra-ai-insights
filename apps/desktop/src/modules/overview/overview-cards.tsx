import type { Activity, Overview } from "@veyra/contracts";

import type { useCommand } from "@/shared/api";
import { RankTable, Treemap, useChartTheme } from "@/shared/charts";
import type { Measure } from "@/shared/filters";
import { MEASURE, fmt } from "@/shared/format";
import { TrendPanel } from "@/shared/summary";
import { ChartCard, ChartFocus, ErrorState, Skeleton } from "@/shared/ui";

import { projectItems, sessionsTrend } from "./overview-model";

interface CardProps {
  overview: Overview;
  measure: Measure;
}

export function ProjectsCard({
  overview,
  measure,
  onSelect,
}: CardProps & { onSelect: (project: string) => void }) {
  const theme = useChartTheme();
  const items = projectItems(overview, measure, theme);
  const meta = MEASURE[measure];
  return (
    <ChartCard
      title="Projects"
      definition="Usage per project (working directory), top 30 plus everything else. Click a project to filter by it."
      accuracy={meta.estimated ? "estimated" : overview.composition.weakest}
      actions={<span className="text-[11px] text-subtle">Stronger colour, more use</span>}
      chart={
        <Treemap items={items} format={meta.format} label="Usage by project" onSelect={onSelect} />
      }
      table={
        <RankTable items={items} format={meta.exact} caption="Usage by project" header="Project" />
      }
    />
  );
}

interface SessionsProps {
  activity: ReturnType<typeof useCommand<"get_activity">>;
  today: string;
  onSelectDate: (date: string, until?: string) => void;
}

/** The chart card while sessions are chosen; they load after the rest of the page. */
export function SessionsTrendCard({ activity, ...props }: SessionsProps) {
  if (activity.isError)
    return <ErrorState error={activity.error} onRetry={() => void activity.refetch()} />;
  if (activity.data === undefined) return <Skeleton className="h-87 rounded-feature" />;
  return (
    <ChartFocus>
      <SessionsTrend activity={activity.data} {...props} />
    </ChartFocus>
  );
}

function SessionsTrend({
  activity,
  today,
  onSelectDate,
}: Pick<SessionsProps, "today" | "onSelectDate"> & { activity: Activity }) {
  return (
    <TrendPanel
      subject="sessions"
      definition="Sessions with use on each local day; one that runs past midnight counts on both. Click a day to narrow the period to it. The average is per day of the period up to today, days without usage included."
      accuracy={activity.kpis.sessions.accuracy}
      trend={sessionsTrend(activity.daily, today, useChartTheme())}
      format={(v) => fmt.decimal(v)}
      exact={(v) => fmt.decimal(v)}
      onSelectDate={onSelectDate}
    />
  );
}
