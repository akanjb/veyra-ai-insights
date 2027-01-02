/** Words for the Overview's highlights. Pure: each kind is phrased from the core's figures. */
import type { Highlight } from "@veyra/contracts";

import { MEASURE, fmt } from "@/shared/format";

import { shortModelName } from "./overview-model";

/** One highlight as a short label and its value. */
export interface HighlightText {
  label: string;
  /** What the value is of; the first to give way where there is little room. */
  name?: string;
  value: string;
  /** The value in a sentence, for its hint. */
  full: string;
}

const ofTokens = (share: number) => `${fmt.percent(share)} of tokens`;

export function highlightText(highlight: Highlight): HighlightText {
  switch (highlight.kind) {
    case "busiestDay": {
      const tokens = MEASURE.tokens.format(highlight.tokens);
      return {
        label: "Busiest day",
        name: fmt.shortDay(highlight.date),
        value: tokens,
        full: `${fmt.day(highlight.date)}: ${tokens} tokens`,
      };
    }
    case "topModel":
      return {
        label: "Top model",
        // The maker's name is in the hint; the model's own tells it apart.
        name: shortModelName(highlight.label),
        value: fmt.percent(highlight.share),
        full: `${highlight.label}: ${ofTokens(highlight.share)}`,
      };
    case "topProject":
      return {
        label: "Top project",
        name: highlight.label,
        value: fmt.percent(highlight.share),
        full: `${highlight.label}: ${ofTokens(highlight.share)}`,
      };
    case "cacheSaved": {
      const saved = MEASURE.cost.format(highlight.netNanoUsd);
      return {
        label: "Cache saved",
        value: saved,
        full: `${saved} less than the same tokens without a cache`,
      };
    }
    case "costChange": {
      const change = fmt.change(highlight.change);
      return { label: "Cost vs previous", value: change, full: `${change} vs previous period` };
    }
  }
}
