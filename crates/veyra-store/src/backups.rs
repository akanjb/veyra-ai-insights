//! Backup files, and replacing the database with one of them (ADR-033).
//!
//! Everything here works on files alone, so it also works when the database cannot be
//! opened. Backups are named after the moment they were taken
//! (`veyra-<UTC milliseconds>.db`, or `veyra-<UTC milliseconds>-before-deletion.db`). A
//! name from outside is used only after it is checked against that pattern, so it can
//! never point elsewhere. A restore is staged next to the database and applied the next
//! time Veyra starts, before any connection opens the database.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use veyra_domain::source::PortError;
use veyra_domain::storage::{Backup, BackupContents, BackupError, BackupFiles, BackupReason};
use veyra_domain::time::UtcMillis;

use crate::migrations::LATEST_SCHEMA_VERSION;
use crate::{Store, StoreError};

const PREFIX: &str = "veyra-";
const BEFORE_DELETION: &str = "-before-deletion";
const EXTENSION: &str = ".db";
/// A backup that is still being written.
const PARTIAL: &str = ".partial";

/// The files SQLite keeps beside a database. The log holds committed changes; the shared
/// memory is rebuilt from it.
const LOG: &str = "-wal";
const SHARED_MEMORY: &str = "-shm";

/// The database file of a Veyra installation and the folder of its backups.
#[derive(Debug, Clone)]
pub struct BackupFolder {
    database: PathBuf,
    backups: PathBuf,
}

/// Why and when the backup named `name` was taken, if `name` is a backup name.
fn parse_name(name: &str) -> Option<(UtcMillis, BackupReason)> {
    let stem = name.strip_prefix(PREFIX)?.strip_suffix(EXTENSION)?;
    let (digits, reason) = match stem.strip_suffix(BEFORE_DELETION) {
        Some(digits) => (digits, BackupReason::BeforeDeletion),
        None => (stem, BackupReason::Regular),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((UtcMillis(digits.parse().ok()?), reason))
}

fn name_of(at: UtcMillis, reason: BackupReason) -> String {
    let suffix = match reason {
        BackupReason::Regular => "",
        BackupReason::BeforeDeletion => BEFORE_DELETION,
    };
    format!("{PREFIX}{}{suffix}{EXTENSION}", at.0)
}

pub fn file_bytes(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |m| m.len())
}

/// `<database>-wal`, `<database>.restore` or another file beside the database.
pub fn sibling(database: &Path, suffix: &str) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Where a restore waits for the next start.
fn staged(database: &Path) -> PathBuf {
    sibling(database, ".restore")
}

/// The database that the latest restore replaced.
fn replaced(database: &Path) -> PathBuf {
    sibling(database, ".replaced")
}

/// Deletes a file that may not exist.
fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Deletes a database and the files beside it.
fn remove_database(database: &Path) -> io::Result<()> {
    for suffix in [LOG, SHARED_MEMORY] {
        remove(&sibling(database, suffix))?;
    }
    remove(database)
}

/// Moves a database with its write-ahead log, which may hold changes that are in no other
/// file. Nothing has moved when this fails.
fn move_database(from: &Path, to: &Path) -> io::Result<()> {
    remove_database(to)?;
    fs::rename(from, to)?;
    let log = sibling(from, LOG);
    if log.is_file()
        && let Err(error) = fs::rename(&log, sibling(to, LOG))
    {
        let _ = fs::rename(to, from);
        return Err(error);
    }
    remove(&sibling(from, SHARED_MEMORY))
}

/// Events and the first and last of them. Reads the totals rollup and the bucket
/// index, so it stays fast on large databases.
pub fn contents(connection: &Connection) -> Result<BackupContents, StoreError> {
    let events: i64 = connection.query_row(
        "SELECT COALESCE(SUM(events), 0) FROM rollup_15m_totals",
        [],
        |row| row.get(0),
    )?;
    let edge = |order: &str| -> Result<Option<UtcMillis>, StoreError> {
        Ok(connection
            .query_row(
                &format!(
                    "SELECT {order}(occurred_at) FROM usage_events WHERE bucket_start = \
                     (SELECT {order}(bucket_start) FROM usage_events)"
                ),
                [],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()?
            .flatten()
            .map(UtcMillis))
    };
    Ok(BackupContents {
        events: u64::try_from(events).map_err(|_| StoreError::Corrupt("negative events".into()))?,
        first_event_at: edge("MIN")?,
        last_event_at: edge("MAX")?,
    })
}

impl BackupFolder {
    /// The backups in `backups` (created when needed) of the database at `database`.
    #[must_use]
    pub const fn new(database: PathBuf, backups: PathBuf) -> Self {
        Self { database, backups }
    }

    pub(crate) fn database(&self) -> &Path {
        &self.database
    }

    /// The path of an existing backup with this name, refusing anything that is not a
    /// backup name.
    fn path_of(&self, name: &str) -> Result<PathBuf, BackupError> {
        let path = self.backups.join(name);
        if parse_name(name).is_none() || !path.is_file() {
            return Err(BackupError::NotFound(name.to_owned()));
        }
        Ok(path)
    }

    /// Adds the backup `write` puts at the path it is given, then keeps the newest `keep`
    /// of the backups taken for the same reason.
    pub(crate) fn add(
        &self,
        at: UtcMillis,
        reason: BackupReason,
        keep: usize,
        write: impl FnOnce(&Path) -> Result<(), StoreError>,
    ) -> Result<Backup, PortError> {
        fs::create_dir_all(&self.backups)?;
        self.remove_unfinished()?;
        let name = name_of(at, reason);
        let path = self.backups.join(&name);
        // Written under another name and renamed, so a listed backup is always complete.
        let partial = sibling(&path, PARTIAL);
        if let Err(error) = write(&partial) {
            let _ = remove(&partial);
            return Err(error.into());
        }
        fs::rename(&partial, &path)?;
        let same = self.backups()?.into_iter().filter(|b| b.reason == reason);
        for old in same.skip(keep) {
            // The new backup is there either way.
            if let Err(error) = remove(&self.backups.join(&old.name)) {
                log::warn!("cannot delete an old backup: {error}");
            }
        }
        Ok(Backup {
            bytes: file_bytes(&path),
            name,
            created_at: at,
            reason,
        })
    }

    /// Deletes what is left of backups that were interrupted.
    fn remove_unfinished(&self) -> io::Result<()> {
        for entry in fs::read_dir(&self.backups)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            // SQLite may leave a journal beside the unfinished file.
            let backup = name.split_once(PARTIAL).map(|(backup, _)| backup);
            if backup.is_some_and(|backup| parse_name(backup).is_some()) {
                remove(&entry.path())?;
            }
        }
        Ok(())
    }
}

impl BackupFiles for BackupFolder {
    fn backups(&self) -> Result<Vec<Backup>, PortError> {
        let entries = match fs::read_dir(&self.backups) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let mut backups = Vec::new();
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if let (Some((created_at, reason)), true) =
                (parse_name(&name), entry.file_type()?.is_file())
            {
                backups.push(Backup {
                    bytes: entry.metadata()?.len(),
                    name,
                    created_at,
                    reason,
                });
            }
        }
        backups.sort_by_key(|b| std::cmp::Reverse(b.created_at));
        Ok(backups)
    }

    /// Opens the file only when it is a Veyra database this build can open.
    fn backup_contents(&self, name: &str) -> Result<BackupContents, PortError> {
        let path = self.path_of(name)?;
        let unusable = || BackupError::Unusable(name.to_owned());
        let connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|_| unusable())?;
        let version: u32 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|_| unusable())?;
        if version == 0 || version > LATEST_SCHEMA_VERSION {
            return Err(unusable().into());
        }
        Ok(contents(&connection).map_err(|_| unusable())?)
    }

    fn schedule_restore(&self, name: &str) -> Result<(), PortError> {
        self.backup_contents(name)?;
        let target = staged(&self.database);
        let partial = sibling(&target, PARTIAL);
        fs::copy(self.path_of(name)?, &partial)?;
        fs::rename(&partial, &target)?;
        Ok(())
    }

    fn cancel_restore(&self) -> Result<(), PortError> {
        Ok(remove(&staged(&self.database))?)
    }

    fn set_database_aside(&self, now: UtcMillis) -> Result<(), PortError> {
        self.cancel_restore()?;
        if self.database.is_file() {
            let aside = sibling(&self.database, &format!(".set-aside-{}", now.0));
            move_database(&self.database, &aside)?;
        }
        Ok(())
    }
}

/// Folds the write-ahead log into the database file.
fn fold_log(database: &Path) -> Result<(), StoreError> {
    let connection = Connection::open(database)?;
    Ok(connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?)
}

/// Replaces the database with a staged restore, if one is waiting. Call before opening
/// the database. The replaced database is kept beside it as `<database>.replaced` until
/// the next restore. Returns whether a restore was applied.
///
/// # Errors
/// Returns [`StoreError`] when a file cannot be moved. The database and the staged restore
/// are then where they were, for the next attempt.
pub fn apply_pending_restore(database: &Path) -> Result<bool, StoreError> {
    let restore = staged(database);
    if !restore.is_file() {
        return Ok(false);
    }
    let replaced = replaced(database);
    let older = sibling(&replaced, ".old");
    if database.is_file() {
        // Only tidies up: the log moves along with a database that cannot be opened, which
        // may be the reason for restoring.
        let _ = fold_log(database);
        if replaced.is_file() {
            move_database(&replaced, &older)?;
        }
        if let Err(error) = move_database(database, &replaced) {
            let _ = move_database(&older, &replaced);
            return Err(error.into());
        }
    }
    // No log may be left to be replayed into the restored database.
    let restored = remove(&sibling(database, LOG))
        .and_then(|()| remove(&sibling(database, SHARED_MEMORY)))
        .and_then(|()| fs::rename(&restore, database));
    if let Err(error) = restored {
        if move_database(&replaced, database).is_ok() {
            let _ = move_database(&older, &replaced);
        }
        return Err(error.into());
    }
    let _ = remove_database(&older);
    Ok(true)
}

impl Store {
    /// Opens the database of a Veyra installation: applies a restore that is waiting, then
    /// opens the database and brings it up to date. The audit log continues across a
    /// restore, including the entry of the restore itself.
    ///
    /// # Errors
    /// Returns [`StoreError`] as [`apply_pending_restore`] and [`Store::open`] do.
    pub fn open_installed(database: &Path) -> Result<Self, StoreError> {
        let restored = apply_pending_restore(database)?;
        let store = Self::open(database)?;
        if restored && let Err(error) = store.copy_audit_entries(&replaced(database)) {
            // Expected when the replaced database is damaged.
            log::warn!("the audit log of the replaced database was not kept: {error}");
        }
        Ok(store)
    }
}

#[cfg(test)]
mod tests {
    use veyra_domain::storage::BackupReason;
    use veyra_domain::time::UtcMillis;

    use super::{name_of, parse_name};

    #[test]
    fn only_backup_names_are_accepted() {
        let at = UtcMillis(1_794_497_537_318);
        for reason in [BackupReason::Regular, BackupReason::BeforeDeletion] {
            assert_eq!(parse_name(&name_of(at, reason)), Some((at, reason)));
        }
        assert_eq!(
            parse_name("veyra-1794497537318.db"),
            Some((at, BackupReason::Regular))
        );
        for name in [
            "veyra-.db",
            "veyra-12a.db",
            "../veyra-1.db",
            "veyra-1.db/../../x",
            "other-1.db",
            "veyra-1.sqlite",
            "veyra--before-deletion.db",
        ] {
            assert_eq!(parse_name(name), None, "{name}");
        }
    }
}
