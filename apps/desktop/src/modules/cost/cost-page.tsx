import type { BreakdownDimension, Cost, Scope } from "@veyra/contracts";
import { useState } from "react";

import { useCommand } from "@/shared/api";
import { toggleValue, useFilters, withDay } from "@/shared/filters";
import { ExpensiveSessionsCard } from "@/shared/summary";
import {
  CardGrid,
  ErrorState,
  NoUsageCard,
  NothingToShowCard,
  PageBody,
  PageSkeleton,
} from "@/shared/ui";

import {
  CompositionCard,
  CostBreakdownCard,
  DimensionTabs,
  RatesCard,
  WaterfallCard,
} from "./cost-breakdowns";
import {
  BudgetsCard,
  CostKpiStrip,
  CumulativeCard,
  DailyCostCard,
  MonthOutlookCard,
  ValueFraming,
} from "./cost-cards";
import { BREAKDOWN, costState, unpricedModels } from "./cost-model";
import { AssumptionsButton } from "./assumptions-sheet";
import { WhatIfCard } from "./what-if-card";

/** The value framing, and the way into how the cost was estimated. */
function FramingRow({ data, scope, filtered }: { data: Cost; scope: Scope; filtered: boolean }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-2">
      <ValueFraming data={data} filtered={filtered} />
      <div className="ml-auto">
        <AssumptionsButton scope={scope} />
      </div>
    </div>
  );
}

/** In place of the cost charts when nothing in the scope has a price, or there is no usage. */
function NoCostCards({ data, scope }: { data: Cost; scope: Scope }) {
  if (costState(data) === "unused") return <NoUsageCard title="Cost" />;
  return (
    <>
      <NothingToShowCard title="Cost" reason="Usage found, but no prices for it">
        No published API price is known for: {unpricedModels(data).join(", ")}. The other pages show
        this usage in tokens and requests.
      </NothingToShowCard>
      <WhatIfCard scope={scope} />
    </>
  );
}

/** "What does it cost: estimated, actual, subscription?" (docs/planning/03-ux.md §4, Cost). */
export function CostPage() {
  const filters = useFilters();
  const query = useCommand("get_cost", { scope: filters.scope });
  const [dimension, setDimension] = useState<BreakdownDimension>("model");
  const [change, setChange] = useState<BreakdownDimension>("model");
  if (query.isPending) return <PageSkeleton label="Loading cost" />;
  if (query.isError) return <ErrorState error={query.error} onRetry={() => void query.refetch()} />;

  const data = query.data;
  const { state, setState } = filters;
  const filter = BREAKDOWN[dimension]?.filter;
  // Billing entries belong to no model, application or project.
  const filtered = Object.values(state.dimensions).some((values) => values.length > 0);
  return (
    <PageBody refreshing={query.isPlaceholderData}>
      <CostKpiStrip data={data} filtered={filtered} />
      <FramingRow data={data} scope={filters.scope} filtered={filtered} />
      <CardGrid>
        <MonthOutlookCard data={data} />
        <BudgetsCard data={data} />
      </CardGrid>
      {costState(data) === "priced" ? (
        <>
          <CardGrid>
            <DailyCostCard
              data={data}
              onSelectDate={(date) => {
                setState(withDay(state, date));
              }}
            />
            {data.waterfalls.length === 0 ? null : <CumulativeCard data={data} />}
          </CardGrid>
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-xs text-muted">Break down by</span>
            <DimensionTabs value={dimension} onChange={setDimension} />
          </div>
          <CardGrid>
            <CostBreakdownCard
              data={data}
              dimension={dimension}
              onSelect={(key) => {
                if (filter !== undefined) setState(toggleValue(state, filter, key));
              }}
            />
            <WaterfallCard data={data} dimension={change} onDimension={setChange} />
          </CardGrid>
          <CardGrid>
            <CompositionCard data={data} />
            <RatesCard data={data} />
          </CardGrid>
          <WhatIfCard scope={filters.scope} />
          <ExpensiveSessionsCard
            sessions={data.sessions}
            definition="Sessions with the highest API-equivalent cost in the period."
          />
        </>
      ) : (
        <NoCostCards data={data} scope={filters.scope} />
      )}
    </PageBody>
  );
}
