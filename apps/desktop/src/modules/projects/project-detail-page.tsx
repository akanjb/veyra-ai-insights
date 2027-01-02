import type { ProjectDetail } from "@veyra/contracts";
import { Link, Navigate } from "@tanstack/react-router";
import { useState } from "react";

import { useCommand, useCommandMutation } from "@/shared/api";
import { RankTable, Ranking, useChartTheme } from "@/shared/charts";
import { MEASURES, rankMeasure, useFilters, withDay, type Measure } from "@/shared/filters";
import { MEASURE, fmt } from "@/shared/format";
import { useRecordId } from "@/shared/links";
import { rankItems } from "@/shared/rankings";
import {
  ExpensiveSessionsCard,
  KpiStrip,
  ModelMixCard,
  TrendCard,
  hasUsage,
} from "@/shared/summary";
import {
  Button,
  Card,
  CardGrid,
  ChartCard,
  ErrorState,
  KpiGrid,
  KpiTile,
  NoUsageCard,
  NotFound,
  PageBody,
  PageSkeleton,
} from "@/shared/ui";

import { RenameDialog } from "./project-dialogs";

function Header({ detail, onRename }: { detail: ProjectDetail; onRename: () => void }) {
  const unmerge = useCommandMutation("unmerge_project");
  const { project } = detail;
  return (
    <Card
      title={project.label}
      definition="A project is a working directory; merged folders count as part of it."
    >
      <div className="grid gap-2 text-sm">
        <nav aria-label="Breadcrumb" className="text-xs text-muted">
          <Link to="/projects" className="hover:text-text">
            Projects
          </Link>{" "}
          › {project.label}
        </nav>
        <p className="break-all text-muted">{project.path}</p>
        {project.aliases.length === 0 ? null : (
          <ul className="grid gap-1" aria-label="Merged folders">
            {project.aliases.map((alias) => (
              <li key={alias.id} className="flex items-center gap-2">
                <span className="break-all">{alias.path}</span>
                <Button
                  size="sm"
                  variant="ghost"
                  aria-label={`Unmerge ${alias.path}`}
                  disabled={unmerge.isPending}
                  onClick={() => {
                    unmerge.mutate({ id: alias.id });
                  }}
                >
                  Unmerge
                </Button>
              </li>
            ))}
          </ul>
        )}
        <div>
          <Button size="sm" onClick={onRename}>
            Rename
          </Button>
        </div>
      </div>
    </Card>
  );
}

function ProvidersCard({ detail }: { detail: ProjectDetail }) {
  const theme = useChartTheme();
  const items = rankItems(
    detail.providers,
    { pick: (m) => m.tokens, coloring: "category", noun: "providers" },
    theme,
  );
  return (
    <ChartCard
      title="Providers"
      definition="Tokens per provider in this project."
      accuracy={detail.composition.weakest}
      chart={<Ranking items={items} format={MEASURE.tokens.format} label="Tokens per provider" />}
      table={
        <RankTable
          items={items}
          format={MEASURE.tokens.exact}
          caption="Tokens per provider"
          header="Provider"
        />
      }
    />
  );
}

/** The project's cache benefit and hit ratio. */
function CacheTiles({ detail }: { detail: ProjectDetail }) {
  return (
    <KpiGrid>
      <KpiTile
        label="Net cache benefit"
        kpi={detail.netCacheBenefitNanoUsd}
        format={MEASURE.cost.format}
        exact={MEASURE.cost.exact}
      />
      <KpiTile
        label="Cache hit ratio"
        kpi={detail.kpis.cacheHitRatio}
        format={(v) => fmt.percent(v)}
      />
    </KpiGrid>
  );
}

/** What the project used, for a period with usage. */
function Usage({
  detail,
  measure,
  onSelectDate,
}: {
  detail: ProjectDetail;
  measure: Measure;
  onSelectDate: (date: string) => void;
}) {
  return (
    <>
      <TrendCard summary={detail} measure={measure} onSelectDate={onSelectDate} />
      <CardGrid>
        <ModelMixCard summary={detail} measure={measure} />
        <ProvidersCard detail={detail} />
      </CardGrid>
      <CacheTiles detail={detail} />
      <ExpensiveSessionsCard
        sessions={detail.sessions}
        definition="This project's sessions with the highest API-equivalent cost in the period."
      />
    </>
  );
}

/** One project over the period (docs/planning/03-ux.md §4, Project detail). */
export function ProjectDetailPage() {
  const id = useRecordId("projectId");
  return id === null ? <NotFound what="project" /> : <ProjectDetails id={id} />;
}

function ProjectDetails({ id }: { id: number }) {
  const filters = useFilters();
  const detail = useCommand("get_project", {
    scope: filters.scope,
    id,
    rankBy: rankMeasure(filters.state.measure),
  });
  const [renaming, setRenaming] = useState(false);
  if (detail.isPending) return <PageSkeleton label="Loading project" />;
  if (detail.isError)
    return <ErrorState error={detail.error} onRetry={() => void detail.refetch()} />;

  const data = detail.data;
  // A link from before the project was merged leads to the project it is part of now.
  if (data.project.id !== id && !detail.isPlaceholderData)
    return (
      <Navigate
        to="/projects/$projectId"
        params={{ projectId: String(data.project.id) }}
        search={true}
        replace
      />
    );
  const { state, setState } = filters;
  const measure = rankMeasure(state.measure);
  return (
    <PageBody refreshing={detail.isPlaceholderData}>
      <Header
        detail={data}
        onRename={() => {
          setRenaming(true);
        }}
      />
      <KpiStrip
        summary={data}
        measure={measure}
        measures={MEASURES}
        onMeasure={filters.setMeasure}
      />
      {hasUsage(data) ? (
        <Usage
          detail={data}
          measure={measure}
          onSelectDate={(date) => {
            setState(withDay(state, date));
          }}
        />
      ) : (
        <NoUsageCard title="Project usage" />
      )}
      {renaming ? (
        <RenameDialog
          project={data.project}
          onClose={() => {
            setRenaming(false);
          }}
        />
      ) : null}
    </PageBody>
  );
}
