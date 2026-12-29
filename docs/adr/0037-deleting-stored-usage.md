# 0037. Deleting stored usage

- **Status:** Accepted
- **Date:** 2026-11-19, amended 2026-12-29 (native confirmation)

## Context

FR-STO-04 asks that people can delete Veyra's own data: all of it, one application's, or a date range, with confirmation, and never the files of the tools Veyra reads.

Every page reads the rollups (ADR-022, ADR-030), which are derived from the stored events. Deleting events without rebuilding their buckets would leave pages showing usage that no longer exists.

## Decision

1. **Scope.** A deletion names an optional application (its connector), an optional first local day and an optional last local day. Every part left out widens the scope; all left out means every event. Local midnights fall on 15-minute bucket edges, so the days are matched on the bucket, which the bucket index serves.
2. **Preview first.** `preview_delete` counts the events the scope covers and their first and last time, before anything changes. The dashboard shows it as the scope is edited and again in the confirmation. `delete_data` names the number of events the user confirmed, and deletes nothing when the scope covers another number by then, or when the user declines the dialog of the operating system that asks last (ADR-020).
3. **One transaction.** `delete_data` deletes the events; their costs and tool calls go with them (`ON DELETE CASCADE`). Every rollup level is rebuilt for the buckets the deleted events were in, in the same transaction, so no page ever shows a half-deleted state.
4. **Backed up first.** Before deleting, Veyra takes a backup (ADR-033), so a mistaken deletion can be undone by restoring it. The deletion is recorded in the audit log with the number of events only.
5. **Deleted usage stays deleted.** A 64-bit hash of each deleted event's key is kept in `deleted_events`, and an event found again under such a key is left out. Read positions are kept too, but they are not enough: whole files and databases are read again whenever they change, a replaced file is read from its start, and an update to a parser reads everything again. The hashes say nothing about the usage they stand for.
6. **Importing is asking for it.** Importing a data export stores its usage even when it had been deleted, and forgets those hashes.

## Consequences

- Sessions and projects are kept: pages reach them only through events, so a session with no events left is not shown, and project names, merges and budgets survive.
- New usage keeps arriving from sources that stay enabled, whatever was deleted.
- An application is offered for deletion when it has stored usage, also when that usage was pushed or imported rather than read from a source.
- A parser that identifies the same usage by another key would bring it back; parsers keep their keys for this reason, as they do to avoid counting usage twice.
- Remembering takes about ten bytes per deleted event.
- At ten million events, deleting everything rebuilds every bucket, which takes as long as the first full import's rollup step.
