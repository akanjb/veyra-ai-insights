import { MISSING } from "../format";
import { Chart, baseOption, tooltipStyle, type ChartOption } from "./chart";
import { DataTable } from "./table";
import { useChartTheme, type ChartTheme } from "./theme";
import { tooltipContent } from "./tooltip";
import { useChartOption } from "./use-chart-option";

export interface FlowNode {
  label: string;
  color: string;
}

/** Amounts that go from one group to another; links name their ends by position. */
export interface FlowData {
  from: readonly FlowNode[];
  to: readonly FlowNode[];
  links: readonly { from: number; to: number; value: number }[];
}

interface FlowParam {
  dataType?: string;
  name?: string;
  value?: number;
  data?: { source?: string; target?: string };
}

/** Node names must be unique in the drawing; the two sides may share a label. */
const nodeId = (side: "from" | "to", index: number) => `${side}-${String(index)}`;

function nodesOf(theme: ChartTheme, side: "from" | "to", nodes: readonly FlowNode[]) {
  return nodes.map((node, i) => ({
    name: nodeId(side, i),
    depth: side === "from" ? 0 : 1,
    itemStyle: { color: node.color, borderWidth: 0, borderRadius: 3 },
    label: {
      position: side === "from" ? "left" : "right",
      formatter: node.label,
      color: theme.text,
      fontSize: 10.5,
      fontWeight: 600,
      width: side === "from" ? 76 : 104,
      overflow: "truncate",
    },
  }));
}

export function flowOption(
  theme: ChartTheme,
  { from, to, links }: FlowData,
  format: (v: number) => string,
): ChartOption {
  const labels = new Map([
    ...from.map((n, i) => [nodeId("from", i), n.label] as const),
    ...to.map((n, i) => [nodeId("to", i), n.label] as const),
  ]);
  const labelOf = (name: string | undefined) => labels.get(name ?? "") ?? MISSING;
  return {
    ...baseOption(theme),
    tooltip: {
      ...tooltipStyle(theme),
      trigger: "item",
      formatter: (params: unknown) => {
        const p = params as FlowParam;
        const title =
          p.dataType === "edge"
            ? `${labelOf(p.data?.source)} → ${labelOf(p.data?.target)}`
            : labelOf(p.name);
        return tooltipContent(title, [{ label: format(p.value ?? 0) }]);
      },
    },
    series: [
      {
        type: "sankey",
        left: 84,
        right: 112,
        top: 2,
        bottom: 2,
        nodeWidth: 9,
        nodeGap: 7,
        draggable: false,
        // Keeps both sides in the given order, largest first.
        layoutIterations: 0,
        lineStyle: { color: "gradient", opacity: 0.45, curveness: 0.5 },
        emphasis: { focus: "adjacency", lineStyle: { opacity: 0.85 } },
        blur: { lineStyle: { opacity: 0.12 } },
        data: [...nodesOf(theme, "from", from), ...nodesOf(theme, "to", to)],
        links: links.map((link) => ({
          source: nodeId("from", link.from),
          target: nodeId("to", link.to),
          value: link.value,
        })),
      },
    ],
  };
}

/** What goes where, as ribbons between two groups. */
export function Flow({
  data,
  format,
  label,
}: {
  data: FlowData;
  format: (v: number) => string;
  label: string;
}) {
  const option = useChartOption(flowOption, useChartTheme(), data, format);
  return <Chart option={option} label={label} height={202} />;
}

/** The table twin of {@link Flow}: one row per ribbon, largest first. */
export function FlowTable({
  data,
  format,
  caption,
  headers,
}: {
  data: FlowData;
  format: (v: number) => string;
  caption: string;
  headers: { from: string; to: string; value: string };
}) {
  return (
    <DataTable
      caption={caption}
      rows={[...data.links].sort((a, b) => b.value - a.value)}
      rowKey={(l) => `${String(l.from)}-${String(l.to)}`}
      columns={[
        { header: headers.from, cell: (l) => data.from[l.from]?.label ?? MISSING },
        { header: headers.to, cell: (l) => data.to[l.to]?.label ?? MISSING },
        { header: headers.value, numeric: true, cell: (l) => format(l.value) },
      ]}
    />
  );
}
