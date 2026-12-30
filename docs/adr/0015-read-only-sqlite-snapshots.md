# 0015. Read-only snapshots for live third-party SQLite sources

- **Status:** Accepted (adopted in M4)
- **Date:** 2026-11-08, amended 2026-12-24 (where snapshots are kept) and 2026-12-30 (databases that are not in use)

## Context

OpenCode (and later Cursor) store usage in live SQLite databases in WAL mode. Opening them with `immutable=1` can return inconsistent reads, and holding read locks can interfere with the owning application.

## Decision

- **Snapshot first.** Open the source with `mode=ro`, copy a consistent snapshot with the SQLite online backup API into a temporary file, read that snapshot, then delete it.
- **Kept private.** Snapshots are written to the `snapshots` folder in Veyra's own data folder, which only the user can enter, instead of the shared temporary folder: they hold the other application's whole database, conversations included. Each is deleted right after use, and what a crash left is deleted at the next start.
- **Never write.** Veyra never writes to, or holds long transactions on, a third-party database.
- **Nothing left behind.** To read a database in WAL mode, SQLite creates a log and an index beside it, and a read-only connection cannot delete them again. Antigravity keeps one database per conversation, so its folder would fill with such files. A database without a log or journal beside it is therefore copied with `immutable=1`. The copy counts only if there is still no log or journal afterwards and the size and time of the file are unchanged; otherwise it is made again the usual way.

## Alternatives considered

- **`immutable=1` for every database:** inconsistent reads during writes.
- **Direct long reads:** may block checkpoints of the owning application.

## Consequences

- Extra temporary disk use per scan. Large databases (Cursor `state.vscdb` can reach many GB) need size guards.

## Revisit when

The source tool offers an export or an official API.
