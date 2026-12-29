/**
 * Billing entries and budgets kept in memory, shaped like the core's responses. Only for
 * development and UI tests: the core validates and spreads billing (ADR-028).
 */
import type {
  BillingEntryInfo,
  BillingEntryInput,
  BillingSettings,
  BudgetInfo,
  BudgetInput,
} from "@veyra/contracts";

import { daysInclusive } from "../../filters/dates";
import { ApiCallError } from "../api-errors";

const DEFAULT_WARN_PERCENT = 80;

function refuse(command: string, message: string, kind: "validation" | "notFound"): never {
  throw new ApiCallError(command, { kind, message });
}

/** A label as stored: trimmed, and as long as the core accepts. */
function checkedLabel(command: string, value: string): string {
  const label = value.trim();
  const length = Array.from(label).length;
  if (length < 1 || length > 80)
    refuse(command, "the label must have 1 to 80 characters", "validation");
  return label;
}

/** A day some months later, or the last of its month when that is shorter. */
function monthsAfter(day: string, months: number): string {
  const [year = 0, month = 1, date = 1] = day.split("-").map(Number);
  const last = new Date(Date.UTC(year, month + months, 0)).getUTCDate();
  return new Date(Date.UTC(year, month - 1 + months, Math.min(date, last)))
    .toISOString()
    .slice(0, 10);
}

/** An entry's amount on one local day: each payment is split over the days it covers. */
function amountOn(entry: BillingEntryInput, day: string): number {
  if (day < entry.startsOn || (entry.endsOn !== null && day > entry.endsOn)) return 0;
  if (entry.recurrence === "once") return day === entry.startsOn ? entry.amountNano : 0;
  const step = entry.recurrence === "monthly" ? 1 : 12;
  let payment = 0;
  while (monthsAfter(entry.startsOn, (payment + 1) * step) <= day) payment += 1;
  const from = monthsAfter(entry.startsOn, payment * step);
  const covered = daysInclusive(from, monthsAfter(entry.startsOn, (payment + 1) * step)) - 1;
  // The first days carry what does not divide evenly.
  const extra = daysInclusive(from, day) <= entry.amountNano % covered ? 1 : 0;
  return Math.floor(entry.amountNano / covered) + extra;
}

export class FixtureBilling {
  private nextEntry = 1;
  private nextBudget = 1;
  private readonly entries = new Map<number, BillingEntryInput>();
  private readonly budgetMap = new Map<number, BudgetInput>();

  settings(): BillingSettings {
    return {
      entries: [...this.entries.entries()]
        .map(([id, entry]) => ({ id, entry }))
        .sort((a, b) => a.entry.startsOn.localeCompare(b.entry.startsOn) || a.id - b.id),
      budgets: this.budgets(),
      defaultWarnPercent: DEFAULT_WARN_PERCENT,
    };
  }

  budgets(): BudgetInfo[] {
    return [...this.budgetMap.entries()]
      .map(([id, budget]) => ({ id, budget }))
      .sort((a, b) => a.budget.label.localeCompare(b.budget.label) || a.id - b.id);
  }

  /** USD entries of one kind, summed over the given local days. */
  total(kind: BillingEntryInput["kind"], days: readonly string[]): number {
    let total = 0;
    for (const entry of this.entries.values())
      if (entry.kind === kind && entry.currency === "USD")
        for (const day of days) total += amountOn(entry, day);
    return total;
  }

  otherCurrencyEntries(): number {
    return [...this.entries.values()].filter((e) => e.currency !== "USD").length;
  }

  saveEntry(id: number | null, input: BillingEntryInput): BillingEntryInfo {
    const command = "save_billing_entry";
    const label = checkedLabel(command, input.label);
    if (input.amountNano <= 0)
      refuse(command, "the amount must be greater than zero", "validation");
    if (input.endsOn !== null && input.recurrence === "once")
      refuse(command, "a one-off entry has no end date", "validation");
    if (input.endsOn !== null && input.endsOn < input.startsOn)
      refuse(command, "the end date is before the start date", "validation");
    if (id !== null && !this.entries.has(id))
      refuse(command, `billing entry ${String(id)} does not exist`, "notFound");
    const entry = { ...input, label, currency: input.currency.trim().toUpperCase() };
    const saved = id ?? this.nextEntry++;
    this.entries.set(saved, entry);
    return { id: saved, entry };
  }

  deleteEntry(id: number): void {
    if (!this.entries.delete(id))
      refuse("delete_billing_entry", `billing entry ${String(id)} does not exist`, "notFound");
  }

  saveBudget(id: number | null, input: BudgetInput): BudgetInfo {
    const command = "save_budget";
    const label = checkedLabel(command, input.label);
    if (input.limitNanoUsd <= 0)
      refuse(command, "the amount must be greater than zero", "validation");
    if (input.warnPercent < 1 || input.warnPercent > 100)
      refuse(command, "the warning threshold must be between 1% and 100%", "validation");
    if (id !== null && !this.budgetMap.has(id))
      refuse(command, `budget ${String(id)} does not exist`, "notFound");
    const budget = { ...input, label };
    const saved = id ?? this.nextBudget++;
    this.budgetMap.set(saved, budget);
    return { id: saved, budget };
  }

  deleteBudget(id: number): void {
    if (!this.budgetMap.delete(id))
      refuse("delete_budget", `budget ${String(id)} does not exist`, "notFound");
  }
}
