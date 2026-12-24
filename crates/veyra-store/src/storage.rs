//! The database's footprint, and taking its backups with `VACUUM INTO` (ADR-033).

use std::path::PathBuf;
use std::sync::Arc;

use veyra_domain::audit::AuditEntry;
use veyra_domain::source::PortError;
use veyra_domain::storage::{
    Backup, BackupContents, BackupFiles, BackupReason, DeletionScope, Footprint, StorageRepository,
    TableSize,
};
use veyra_domain::time::UtcMillis;

use crate::Store;
use crate::backups::{BackupFolder, contents, file_bytes, sibling};

/// Regular backups kept; older ones are deleted after each new one.
pub const KEPT_BACKUPS: usize = 7;
/// Backups kept of those taken before a deletion. They have a limit of their own, so
/// several deletions in a row never push out the daily backups.
pub const KEPT_BEFORE_DELETION: usize = 3;

/// The database of a Veyra installation and its backups.
pub struct Storage {
    store: Arc<Store>,
    folder: BackupFolder,
}

impl Storage {
    /// Storage for the database at `database`, opened as `store`, with backups in
    /// `backups` (created when needed).
    #[must_use]
    pub const fn new(store: Arc<Store>, database: PathBuf, backups: PathBuf) -> Self {
        Self {
            store,
            folder: BackupFolder::new(database, backups),
        }
    }

    /// Takes a backup unless the newest regular one is less than a day old. Returns it when
    /// taken.
    ///
    /// # Errors
    /// Returns [`PortError`] when the backup folder or the copy fails.
    pub fn back_up_daily(&self, now: UtcMillis) -> Result<Option<Backup>, PortError> {
        const DAY: i64 = 86_400_000;
        let newest = self
            .backups()?
            .into_iter()
            .find(|b| b.reason == BackupReason::Regular);
        // A backup from the future, after the clock was set back, does not count.
        if newest.is_some_and(|b| (0..DAY).contains(&(now.0 - b.created_at.0))) {
            return Ok(None);
        }
        self.create_backup(now, BackupReason::Regular).map(Some)
    }
}

impl BackupFiles for Storage {
    fn backups(&self) -> Result<Vec<Backup>, PortError> {
        self.folder.backups()
    }

    fn backup_contents(&self, name: &str) -> Result<BackupContents, PortError> {
        self.folder.backup_contents(name)
    }

    fn schedule_restore(&self, name: &str) -> Result<(), PortError> {
        self.folder.schedule_restore(name)
    }

    fn cancel_restore(&self) -> Result<(), PortError> {
        self.folder.cancel_restore()
    }

    fn set_database_aside(&self, now: UtcMillis) -> Result<(), PortError> {
        self.folder.set_database_aside(now)
    }
}

impl StorageRepository for Storage {
    fn kept_backups(&self) -> u32 {
        u32::try_from(KEPT_BACKUPS).unwrap_or(u32::MAX)
    }

    fn footprint(&self) -> Result<Footprint, PortError> {
        let (tables, held) = self.store.with_reader(|connection| {
            let mut statement = connection.prepare_cached(
                "SELECT m.tbl_name, SUM(d.pgsize) FROM dbstat('main', 1) AS d \
                 JOIN sqlite_schema AS m ON m.name = d.name \
                 GROUP BY m.tbl_name ORDER BY 2 DESC, 1",
            )?;
            let tables = statement
                .query_map([], |row| {
                    Ok(TableSize {
                        table: row.get(0)?,
                        bytes: u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok((tables, contents(connection)?))
        })?;
        let database = self.folder.database();
        Ok(Footprint {
            database_bytes: file_bytes(database) + file_bytes(&sibling(database, "-wal")),
            tables,
            events: held.events,
            first_event_at: held.first_event_at,
            last_event_at: held.last_event_at,
        })
    }

    fn create_backup(&self, now: UtcMillis, reason: BackupReason) -> Result<Backup, PortError> {
        let keep = match reason {
            BackupReason::Regular => KEPT_BACKUPS,
            BackupReason::BeforeDeletion => KEPT_BEFORE_DELETION,
        };
        self.folder
            .add(now, reason, keep, |path| self.store.backup_to(path))
    }

    fn deletion_preview(&self, scope: &DeletionScope) -> Result<BackupContents, PortError> {
        self.store.deletion_preview(scope)
    }

    fn delete_events(
        &self,
        scope: &DeletionScope,
        expected: u64,
        entry: &AuditEntry,
    ) -> Result<(), PortError> {
        self.store.delete_events(scope, expected, entry)
    }
}
