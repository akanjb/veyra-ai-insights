import { replaceEqualDeep } from "@tanstack/react-query";
import { useState } from "react";

import type { ChartOption } from "./chart";

/**
 * The option `build` makes of `args`. It stays the same while they are equal in content, so
 * a page that derives its chart data anew with every render does not redraw the chart.
 */
export function useChartOption<Args extends readonly unknown[]>(
  build: (...args: Args) => ChartOption,
  ...args: Args
): ChartOption {
  const [drawn, setDrawn] = useState(() => ({ args, option: build(...args) }));
  if (replaceEqualDeep(drawn.args, args) === drawn.args) return drawn.option;
  const next = { args, option: build(...args) };
  setDrawn(next);
  return next.option;
}
