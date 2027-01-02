import { useCommand } from "@/shared/api";
import { rankMeasure, toggleValue, useFilters, withDay } from "@/shared/filters";
import { KpiStrip, ModelMixCard, TrendCard, hasUsage } from "@/shared/summary";
import { CalendarCard, HoursCard, TimeCardGrid } from "@/shared/time-cards";
import { CardGrid, ErrorState, NoUsageCard, PageBody, PageSkeleton } from "@/shared/ui";

import { HighlightsCard } from "./highlights-card";
import { ProjectsCard } from "./overview-cards";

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

  const data = overview.data;
  const { state, setState } = filters;
  const measure = rankMeasure(state.measure);
  const selectDay = (date: string) => {
    setState(withDay(state, date));
  };
  return (
    <PageBody refreshing={overview.isPlaceholderData}>
      <KpiStrip summary={data} measure={measure} />
      <HighlightsCard highlights={data.highlights} />
      {hasUsage(data) ? (
        <>
          <TrendCard summary={data} measure={measure} onSelectDate={selectDay} />
          <CardGrid>
            <ModelMixCard
              summary={data}
              measure={measure}
              onSelect={(m) => {
                setState(toggleValue(state, "models", m));
              }}
            />
            <ProjectsCard
              overview={data}
              measure={measure}
              onSelect={(p) => {
                setState(toggleValue(state, "projects", p));
              }}
            />
          </CardGrid>
        </>
      ) : (
        <NoUsageCard />
      )}
      <TimeCardGrid>
        <CalendarCard
          calendar={data.calendar}
          accuracy={data.composition.weakest}
          onSelectDate={selectDay}
        />
        <HoursCard hours={data.hours} accuracy={data.composition.weakest} />
      </TimeCardGrid>
    </PageBody>
  );
}
