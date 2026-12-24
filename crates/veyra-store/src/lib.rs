//! Veyra data access: SQLite persistence (ADR-003).
//!
//! One writer connection commits each batch — events, costs and rollups — in a single
//! transaction; a small pool of read-only connections serves analytics concurrently
//! (WAL mode). The store persists what it is given: pricing and normalisation happen
//! upstream, and analytics derives metrics from the additive sums it returns.

mod backups;
mod billing;
mod connection;
mod deletion;
mod error;
mod fingerprint;
mod mapping;
mod migrations;
mod pricing_reads;
mod projects;
mod reader;
mod reprice;
mod rollup;
mod session_reads;
mod session_source;
mod settings;
mod size_reads;
mod sources;
mod spans;
mod sql;
mod storage;
mod tool_reads;
mod write;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{LockResult, Mutex, MutexGuard, TryLockError};

use rusqlite::{Connection, OpenFlags, Row, Transaction};
use veyra_domain::source::PortError;

pub use backups::{BackupFolder, apply_pending_restore};
pub use error::StoreError;
pub use migrations::LATEST_SCHEMA_VERSION;
pub use reprice::StoredEvent;
pub use sources::{RunStats, StoredCheckpoint};
pub use storage::{KEPT_BACKUPS, KEPT_BEFORE_DELETION, Storage};
pub use veyra_domain::source::SourceRecord;
use write::Deleted;
pub use write::{FileCheckpoint, IngestBatch, PricedEvent, WriteSummary};

/// Number of read-only connections serving analytics. A dashboard page runs its
/// independent reads at the same time, each on its own connection.
const READERS: usize = 4;

/// The Veyra database.
#[derive(Debug)]
pub struct Store {
    path: PathBuf,
    writer: Mutex<Connection>,
    readers: Vec<Mutex<Connection>>,
    next_reader: AtomicUsize,
    /// Incremented whenever a write changes data; lets callers invalidate caches.
    data_version: AtomicU64,
}

impl Store {
    /// Opens (creating if needed) and migrates the database at `path`.
    ///
    /// # Errors
    /// Returns [`StoreError`] if the file cannot be opened, is from a newer version of
    /// Veyra, or a migration fails.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let mut writer = connection::open_writer(path)?;
        migrations::migrate(&mut writer)?;
        let readers = (0..READERS)
            .map(|_| connection::open_reader(path).map(Mutex::new))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            path: path.to_owned(),
            writer: Mutex::new(writer),
            readers,
            next_reader: AtomicUsize::new(0),
            data_version: AtomicU64::new(0),
        })
    }

    /// Changes whenever stored data changes (starts at 0 when opened).
    #[must_use]
    pub fn data_version(&self) -> u64 {
        self.data_version.load(Ordering::Acquire)
    }

    /// Writes a batch of priced events idempotently (no checkpoint).
    ///
    /// # Errors
    /// Returns [`StoreError`] for invalid events or database failures; nothing from the
    /// batch is written in that case.
    pub fn write_events(
        &self,
        events: &[PricedEvent],
        now: veyra_domain::time::UtcMillis,
    ) -> Result<WriteSummary, StoreError> {
        self.commit_parts(events, &[], None, Deleted::Skip, now)
    }

    /// Writes events the user imported, also ones they had deleted before.
    ///
    /// # Errors
    /// As [`Self::write_events`].
    pub fn import_events(
        &self,
        events: &[PricedEvent],
        now: veyra_domain::time::UtcMillis,
    ) -> Result<WriteSummary, StoreError> {
        self.commit_parts(events, &[], None, Deleted::Restore, now)
    }

    /// Commits events, tool outcomes and a file checkpoint in one transaction.
    ///
    /// # Errors
    /// Returns [`StoreError`] for invalid events or database failures; nothing from the
    /// batch is written in that case.
    pub fn commit(
        &self,
        batch: &IngestBatch,
        now: veyra_domain::time::UtcMillis,
    ) -> Result<WriteSummary, StoreError> {
        self.commit_parts(
            &batch.events,
            &batch.tool_outcomes,
            batch.checkpoint.as_ref(),
            Deleted::Skip,
            now,
        )
    }

    fn commit_parts(
        &self,
        events: &[PricedEvent],
        tool_outcomes: &[veyra_domain::tooling::ToolOutcome],
        checkpoint: Option<&FileCheckpoint>,
        deleted: Deleted,
        now: veyra_domain::time::UtcMillis,
    ) -> Result<WriteSummary, StoreError> {
        let summary = write::commit(
            &mut self.lock_writer(),
            events,
            tool_outcomes,
            checkpoint,
            deleted,
            now,
        )?;
        // Also set by late tool calls and removed records, which insert and update nothing.
        if summary.buckets_rebuilt > 0 {
            self.data_version.fetch_add(1, Ordering::AcqRel);
        }
        Ok(summary)
    }

    /// Writes a consistent copy of the database to `destination` (`VACUUM INTO`).
    ///
    /// # Errors
    /// Returns [`StoreError`] if the copy fails (for example, the file exists).
    pub fn backup_to(&self, destination: &Path) -> Result<(), StoreError> {
        // A connection of its own, so that nothing waits while a large database is copied.
        // The store's readers cannot be used: they refuse to write, also to another file.
        let connection = Connection::open_with_flags(
            &self.path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let target = destination.to_string_lossy().into_owned();
        connection.execute("VACUUM INTO ?1", [target])?;
        Ok(())
    }

    /// The writing connection, once no other write is running.
    fn lock_writer(&self) -> MutexGuard<'_, Connection> {
        recovered(&self.writer, self.writer.lock())
    }

    /// Every row of a query without parameters.
    fn read_all<T>(
        &self,
        sql: &str,
        map: fn(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>, PortError> {
        Ok(self.with_reader(|connection| {
            let mut statement = connection.prepare_cached(sql)?;
            let rows = statement.query_map([], map)?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })?)
    }

    /// Runs a user's change in one write transaction, then marks the data as changed so
    /// cached views refresh.
    fn change<T>(
        &self,
        change: impl FnOnce(&Transaction<'_>) -> Result<T, PortError>,
    ) -> Result<T, PortError> {
        let mut writer = self.lock_writer();
        let transaction = writer.transaction().map_err(StoreError::from)?;
        let result = change(&transaction)?;
        transaction.commit().map_err(StoreError::from)?;
        self.data_version.fetch_add(1, Ordering::AcqRel);
        Ok(result)
    }

    /// Runs several statements on one state of the database, whatever is written meanwhile.
    fn with_snapshot<T>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        self.with_reader(|connection| {
            let transaction = connection.unchecked_transaction()?;
            let value = f(&transaction)?;
            transaction.finish()?;
            Ok(value)
        })
    }

    /// Runs `f` on a read-only connection: the first free one, starting from the next in
    /// turn, or else the next in turn once it is free.
    fn with_reader<T>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let count = self.readers.len();
        let first = self.next_reader.fetch_add(1, Ordering::Relaxed) % count;
        for offset in 0..count {
            let reader = &self.readers[(first + offset) % count];
            match reader.try_lock() {
                Ok(connection) => return f(&connection),
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Poisoned(error)) => return f(&recovered(reader, Err(error))),
            }
        }
        let reader = &self.readers[first];
        f(&recovered(reader, reader.lock()))
    }
}

/// The locked connection, also after a panic while it was in use. The panic left it
/// usable: SQLite's own state is consistent, and what it had begun is rolled back.
fn recovered<'c>(
    connection: &'c Mutex<Connection>,
    locked: LockResult<MutexGuard<'c, Connection>>,
) -> MutexGuard<'c, Connection> {
    locked.unwrap_or_else(|poisoned| {
        connection.clear_poison();
        let guard = poisoned.into_inner();
        if !guard.is_autocommit() {
            let _ = guard.execute_batch("ROLLBACK");
        }
        guard
    })
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use veyra_testkit::TempDir;

    use super::Store;

    #[test]
    fn a_backup_does_not_wait_for_a_write() {
        let dir = TempDir::new("store-backup");
        let store = Store::open(&dir.path().join("busy.db")).unwrap();
        let writing = store.lock_writer();
        writing
            .execute_batch(
                "BEGIN; INSERT INTO settings (key, value_json, updated_at) VALUES ('half', '1', 1);",
            )
            .unwrap();
        let copy = dir.path().join("copy.db");
        store.backup_to(&copy).unwrap();
        writing.execute_batch("ROLLBACK").unwrap();
        let settings: i64 = rusqlite::Connection::open(&copy)
            .unwrap()
            .query_row("SELECT COUNT(*) FROM settings", [], |row| row.get(0))
            .unwrap();
        assert_eq!(settings, 0, "what is not committed is not copied");
    }

    #[test]
    fn a_panic_during_a_write_leaves_the_store_usable() {
        let dir = TempDir::new("store-panic");
        let store = Store::open(&dir.path().join("panic.db")).unwrap();
        let panicked = catch_unwind(AssertUnwindSafe(|| {
            let writer = store.lock_writer();
            writer
                .execute_batch(
                    "BEGIN; INSERT INTO settings (key, value_json, updated_at) VALUES ('half', '1', 1);",
                )
                .unwrap();
            panic!("synthetic");
        }));
        assert!(panicked.is_err());
        let writer = store.lock_writer();
        assert!(writer.is_autocommit(), "what it had begun is undone");
        let settings: i64 = writer
            .query_row("SELECT COUNT(*) FROM settings", [], |row| row.get(0))
            .unwrap();
        assert_eq!(settings, 0);
    }
}
