import type { Overview } from "@veyra/contracts";
import type { ComponentProps } from "react";

import { useCommand } from "@/shared/api";
import {
  PAGE_MEASURES,
  rankMeasure,
  toggleValue,
  useFilters,
  withDay,
  type Filters,
} from "@/shared/filters";
import { KpiStrip, TrendCard, hasUsage } from "@/shared/summary";
import { CalendarCard, HoursCard, TimeCardGrid } from "@/shared/time-cards";
import { ErrorState, NoUsageCard, PageBody, PageSkeleton } from "@/shared/ui";

import { HighlightChips } from "./highlight-chips";
import { ModelMixCard } from "./model-mix-card";
import { ProjectsCard, SessionsTrendCard } from "./overview-cards";
import { cacheHitTrend } from "./overview-model";

/** "How am I using AI overall?" (docs/planning/03-ux.md §4, Overview). */
export function OverviewPage() {
  const filters = useFilters();
  const overview = useCommand("get_overview", {
    scope: filters.scope,
    rankBy: rankMeasure(filters.state.measure),
  });
  if (overview.isPending) return <PageSkeleton label="Loading overview" />;
  if (overview.isError)
    return <ErrorState error={overview.error} onRetry={() => void overview.refetch()} />;
  return (
    <PageBody refreshing={overview.isPlaceholderData}>
      <Content filters={filters} data={overview.data} loaded={!overview.isPlaceholderData} />
    </PageBody>
  );
}

interface ContentProps {
  filters: Filters;
  data: Overview;
}

function Content({ filters, data, loaded }: ContentProps & { loaded: boolean }) {
  const { state, setState, scope } = filters;
  // What the overview lacks loads after it, so that the page does not wait for it.
  const details = { enabled: loaded && hasUsage(data) };
  const activity = useCommand("get_activity", { scope }, details);
  const usage = useCommand("get_usage", { scope }, details);
  const selectDay = (date: string, until?: string) => {
    setState(withDay(state, date, until));
  };
  return (
    <>
      <KpiStrip
        summary={data}
        measure={state.measure}
        measures={PAGE_MEASURES}
        trends={{
          sessions: activity.data?.daily.map((d) => d.sessions) ?? [],
          activeMs: activity.data?.daily.map((d) => d.activeMs) ?? [],
          cacheHitRatio: cacheHitTrend(usage.data?.composition ?? []),
        }}
        onMeasure={filters.setMeasure}
      />
      <HighlightChips highlights={data.highlights} />
      {!hasUsage(data) ? (
        <NoUsageCard />
      ) : state.measure === "sessions" ? (
        <SessionsTrendCard activity={activity} today={filters.today} onSelectDate={selectDay} />
      ) : (
        <TrendCard summary={data} measure={state.measure} onSelectDate={selectDay} />
      )}
      {hasUsage(data) ? <Shares filters={filters} data={data} usage={usage} /> : null}
      <TimeCardGrid>
        <CalendarCard
          calendar={data.calendar}
          accuracy={data.composition.weakest}
          onSelectDate={selectDay}
        />
        <HoursCard hours={data.hours} accuracy={data.composition.weakest} />
      </TimeCardGrid>
    </>
  );
}

/** The projects and models of the period; a click filters the page by one. */
function Shares({
  filters,
  data,
  usage,
}: ContentProps & { usage: ComponentProps<typeof ModelMixCard>["usage"] }) {
  const { state, setState, scope } = filters;
  const measure = rankMeasure(state.measure);
  const filterBy = (dimension: "projects" | "models") => (value: string) => {
    setState(toggleValue(state, dimension, value));
  };
  return (
    <div className="grid gap-3.5 @min-[980px]/page:grid-cols-[minmax(0,7fr)_minmax(0,5fr)]">
      <ProjectsCard overview={data} measure={measure} onSelect={filterBy("projects")} />
      <ModelMixCard
        overview={data}
        measure={measure}
        scope={scope}
        usage={usage}
        onSelect={filterBy("models")}
      />
    </div>
  );
}
