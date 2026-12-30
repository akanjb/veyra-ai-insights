import type { SourceSummary } from "@veyra/contracts";

/**
 * How a source's switch and request count are named. A tool that keeps its files in several
 * folders has a card for each, and its requests are counted for the tool as a whole.
 */
export function sourceLabels(source: SourceSummary, sources: readonly SourceSummary[]) {
  const name = source.displayName;
  const several = sources.filter((s) => s.connectorId === source.connectorId).length > 1;
  return several
    ? { read: `Read ${name} usage from ${source.root}`, requests: `Requests, all ${name} folders` }
    : { read: `Read ${name} usage`, requests: "Requests stored" };
}
