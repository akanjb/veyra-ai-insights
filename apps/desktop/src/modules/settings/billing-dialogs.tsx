/** Forms for billing entries and budgets, with the core's errors inline. */
import type {
  BillingEntryInput,
  BillingKind,
  BillingRecurrence,
  BudgetInput,
  ProjectInfo,
} from "@veyra/contracts";
import { useState } from "react";

import { useCommandMutation } from "@/shared/api";
import { SelectField, TextField } from "@/shared/ui";

import { KIND_LABEL, RECURRENCE_LABEL, coveredProject, fromNano, toNano } from "./billing-model";
import { FormDialog } from "./form-dialog";

const options = <T extends string>(labels: Readonly<Record<T, string>>) =>
  (Object.keys(labels) as T[]).map((value) => ({ value, label: labels[value] }));
const KINDS = options<BillingKind>(KIND_LABEL);
const RECURRENCES = options<BillingRecurrence>(RECURRENCE_LABEL);

type Amount = ReturnType<typeof useAmount>;

/** An amount typed as text, read exactly; `problem` says why it cannot be saved. */
function useAmount(nano: number) {
  const [text, setText] = useState(nano === 0 ? "" : fromNano(nano));
  const value = toNano(text);
  const problem =
    value === null ? new Error("Enter the amount as digits, such as 20 or 12.50.") : null;
  return { text, setText, value, problem: text === "" ? null : problem };
}

function ScheduleFields({
  entry,
  set,
}: {
  entry: BillingEntryInput;
  set: (patch: Partial<BillingEntryInput>) => void;
}) {
  const once = entry.recurrence === "once";
  return (
    <>
      <TextField
        label={once ? "Date" : "Starts on"}
        type="date"
        value={entry.startsOn}
        onChange={(startsOn) => {
          set({ startsOn });
        }}
      />
      {once ? null : (
        <TextField
          label="Ends on (optional)"
          type="date"
          value={entry.endsOn ?? ""}
          onChange={(endsOn) => {
            set({ endsOn: endsOn === "" ? null : endsOn });
          }}
        />
      )}
    </>
  );
}

function EntryFields({
  entry,
  set,
  amount,
}: {
  entry: BillingEntryInput;
  set: (patch: Partial<BillingEntryInput>) => void;
  amount: Amount;
}) {
  return (
    <div className="grid grid-cols-2 gap-3">
      <SelectField
        label="Kind"
        value={entry.kind}
        options={KINDS}
        onChange={(kind) => {
          set({ kind });
        }}
      />
      <SelectField
        label="Repeats"
        value={entry.recurrence}
        options={RECURRENCES}
        onChange={(recurrence) => {
          set(recurrence === "once" ? { recurrence, endsOn: null } : { recurrence });
        }}
      />
      <TextField
        label="Amount"
        inputMode="decimal"
        value={amount.text}
        aria-invalid={amount.problem !== null}
        placeholder="20.00"
        onChange={amount.setText}
      />
      <TextField
        label="Currency"
        value={entry.currency}
        maxLength={3}
        onChange={(currency) => {
          set({ currency: currency.toUpperCase() });
        }}
      />
      <ScheduleFields entry={entry} set={set} />
    </div>
  );
}

export function EntryDialog({
  id,
  initial,
  onClose,
}: {
  id: number | null;
  initial: BillingEntryInput;
  onClose: () => void;
}) {
  const save = useCommandMutation("save_billing_entry");
  const [entry, setEntry] = useState(initial);
  const amount = useAmount(initial.amountNano);
  const set = (patch: Partial<BillingEntryInput>) => {
    setEntry((e) => ({ ...e, ...patch }));
  };
  return (
    <FormDialog
      title={id === null ? "Add billing entry" : "Edit billing entry"}
      note="Subscriptions count as subscription spend and charges as actual charges. Neither is ever added to the API-equivalent estimate. Only US dollar entries are totalled."
      error={amount.problem ?? save.error}
      busy={save.isPending}
      onSubmit={() => {
        if (amount.problem !== null) return;
        save.mutate(
          { id, entry: { ...entry, amountNano: amount.value ?? 0 } },
          { onSuccess: onClose },
        );
      }}
      onClose={onClose}
    >
      <TextField
        label="Name"
        value={entry.label}
        maxLength={80}
        placeholder="e.g. Team plan"
        onChange={(label) => {
          set({ label });
        }}
      />
      <EntryFields entry={entry} set={set} amount={amount} />
    </FormDialog>
  );
}

function BudgetFields({
  budget,
  set,
  limit,
}: {
  budget: BudgetInput;
  set: (patch: Partial<BudgetInput>) => void;
  limit: Amount;
}) {
  return (
    <div className="grid grid-cols-2 gap-3">
      <TextField
        label="Monthly limit (USD)"
        inputMode="decimal"
        value={limit.text}
        aria-invalid={limit.problem !== null}
        placeholder="100.00"
        onChange={limit.setText}
      />
      <TextField
        label="Warn at (% of limit)"
        type="number"
        min={1}
        max={100}
        value={String(budget.warnPercent)}
        onChange={(value) => {
          set({ warnPercent: Number(value) });
        }}
      />
    </div>
  );
}

export function BudgetDialog({
  id,
  initial,
  projects,
  onClose,
}: {
  id: number | null;
  initial: BudgetInput;
  /** `null` while they load; what a budget covers cannot be told before. */
  projects: readonly ProjectInfo[] | null;
  onClose: () => void;
}) {
  const save = useCommandMutation("save_budget");
  const [budget, setBudget] = useState(initial);
  const limit = useAmount(initial.limitNanoUsd);
  const set = (patch: Partial<BudgetInput>) => {
    setBudget((b) => ({ ...b, ...patch }));
  };
  const covers = [
    { value: "", label: "All usage" },
    ...(projects ?? []).map((p) => ({ value: String(p.id), label: p.label })),
  ];
  const covered = coveredProject(budget.projectId, projects ?? []);
  return (
    <FormDialog
      title={id === null ? "Add budget" : "Edit budget"}
      note="A budget is a monthly limit on API-equivalent cost, an estimate rather than a bill."
      error={limit.problem ?? save.error}
      busy={save.isPending || projects === null}
      onSubmit={() => {
        if (limit.problem !== null) return;
        save.mutate(
          { id, budget: { ...budget, limitNanoUsd: limit.value ?? 0 } },
          { onSuccess: onClose },
        );
      }}
      onClose={onClose}
    >
      <TextField
        label="Name"
        value={budget.label}
        maxLength={80}
        placeholder="e.g. Monthly AI spend"
        onChange={(label) => {
          set({ label });
        }}
      />
      <BudgetFields budget={budget} set={set} limit={limit} />
      <SelectField
        label="Covers"
        value={covered === null ? "" : String(covered.id)}
        options={projects === null ? [{ value: "", label: "Loading projects…" }] : covers}
        disabled={projects === null}
        onChange={(value) => {
          set({ projectId: value === "" ? null : Number(value) });
        }}
      />
    </FormDialog>
  );
}

/**
 * Confirms deleting a record the user created; nothing recorded by a source changes. Each
 * opening has its own request, so an earlier failure never shows for another record.
 */
export function DeleteDialog({
  command,
  id,
  what,
  onClose,
}: {
  command: "delete_billing_entry" | "delete_budget";
  id: number;
  what: string;
  onClose: () => void;
}) {
  const remove = useCommandMutation(command);
  return (
    <FormDialog
      title={`Delete ${what}?`}
      submit="Delete"
      note="This removes it permanently. Usage recorded by your tools is not affected."
      error={remove.error}
      busy={remove.isPending}
      onSubmit={() => {
        remove.mutate({ id }, { onSuccess: onClose });
      }}
      onClose={onClose}
    >
      {null}
    </FormDialog>
  );
}
