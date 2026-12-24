//! Deleting Veyra's own stored usage by time range and connector (FR-STO-04). Costs and
//! tool calls go with their events (`ON DELETE CASCADE`), and every rollup level is
//! rebuilt for the buckets the deleted events were in, in the same transaction. Nothing
//! here touches the tools' files.
//!
//! What was deleted is remembered by key, so it stays deleted when a file is read again
//! after it changed or Veyra's parser did.

use std::collections::BTreeSet;

use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};
use veyra_domain::audit::AuditEntry;
use veyra_domain::source::PortError;
use veyra_domain::storage::{BackupContents, DeletionChanged, DeletionScope};
use veyra_domain::time::UtcMillis;

use crate::fingerprint::key_hash;
use crate::settings::insert_entry;
use crate::{Store, StoreError, rollup};

/// The `WHERE` clause selecting the events of `scope`, and its parameters. Bounds are
/// matched on the bucket, which the bucket index serves; they fall on bucket edges.
fn condition(scope: &DeletionScope) -> (String, Vec<Value>) {
    let mut terms = vec!["1".to_owned()];
    let mut values = Vec::new();
    for (term, value) in [
        ("bucket_start >= ?", scope.from.map(|at| Value::from(at.0))),
        ("bucket_start < ?", scope.until.map(|at| Value::from(at.0))),
        ("connector_id = ?", scope.connector.clone().map(Value::from)),
    ] {
        if let Some(value) = value {
            terms.push(term.to_owned());
            values.push(value);
        }
    }
    (terms.join(" AND "), values)
}

fn preview(connection: &Connection, scope: &DeletionScope) -> Result<BackupContents, StoreError> {
    let (condition, values) = condition(scope);
    let (events, first, last) = connection.query_row(
        &format!(
            "SELECT COUNT(*), MIN(occurred_at), MAX(occurred_at) FROM usage_events \
             WHERE {condition}"
        ),
        params_from_iter(values),
        |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, Option<i64>>(2)?,
            ))
        },
    )?;
    Ok(BackupContents {
        events: u64::try_from(events).unwrap_or(0),
        first_event_at: first.map(UtcMillis),
        last_event_at: last.map(UtcMillis),
    })
}

/// Remembers the keys of the events `scope` covers as deleted.
fn remember_deleted(connection: &Connection, scope: &DeletionScope) -> Result<(), StoreError> {
    let (condition, values) = condition(scope);
    let mut keys = connection.prepare(&format!(
        "SELECT dedup_key FROM usage_events WHERE {condition}"
    ))?;
    let mut remember =
        connection.prepare("INSERT OR IGNORE INTO deleted_events (key_hash) VALUES (?1)")?;
    let mut rows = keys.query(params_from_iter(values))?;
    while let Some(row) = rows.next()? {
        remember.execute([key_hash(
            row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?,
        )])?;
    }
    Ok(())
}

impl Store {
    /// The stored events `scope` covers.
    pub(crate) fn deletion_preview(
        &self,
        scope: &DeletionScope,
    ) -> Result<BackupContents, PortError> {
        Ok(self.with_reader(|connection| preview(connection, scope))?)
    }

    /// Deletes the events `scope` covers, if there are `expected` of them, and rebuilds
    /// their buckets. The audit entry is part of the same transaction.
    pub(crate) fn delete_events(
        &self,
        scope: &DeletionScope,
        expected: u64,
        entry: &AuditEntry,
    ) -> Result<(), PortError> {
        self.change(|transaction| {
            let found = preview(transaction, scope)?.events;
            if found != expected {
                return Err(DeletionChanged { expected, found }.into());
            }
            remember_deleted(transaction, scope)?;
            let (condition, values) = condition(scope);
            let mut statement = transaction
                .prepare(&format!(
                    "SELECT DISTINCT bucket_start FROM usage_events WHERE {condition}"
                ))
                .map_err(StoreError::from)?;
            let buckets = statement
                .query_map(params_from_iter(values.iter()), |row| row.get::<_, i64>(0))
                .map_err(StoreError::from)?
                .collect::<Result<BTreeSet<_>, _>>()
                .map_err(StoreError::from)?;
            drop(statement);
            transaction
                .execute(
                    &format!("DELETE FROM usage_events WHERE {condition}"),
                    params_from_iter(values),
                )
                .map_err(StoreError::from)?;
            rollup::rebuild(transaction, &buckets)?;
            insert_entry(transaction, entry)?;
            Ok(())
        })
    }
}
