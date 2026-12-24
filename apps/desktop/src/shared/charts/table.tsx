import type { KeyboardEvent, ReactNode } from "react";

import { cn } from "../ui";

export interface Column<T> {
  header: string;
  cell: (row: T) => ReactNode;
  numeric?: boolean;
}

/**
 * Props making a row behave like a button: focusable, opened by click, Enter or Space.
 * Rows without an action get none, so they stay out of the tab order.
 */
function rowAction(action: (() => void) | undefined) {
  if (action === undefined) return {};
  return {
    tabIndex: 0,
    onClick: action,
    onKeyDown: (event: KeyboardEvent<HTMLTableRowElement>) => {
      if (event.key !== "Enter" && event.key !== " ") return;
      event.preventDefault();
      action();
    },
    className:
      // The global focus ring, drawn inside so the table's edge does not clip it.
      "cursor-pointer hover:bg-gray-3 focus-visible:bg-gray-3 focus-visible:-outline-offset-2",
  };
}

function Row<T>({
  columns,
  row,
  onClick,
}: {
  columns: readonly Column<T>[];
  row: T;
  onClick: ((row: T) => void) | undefined;
}) {
  const { className, ...action } = rowAction(
    onClick === undefined
      ? undefined
      : () => {
          onClick(row);
        },
  );
  return (
    <tr className={cn("border-b border-border/60 last:border-0", className)} {...action}>
      {columns.map((c) => (
        <td
          key={c.header}
          className={cn("px-2 py-1.5", c.numeric === true && "text-right tabular-nums")}
        >
          {c.cell(row)}
        </td>
      ))}
    </tr>
  );
}

/**
 * A plain, accessible table: the twin of every chart and the base of lists. One wider than
 * its place scrolls there.
 */
export function DataTable<T>({
  columns,
  rows,
  rowKey,
  caption,
  onRowClick,
  isActionable = () => true,
  empty = "Nothing to show",
}: {
  columns: readonly Column<T>[];
  rows: readonly T[];
  rowKey: (row: T, index: number) => string;
  caption: string;
  /** Opens or selects a row. */
  onRowClick?: ((row: T) => void) | undefined;
  /** Which rows `onRowClick` applies to; all by default. */
  isActionable?: (row: T) => boolean;
  /** Shown in place of the rows when there are none. */
  empty?: string;
}) {
  return (
    <div className="overflow-x-auto">
      <table className="relative w-full border-collapse text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead>
          <tr className="border-b border-border text-left text-xs text-subtle">
            {columns.map((c) => (
              <th
                key={c.header}
                scope="col"
                className={cn("px-2 py-2 font-medium", c.numeric === true && "text-right")}
              >
                {c.header}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.length === 0 ? (
            <tr>
              <td colSpan={columns.length} className="px-2 py-6 text-center text-muted">
                {empty}
              </td>
            </tr>
          ) : null}
          {rows.map((row, i) => (
            <Row
              key={rowKey(row, i)}
              columns={columns}
              row={row}
              onClick={isActionable(row) ? onRowClick : undefined}
            />
          ))}
        </tbody>
      </table>
    </div>
  );
}
