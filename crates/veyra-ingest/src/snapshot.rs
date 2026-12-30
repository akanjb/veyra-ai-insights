//! Reading live SQLite databases owned by other applications (ADR-015).
//!
//! The database is opened read-only and copied in one step into a private temporary
//! snapshot with SQLite's online backup API; in WAL mode this never blocks the owning
//! application's writers. The connector's queries run against the snapshot, which is
//! deleted straight afterwards because it holds everything the application stores,
//! including content Veyra never reads.

mod proto;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use rusqlite::backup::{Backup, StepResult};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use serde_json::{Map, Value};
use veyra_domain::connector::DatabaseQuery;

use crate::IngestError;
use crate::fs::create_private_dir;

/// How the folder of each snapshot starts.
const PREFIX: &str = "veyra-snapshot-";

/// Every row of every applicable query, one JSON object line per row (column name to
/// value; binary columns are left out). Queries read single fields of a protobuf column
/// with the functions of [`proto`].
///
/// # Errors
/// Returns [`IngestError::Snapshot`] when the database cannot be opened, copied or
/// queried.
pub fn database_rows(
    path: &Path,
    queries: &[DatabaseQuery],
    scratch: &Path,
) -> Result<Vec<u8>, IngestError> {
    let failed = |error: rusqlite::Error| IngestError::Snapshot {
        path: path.into(),
        message: error.to_string(),
    };
    let dir = create_private_dir(scratch)
        .and_then(|()| SnapshotDir::create(scratch))
        .map_err(IngestError::io(scratch))?;
    let snapshot = copy(path, &dir.path().join("snapshot.db")).map_err(failed)?;
    proto::register(&snapshot).map_err(failed)?;
    let mut out = Vec::new();
    for query in queries {
        if has_tables(&snapshot, query.tables).map_err(failed)? {
            write_rows(&snapshot, query.sql, &mut out).map_err(failed)?;
        }
    }
    Ok(out)
}

/// Copies the database at `from` into a new database at `to`.
fn copy(from: &Path, to: &Path) -> rusqlite::Result<Connection> {
    let mut snapshot = Connection::open(to)?;
    let read_only = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    // SQLite creates a write-ahead log beside a database in WAL mode even to read it, and a
    // reader cannot delete it again. A database that is not in use is therefore opened as
    // one that cannot change, which leaves the application's folder as it was.
    if let (Some(before), Some(uri)) = (at_rest(from), immutable_uri(from)) {
        let copied = Connection::open_with_flags(uri, read_only | OpenFlags::SQLITE_OPEN_URI)
            .and_then(|source| back_up(&source, &mut snapshot));
        // Whatever was read while the application opened the database is read again.
        if at_rest(from) == Some(before) {
            return copied.map(|()| snapshot);
        }
    }
    back_up(
        &Connection::open_with_flags(from, read_only)?,
        &mut snapshot,
    )?;
    Ok(snapshot)
}

/// Copies `source` in one backup step.
fn back_up(source: &Connection, snapshot: &mut Connection) -> rusqlite::Result<()> {
    match Backup::new(source, snapshot)?.step(-1)? {
        StepResult::Done => Ok(()),
        // The source stayed busy or locked; the next scan retries.
        _ => Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
            Some("the database was busy".to_owned()),
        )),
    }
}

/// The size and time of a database that no application has open for writing; `None` when
/// changes wait in a log or journal beside it.
fn at_rest(database: &Path) -> Option<(u64, SystemTime)> {
    let beside = |suffix: &str| {
        let mut path = database.as_os_str().to_owned();
        path.push(suffix);
        // A file that cannot be looked at counts as present.
        std::fs::symlink_metadata(path).map_or_else(
            |error| error.kind() != std::io::ErrorKind::NotFound,
            |_| true,
        )
    };
    if beside("-wal") || beside("-journal") {
        return None;
    }
    let metadata = std::fs::metadata(database).ok()?;
    Some((metadata.len(), metadata.modified().ok()?))
}

/// The SQLite address of a database that cannot change; `None` for a path that is not text.
fn immutable_uri(path: &Path) -> Option<String> {
    let mut uri = String::from("file:");
    let path = path.to_str()?;
    let path = if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    };
    // `C:/data` becomes `///C:/data`, and `//server/share` becomes `////server/share`.
    uri.push_str(if path.starts_with('/') { "//" } else { "///" });
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/:._-~".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri.push_str("?immutable=1");
    Some(uri)
}

/// Whether every table exists (each version of an application has its own set).
fn has_tables(db: &Connection, tables: &[&str]) -> rusqlite::Result<bool> {
    let mut statement =
        db.prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1")?;
    for table in tables {
        if !statement.exists([table])? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Appends each result row of `sql` as one JSON object line.
fn write_rows(db: &Connection, sql: &str, out: &mut Vec<u8>) -> rusqlite::Result<()> {
    let mut statement = db.prepare(sql)?;
    let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let mut object = Map::new();
        for (index, name) in names.iter().enumerate() {
            if let Some(value) = json_value(row.get_ref(index)?) {
                object.insert(name.clone(), value);
            }
        }
        // Serialising a map of plain JSON values cannot fail.
        let _ = serde_json::to_writer(&mut *out, &Value::Object(object));
        out.push(b'\n');
    }
    Ok(())
}

/// A column value as JSON; `None` for binary data, which no parser needs.
fn json_value(value: ValueRef<'_>) -> Option<Value> {
    match value {
        ValueRef::Null => Some(Value::Null),
        ValueRef::Integer(n) => Some(Value::from(n)),
        ValueRef::Real(x) => {
            Some(serde_json::Number::from_f64(x).map_or(Value::Null, Value::Number))
        }
        ValueRef::Text(text) => Some(Value::String(String::from_utf8_lossy(text).into_owned())),
        ValueRef::Blob(_) => None,
    }
}

/// A private directory for one snapshot, removed with its contents when dropped.
/// Deletes snapshots that an earlier process left in `scratch`, Veyra's own folder, when it
/// ended without cleaning up. No other process may be using the folder.
pub fn remove_leftovers(scratch: &Path) {
    let Ok(entries) = std::fs::read_dir(scratch) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(PREFIX)
            && let Err(error) = std::fs::remove_dir_all(entry.path())
        {
            log::warn!("cannot delete an old database snapshot: {error}");
        }
    }
}

struct SnapshotDir(PathBuf);

impl SnapshotDir {
    fn create(parent: &Path) -> std::io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "{PREFIX}{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = parent.join(name);
        // `create_dir` fails if the directory exists, so a snapshot never reuses one.
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for SnapshotDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests;
