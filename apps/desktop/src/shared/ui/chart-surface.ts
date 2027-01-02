/** Where a chart is drawn, which decides its colours (docs/planning/03-ux.md §5.2). */
import { createContext, useContext } from "react";

import { createPreference } from "../preference";

/** How the chart card looks in the light theme; in the dark one it is always dark. */
export const chartCardStyle = createPreference("veyra.chart-card", ["logo", "white"], "logo");
export type ChartCardStyle = ReturnType<typeof chartCardStyle.get>;

/** The style of the chart card around a chart; `null` outside one. */
export const ChartSurface = createContext<ChartCardStyle | null>(null);

export function useChartSurface(): ChartCardStyle | null {
  return useContext(ChartSurface);
}
