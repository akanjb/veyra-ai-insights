//! Deleting stored usage by time range and connector (ADR-037): exactly the events in
//! scope go, with their summaries, and the rest stays as it was.

#![allow(clippy::unwrap_used, reason = "test code: a failure aborts the test")]

mod support;

use std::sync::Arc;

use veyra_domain::audit::{AuditAction, AuditActor, AuditEntry, AuditLog};
use veyra_domain::identity::ConnectorId;
use veyra_domain::storage::{DeletionChanged, DeletionScope, StorageRepository};
use veyra_domain::time::UtcMillis;
use veyra_store::{PricedEvent, Storage, Store};

use support::{HOUR, NOV_8, TempDb, bundled_catalog, event, priced, tokens};

const DAY: i64 = 24 * HOUR;

/// One priced event for each `(key, connector, at)`.
fn events(events: &[(&str, &str, i64)]) -> Vec<PricedEvent> {
    let catalog = bundled_catalog();
    events
        .iter()
        .map(|(key, connector, at)| {
            let mut e = event(key, *at, tokens(100, 10));
            e.source.connector = ConnectorId::new(*connector).unwrap();
            priced(e, &catalog)
        })
        .collect()
}

const STORED: [(&str, &str, i64); 4] = [
    ("a", "one", NOV_8),
    ("b", "two", NOV_8 + HOUR),
    ("c", "one", NOV_8 + DAY),
    ("d", "two", NOV_8 + DAY + HOUR),
];

fn stored(dir: &TempDb) -> (Arc<Store>, Storage) {
    let database = dir.path().join("delete.db");
    let store = Arc::new(Store::open(&database).unwrap());
    store
        .write_events(&events(&STORED), UtcMillis(NOV_8))
        .unwrap();
    let storage = Storage::new(Arc::clone(&store), database, dir.path().join("backups"));
    (store, storage)
}

/// The record of a deletion.
fn entry() -> AuditEntry {
    AuditEntry {
        at: UtcMillis(NOV_8),
        actor: AuditActor::User,
        action: AuditAction::Delete,
        detail: "synthetic".to_owned(),
    }
}

#[test]
fn deletes_only_the_events_in_scope_and_their_summaries() {
    let dir = TempDb::new();
    let (_, storage) = stored(&dir);
    let first_day = DeletionScope {
        from: Some(UtcMillis(NOV_8)),
        until: Some(UtcMillis(NOV_8 + DAY)),
        connector: Some("one".to_owned()),
    };
    let preview = storage.deletion_preview(&first_day).unwrap();
    assert_eq!(preview.events, 1);
    assert_eq!(preview.first_event_at, Some(UtcMillis(NOV_8)));

    storage.delete_events(&first_day, 1, &entry()).unwrap();
    assert_eq!(storage.deletion_preview(&first_day).unwrap().events, 0);
    // The summaries the pages read agree with the events left.
    let footprint = storage.footprint().unwrap();
    assert_eq!(footprint.events, 3);
    assert_eq!(footprint.first_event_at, Some(UtcMillis(NOV_8 + HOUR)));

    let everything = DeletionScope::default();
    assert_eq!(storage.deletion_preview(&everything).unwrap().events, 3);
    storage.delete_events(&everything, 3, &entry()).unwrap();
    let footprint = storage.footprint().unwrap();
    assert_eq!((footprint.events, footprint.first_event_at), (0, None));
}

/// The Sources page shows how many requests each connector has stored.
#[test]
fn requests_are_counted_per_connector_through_every_change() {
    let dir = TempDb::new();
    let (store, storage) = stored(&dir);
    for connector in ["one", "two", "unused"] {
        store
            .register_source(connector, "/root", UtcMillis(NOV_8))
            .unwrap();
    }
    let counts = || {
        let health = store.source_health(UtcMillis(0)).unwrap();
        health.iter().map(|h| h.events).collect::<Vec<_>>()
    };
    assert_eq!(counts(), [2, 2, 0]);

    // The same request again changes nothing, unless a better copy comes from elsewhere.
    let again = events(&[("a", "one", NOV_8)]);
    store.write_events(&again, UtcMillis(NOV_8)).unwrap();
    assert_eq!(counts(), [2, 2, 0]);
    let mut better = event("a", NOV_8, tokens(100, 90));
    better.source.connector = ConnectorId::new("two").unwrap();
    let better = priced(better, &bundled_catalog());
    store.write_events(&[better], UtcMillis(NOV_8)).unwrap();
    assert_eq!(counts(), [1, 3, 0]);

    let connector_two = DeletionScope {
        connector: Some("two".to_owned()),
        ..DeletionScope::default()
    };
    storage.delete_events(&connector_two, 3, &entry()).unwrap();
    assert_eq!(counts(), [1, 0, 0]);
}

#[test]
fn open_bounds_widen_the_scope() {
    let dir = TempDb::new();
    let (_, storage) = stored(&dir);
    let since_second_day = DeletionScope {
        from: Some(UtcMillis(NOV_8 + DAY)),
        ..DeletionScope::default()
    };
    assert_eq!(
        storage.deletion_preview(&since_second_day).unwrap().events,
        2
    );
    let connector_two = DeletionScope {
        connector: Some("two".to_owned()),
        ..DeletionScope::default()
    };
    storage.delete_events(&connector_two, 2, &entry()).unwrap();
    assert_eq!(storage.footprint().unwrap().events, 2);
}

/// Changed files are read again from the start, and so is everything after an update to a
/// parser: that must not bring back what the user deleted.
#[test]
fn deleted_events_stay_deleted_when_read_again() {
    let dir = TempDb::new();
    let (store, storage) = stored(&dir);
    let one = DeletionScope {
        connector: Some("one".to_owned()),
        ..DeletionScope::default()
    };
    storage.delete_events(&one, 2, &entry()).unwrap();

    let mut again = STORED.to_vec();
    again.push(("e", "one", NOV_8 + DAY));
    let summary = store
        .write_events(&events(&again), UtcMillis(NOV_8))
        .unwrap();
    assert_eq!((summary.inserted, summary.deleted), (1, 2));
    assert_eq!(storage.deletion_preview(&one).unwrap().events, 1);

    // Importing is asking for them.
    let summary = store
        .import_events(&events(&STORED[..1]), UtcMillis(NOV_8))
        .unwrap();
    assert_eq!((summary.inserted, summary.deleted), (1, 0));
    let summary = store
        .write_events(&events(&STORED), UtcMillis(NOV_8))
        .unwrap();
    assert_eq!((summary.inserted, summary.deleted), (0, 1));
}

#[test]
fn a_deletion_and_its_record_happen_together_or_not_at_all() {
    let dir = TempDb::new();
    let (store, storage) = stored(&dir);
    let error = storage
        .delete_events(&DeletionScope::default(), 3, &entry())
        .unwrap_err();
    assert_eq!(
        error.downcast_ref::<DeletionChanged>(),
        Some(&DeletionChanged {
            expected: 3,
            found: 4
        })
    );
    assert_eq!(storage.footprint().unwrap().events, 4);
    assert_eq!(store.audit_entries(5).unwrap(), []);

    storage
        .delete_events(&DeletionScope::default(), 4, &entry())
        .unwrap();
    assert_eq!(store.audit_entries(5).unwrap(), [entry()]);
}
