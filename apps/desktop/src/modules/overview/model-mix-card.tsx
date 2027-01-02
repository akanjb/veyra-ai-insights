import type { Overview } from "@veyra/contracts";
import { useState, type ComponentProps } from "react";

import { useCommand, type CommandRequest } from "@/shared/api";
import {
  DataTable,
  Donut,
  Flow,
  FlowTable,
  Meters,
  RankTable,
  useChartTheme,
  type ChartTheme,
} from "@/shared/charts";
import type { Measure } from "@/shared/filters";
import { MEASURE } from "@/shared/format";
import { modelItems } from "@/shared/summary";
import { ChartCard, ErrorState, Segmented, Skeleton } from "@/shared/ui";

import { shortModelName, tokenFlow, tokenKinds } from "./overview-model";

const VIEWS = [
  { value: "mix", label: "Mix", hint: "Share of each model" },
  { value: "flow", label: "Flow", hint: "Which applications use which models" },
  { value: "types", label: "Types", hint: "Tokens by kind" },
] as const;
type View = (typeof VIEWS)[number]["value"];

const tokens = MEASURE.tokens;
/** The figure a donut adds up to, and what it counts. */
const TOTAL = {
  tokens: { kpi: "tokens", unit: "tokens" },
  cost: { kpi: "costNanoUsd", unit: "API-equivalent" },
  requests: { kpi: "requests", unit: "requests" },
} as const satisfies Record<Measure, { kpi: keyof Overview["kpis"]; unit: string }>;

interface MixProps {
  overview: Overview;
  measure: Measure;
  scope: CommandRequest<"get_models">["scope"];
  /** The tokens by kind, which load after the overview. */
  usage: ReturnType<typeof useCommand<"get_usage">>;
  onSelect: (model: string) => void;
}

/** What a view puts in the card. */
type ViewContent = Omit<ComponentProps<typeof ChartCard>, "actions" | "controls">;

const loading = <Skeleton className="h-50.5" />;

function mixView({ overview, measure, onSelect }: MixProps, theme: ChartTheme): ViewContent {
  const items = modelItems(overview, measure, theme);
  const meta = MEASURE[measure];
  return {
    title: "Model mix",
    definition:
      "Top models by the selected measure, plus everything else merged exactly. Click a model to filter by it.",
    accuracy: meta.estimated ? "estimated" : overview.composition.weakest,
    chart: (
      <Donut
        items={items.map((item) => ({ ...item, label: shortModelName(item.label) }))}
        format={meta.format}
        label="Model mix"
        total={meta.format(overview.kpis[TOTAL[measure].kpi].value)}
        unit={TOTAL[measure].unit}
        onSelect={onSelect}
      />
    ),
    table: (
      <RankTable
        items={items}
        format={meta.exact}
        caption="Model mix"
        header="Model"
        onSelect={onSelect}
      />
    ),
  };
}

function flowView(
  { overview }: MixProps,
  theme: ChartTheme,
  models: ReturnType<typeof useCommand<"get_models">>,
): ViewContent {
  const label = "Tokens by application and model";
  const flow =
    models.data === undefined ? undefined : tokenFlow(models.data.modelByApp, overview, theme);
  return {
    title: "Token flow",
    definition: "Tokens from each application (left) to the models it used (right).",
    accuracy: overview.composition.weakest,
    chart: models.isError ? (
      <ErrorState error={models.error} onRetry={() => void models.refetch()} />
    ) : flow === undefined ? (
      loading
    ) : (
      <div className="draw-in">
        <Flow data={flow} format={tokens.format} label={label} />
      </div>
    ),
    table: (
      <FlowTable
        data={flow ?? { from: [], to: [], links: [] }}
        format={tokens.exact}
        caption={label}
        headers={{ from: "Application", to: "Model", value: "Tokens" }}
      />
    ),
  };
}

function typesView({ overview, usage }: MixProps): ViewContent {
  const label = "Tokens by kind";
  const kinds = usage.data === undefined ? undefined : tokenKinds(usage.data.composition);
  return {
    title: "Token types",
    definition:
      "The period's tokens by kind. Cache reads are context the provider had already stored, at a fraction of the normal input price.",
    accuracy: overview.composition.weakest,
    chart: usage.isError ? (
      <ErrorState error={usage.error} onRetry={() => void usage.refetch()} />
    ) : kinds === undefined ? (
      loading
    ) : (
      <Meters items={kinds} format={tokens.format} label={label} />
    ),
    table: (
      <DataTable
        caption={label}
        rows={kinds ?? []}
        rowKey={(k) => k.label}
        columns={[
          { header: "Kind", cell: (k) => k.label },
          { header: "Tokens", numeric: true, cell: (k) => tokens.exact(k.value) },
        ]}
      />
    ),
  };
}

/** The models of the period: their shares, which application used them, and for what. */
export function ModelMixCard(props: MixProps) {
  const [view, setView] = useState<View>("mix");
  const theme = useChartTheme();
  const models = useCommand("get_models", { scope: props.scope }, { enabled: view === "flow" });
  const content =
    view === "mix"
      ? mixView(props, theme)
      : view === "flow"
        ? flowView(props, theme, models)
        : typesView(props);
  return (
    <ChartCard
      {...content}
      actions={<Segmented label="Show" value={view} options={VIEWS} onChange={setView} />}
    />
  );
}
