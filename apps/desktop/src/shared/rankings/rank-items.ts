/**
 * Turns the core's ranking rows into chart items with identity colours, keeping the
 * core's order ("Other" last) and shares.
 */
import type { Measures, RankRow } from "@veyra/contracts";

import {
  categoryColor,
  modelColors,
  modelKey,
  otherColor,
  type ChartTheme,
  type RankItem,
} from "../charts";

/** Models take tints of their provider's hue; anything else takes category colours. */
export type RankColoring = "model" | "category";

export interface RankOptions {
  /** Reads the measure the core ranked the rows by. */
  pick: (measures: Measures) => number | null;
  coloring: RankColoring;
  /** Plural noun for the "Other" row, e.g. "models". */
  noun: string;
}

function colorsOf(
  rows: readonly RankRow[],
  coloring: RankColoring,
  theme: ChartTheme,
): (row: RankRow, index: number) => string {
  if (coloring === "category") {
    return (row, index) =>
      row.isOther || row.key === null ? otherColor(theme) : categoryColor(theme, index);
  }
  const colors = modelColors(
    theme,
    rows.filter((r) => r.key !== null).map((r) => ({ id: r.key ?? "", provider: r.provider })),
  );
  return (row) =>
    row.key === null
      ? otherColor(theme)
      : (colors.get(modelKey({ id: row.key, provider: row.provider })) ?? otherColor(theme));
}

export function rankItems(
  rows: readonly RankRow[],
  options: RankOptions,
  theme: ChartTheme,
): RankItem[] {
  const color = colorsOf(rows, options.coloring, theme);
  return rows.map((r, i) => ({
    key: r.isOther ? null : r.key,
    label: r.isOther ? `Other (${String(r.groupCount)} ${options.noun})` : r.label,
    value: options.pick(r.measures),
    share: r.share,
    color: color(r, i),
  }));
}
