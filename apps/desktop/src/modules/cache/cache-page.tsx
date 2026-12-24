import { useCommand } from "@/shared/api";
import { toggleValue, useFilters } from "@/shared/filters";
import {
  CardGrid,
  ErrorState,
  NoUsageCard,
  NothingToShowCard,
  PageBody,
  PageSkeleton,
} from "@/shared/ui";

import {
  CacheKpiStrip,
  CoverageNote,
  FlowCard,
  HitRatioCard,
  LossesCard,
  TtlCard,
} from "./cache-cards";
import { hasCacheUse } from "./cache-model";

/** "Is caching working, and what does it save?" (docs/planning/03-ux.md §4, Cache). */
export function CachePage() {
  const filters = useFilters();
  const cache = useCommand("get_cache", { scope: filters.scope });
  if (cache.isPending) return <PageSkeleton label="Loading cache" tiles={5} />;
  if (cache.isError) return <ErrorState error={cache.error} onRetry={() => void cache.refetch()} />;

  const data = cache.data;
  const { state, setState } = filters;
  return (
    <PageBody refreshing={cache.isPlaceholderData}>
      <CacheKpiStrip cache={data} trend={data.daily.map((d) => d.reads)} />
      <CoverageNote cache={data} />
      {hasCacheUse(data) ? (
        <>
          <FlowCard cache={data} />
          <CardGrid>
            <HitRatioCard
              cache={data}
              by="model"
              onSelect={(key) => {
                setState(toggleValue(state, "models", key));
              }}
            />
            <HitRatioCard
              cache={data}
              by="project"
              onSelect={(key) => {
                setState(toggleValue(state, "projects", key));
              }}
            />
          </CardGrid>
          <TtlCard cache={data} />
          <LossesCard cache={data} />
        </>
      ) : data.pricingCoverage === null ? (
        <NoUsageCard title="Cache" />
      ) : (
        <NothingToShowCard title="Cache" reason="No cache activity in this period">
          Requests were recorded, but none of them reported reading from or writing to a prompt
          cache.
        </NothingToShowCard>
      )}
    </PageBody>
  );
}
