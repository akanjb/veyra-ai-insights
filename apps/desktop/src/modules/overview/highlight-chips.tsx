import type { Highlight } from "@veyra/contracts";
import { Flame, Folder, Star, TrendingDown, TrendingUp, Zap, type LucideIcon } from "lucide-react";

import { cn } from "@/shared/ui";

import { highlightText } from "./highlights-model";

function iconOf(highlight: Highlight): LucideIcon {
  switch (highlight.kind) {
    case "busiestDay":
      return Flame;
    case "topModel":
      return Star;
    case "topProject":
      return Folder;
    case "cacheSaved":
      return Zap;
    case "costChange":
      return highlight.change > 0 ? TrendingUp : TrendingDown;
  }
}

/** The icons walk along the logo's gradient, violet to teal. */
const FILLS = [
  "from-[#6d4ae6] to-[#8f6ff6]",
  "from-[#5356dc] to-[#6b7cf2]",
  "from-[#2f6cd4] to-[#3f8ce6]",
  "from-[#167cb4] to-[#1f9cc2]",
  "from-[#0b8274] to-[#12a08c]",
] as const;

/** Up to five facts about the period, each restating a figure the page shows. */
export function HighlightChips({ highlights }: { highlights: readonly Highlight[] }) {
  if (highlights.length === 0) return null;
  // Four would leave the last one alone below a row of three.
  const threeInRow = highlights.length !== 4;
  return (
    <ul
      aria-label="Highlights"
      title="Facts about the period, chosen by fixed rules from the figures on this page"
      className="flex flex-wrap gap-3.5"
    >
      {highlights.map((highlight, i) => {
        const Icon = iconOf(highlight);
        const { label, name, value, full } = highlightText(highlight);
        return (
          <li
            key={highlight.kind}
            title={full}
            className={cn(
              "group flex h-14.5 min-w-0 grow basis-[max(40%,180px)] items-center gap-2.75 rounded-card border border-border bg-surface px-3 shadow-card transition-[translate,border-color] duration-200 hover:-translate-y-0.75 hover:border-accent/40 @min-[980px]/page:basis-0",
              threeInRow && "@min-[640px]/page:basis-[30%]",
            )}
          >
            <span
              aria-hidden
              className={cn(
                "grid size-8.25 shrink-0 place-items-center rounded-[10px] bg-linear-135 text-white transition-[scale] duration-200 group-hover:scale-108",
                FILLS[i % FILLS.length],
              )}
            >
              <Icon size={16} />
            </span>
            <span className="min-w-0">
              <span className="block truncate text-[11px] font-medium text-subtle">{label}</span>
              <b data-numeric className="flex text-[13.5px] font-bold tracking-[-0.01em]">
                {name === undefined ? null : (
                  <>
                    <span className="truncate">{name}</span>
                    <span className="whitespace-pre"> · </span>
                  </>
                )}
                <span className="shrink-0">{value}</span>
              </b>
            </span>
          </li>
        );
      })}
    </ul>
  );
}
