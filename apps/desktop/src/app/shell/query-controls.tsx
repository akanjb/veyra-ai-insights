/** What the page shows: the period, the comparison and the filters, in the header (§2.2). */
import type { ReactNode } from "react";
import { ChevronDown, ChevronLeft, ChevronRight, GitCompareArrows } from "lucide-react";

import {
  RANGES,
  filterState,
  rangeLabel,
  stepRange,
  type FilterState,
  type Filters,
  type RangePreset,
} from "@/shared/filters";
import { Button, Chip, Menu, MenuItem, MenuRadio, MenuSeparator, Segmented } from "@/shared/ui";

import type { ActiveFilter } from "./filter-options";

const presetLabel = (range: RangePreset) => rangeLabel(filterState({ range }));

const RANGE_OPTIONS = RANGES.filter((r) => r !== "custom").map((r) => ({
  value: r,
  label: presetLabel(r),
}));

/** The most used periods, one click away. */
const QUICK_RANGES = (
  [
    ["7d", "7D"],
    ["30d", "30D"],
    ["90d", "90D"],
    ["1y", "1Y"],
  ] as const
).map(([value, label]) => ({ value, label, hint: presetLabel(value) }));

const COMPARE_OPTIONS = [
  { value: "prev", label: "Previous period" },
  { value: "none", label: "No comparison" },
] as const;

function PeriodControl({
  state,
  onChange,
  onCustom,
}: {
  state: FilterState;
  onChange: (next: FilterState) => void;
  /** Opens the panel that holds the dates of a custom period. */
  onCustom: () => void;
}) {
  const choose = (range: RangePreset) => {
    onChange({ ...state, range, from: null, to: null });
  };
  const quick = QUICK_RANGES.find((r) => r.value === state.range);
  const shown = rangeLabel(state);
  return (
    <>
      <Segmented
        label="Period"
        value={quick?.value ?? null}
        options={QUICK_RANGES}
        onChange={choose}
      />
      <Menu
        label={`Period: ${shown}`}
        trigger={
          <Button className={quick === undefined ? "" : "px-1.5"}>
            {quick === undefined ? shown : null}
            <ChevronDown size={14} aria-hidden />
          </Button>
        }
      >
        <MenuRadio value={state.range} options={RANGE_OPTIONS} onChange={choose} />
        <MenuSeparator />
        <MenuItem onSelect={onCustom}>Custom period…</MenuItem>
      </Menu>
    </>
  );
}

function Stepper({
  state,
  today,
  onChange,
}: {
  state: FilterState;
  today: string;
  onChange: (next: FilterState) => void;
}) {
  const step = (direction: -1 | 1, label: string, icon: ReactNode) => (
    <Button
      className="px-1.75 text-muted"
      aria-label={label}
      onClick={() => {
        onChange(stepRange(state, direction, today));
      }}
    >
      {icon}
    </Button>
  );
  return (
    <span className="inline-flex gap-1">
      {step(-1, "Previous period (,)", <ChevronLeft size={16} aria-hidden />)}
      {step(1, "Next period (.)", <ChevronRight size={16} aria-hidden />)}
    </span>
  );
}

function CompareControl({
  state,
  onChange,
}: {
  state: FilterState;
  onChange: (next: FilterState) => void;
}) {
  const shown = state.compare ? "vs previous" : "No comparison";
  return (
    <Menu
      label={`Comparison: ${shown}`}
      trigger={
        <Button>
          <GitCompareArrows size={14} aria-hidden className="@min-[940px]/header:hidden" />
          <span className="hidden @min-[940px]/header:inline">{shown}</span>
          <ChevronDown size={14} aria-hidden />
        </Button>
      }
    >
      <MenuRadio
        value={state.compare ? "prev" : "none"}
        options={COMPARE_OPTIONS}
        onChange={(v) => {
          onChange({ ...state, compare: v === "prev" });
        }}
      />
    </Menu>
  );
}

export function QueryControls({
  filters,
  onCustomPeriod,
}: {
  filters: Filters;
  onCustomPeriod: () => void;
}) {
  const { state, setState, today } = filters;
  return (
    <>
      <PeriodControl state={state} onChange={setState} onCustom={onCustomPeriod} />
      <Stepper state={state} today={today} onChange={setState} />
      <CompareControl state={state} onChange={setState} />
    </>
  );
}

/** The chosen filters, each removable; takes no room without any. */
export function ActiveFilters({
  filters,
  onRemove,
}: {
  filters: readonly ActiveFilter[];
  onRemove: (filter: ActiveFilter) => void;
}) {
  if (filters.length === 0) return null;
  return (
    <div className="flex flex-wrap items-center gap-2">
      {filters.map((filter) => (
        <Chip
          key={`${filter.dimension}:${filter.value}`}
          label={`Remove filter ${filter.label}`}
          onRemove={() => {
            onRemove(filter);
          }}
        >
          {filter.label}
        </Chip>
      ))}
    </div>
  );
}
