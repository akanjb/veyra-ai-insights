//! The database's footprint, backups and restore (ADR-033).

#![allow(clippy::unwrap_used, reason = "test code: a failure aborts the test")]

mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use veyra_domain::audit::{AuditAction, AuditActor, AuditEntry, AuditLog};
use veyra_domain::storage::{BackupFiles, BackupReason, StorageRepository};
use veyra_domain::time::UtcMillis;
use veyra_store::{
    BackupFolder, KEPT_BACKUPS, KEPT_BEFORE_DELETION, Storage, Store, apply_pending_restore,
};

use support::{HOUR, NOV_8, TempDb, bundled_catalog, event, priced, tokens};

const DAY: i64 = 24 * HOUR;

fn write(store: &Store, keys: &[&str]) {
    let catalog = bundled_catalog();
    let events: Vec<_> = keys
        .iter()
        .enumerate()
        .map(|(i, key)| {
            let at = NOV_8 + i64::try_from(i).unwrap() * HOUR;
            priced(event(key, at, tokens(100, 10)), &catalog)
        })
        .collect();
    store.write_events(&events, UtcMillis(NOV_8)).unwrap();
}

/// A new database at `database` holding one event per key, and its storage.
fn stored(database: &Path, keys: &[&str]) -> (Arc<Store>, Storage) {
    let store = Arc::new(Store::open(database).unwrap());
    write(&store, keys);
    let backups = database.with_file_name("backups");
    let storage = Storage::new(Arc::clone(&store), database.to_owned(), backups);
    (store, storage)
}

fn beside(database: &Path, suffix: &str) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn events_in(database: &Path) -> u64 {
    let store = Arc::new(Store::open(database).unwrap());
    let storage = Storage::new(store, database.to_owned(), database.with_file_name("none"));
    storage.footprint().unwrap().events
}

#[test]
fn a_restored_backup_round_trips() {
    let dir = TempDb::new();
    let database = dir.path().join("restore.db");
    let (store, storage) = stored(&database, &["a", "b"]);

    let footprint = storage.footprint().unwrap();
    assert_eq!(footprint.events, 2);
    assert_eq!(footprint.first_event_at, Some(UtcMillis(NOV_8)));
    assert_eq!(footprint.last_event_at, Some(UtcMillis(NOV_8 + HOUR)));
    assert!(
        footprint
            .tables
            .iter()
            .any(|t| t.table == "usage_events" && t.bytes > 0)
    );

    let backup = storage
        .create_backup(UtcMillis(1), BackupReason::Regular)
        .unwrap();
    write(&store, &["c"]);
    let contents = storage.backup_contents(&backup.name).unwrap();
    assert_eq!(contents.events, 2, "the backup holds what was stored then");

    storage.schedule_restore(&backup.name).unwrap();
    drop(storage);
    drop(store);
    assert!(apply_pending_restore(&database).unwrap());
    assert!(!apply_pending_restore(&database).unwrap(), "applied once");
    assert_eq!(events_in(&database), 2);
}

/// The reason to restore may be that the database cannot be opened.
#[test]
fn table_sizes_follow_the_data() {
    let dir = TempDb::new();
    let database = dir.path().join("sizes.db");
    let (store, storage) = stored(&database, &["a"]);
    let before = storage.footprint().unwrap().tables;
    assert_eq!(storage.footprint().unwrap().tables, before);

    let keys: Vec<String> = (0..500).map(|i| format!("more-{i}")).collect();
    write(&store, &keys.iter().map(String::as_str).collect::<Vec<_>>());
    let after = storage.footprint().unwrap().tables;
    let fresh = Storage::new(store, database, dir.path().join("backups"));
    assert_eq!(after, fresh.footprint().unwrap().tables);
    assert_ne!(after, before);
}

#[test]
fn a_restore_replaces_a_damaged_database() {
    let dir = TempDb::new();
    let database = dir.path().join("damaged.db");
    let (store, storage) = stored(&database, &["a", "b"]);
    let backup = storage
        .create_backup(UtcMillis(1), BackupReason::Regular)
        .unwrap();
    drop((store, storage));
    let garbage = b"this is not a database".repeat(400);
    std::fs::write(&database, &garbage).unwrap();
    assert!(Store::open(&database).unwrap_err().is_damage());

    // Needs no open database.
    let folder = BackupFolder::new(database.clone(), dir.path().join("backups"));
    folder.schedule_restore(&backup.name).unwrap();
    drop(Store::open_installed(&database).unwrap());
    assert_eq!(events_in(&database), 2);
    let kept = std::fs::read(beside(&database, ".replaced")).unwrap();
    assert_eq!(kept, garbage, "the damaged file is kept");
}

#[test]
fn the_audit_log_continues_across_a_restore() {
    let dir = TempDb::new();
    let database = dir.path().join("audit.db");
    let (store, storage) = stored(&database, &["a"]);
    let entry = |at: i64, action| AuditEntry {
        at: UtcMillis(at),
        actor: AuditActor::User,
        action,
        detail: "synthetic".to_owned(),
    };
    store.record(&entry(1, AuditAction::Export)).unwrap();
    let backup = storage
        .create_backup(UtcMillis(2), BackupReason::Regular)
        .unwrap();
    store.record(&entry(3, AuditAction::Restore)).unwrap();
    storage.schedule_restore(&backup.name).unwrap();
    drop((store, storage));

    let restored = Store::open_installed(&database).unwrap();
    assert_eq!(
        restored.audit_entries(10).unwrap(),
        [
            entry(3, AuditAction::Restore),
            entry(1, AuditAction::Export)
        ],
        "each entry once, newest first"
    );
}

/// Whatever step of a restore fails, no usage is lost and the next start can try again.
#[cfg(windows)]
#[test]
fn a_restore_that_cannot_finish_leaves_everything_in_place() {
    use std::os::windows::fs::OpenOptionsExt;

    /// Others may read and write the file, but not move or delete it.
    const FILE_SHARE_READ_WRITE: u32 = 0x3;

    let dir = TempDb::new();
    let database = dir.path().join("locked.db");
    let (store, storage) = stored(&database, &["a"]);
    let backup = storage
        .create_backup(UtcMillis(1), BackupReason::Regular)
        .unwrap();
    write(&store, &["b", "c"]);
    storage.schedule_restore(&backup.name).unwrap();
    drop((store, storage));

    for held in ["", ".restore"] {
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ_WRITE)
            .open(beside(&database, held))
            .unwrap();
        assert!(apply_pending_restore(&database).is_err(), "`{held}`");
        drop(lock);
        assert_eq!(events_in(&database), 3, "`{held}`");
        assert!(beside(&database, ".restore").is_file(), "`{held}`");
    }
    assert!(apply_pending_restore(&database).unwrap());
    assert_eq!(events_in(&database), 1);
    assert_eq!(events_in(&beside(&database, ".replaced")), 3);
}

#[test]
fn a_database_can_be_set_aside_to_start_afresh() {
    let dir = TempDb::new();
    let database = dir.path().join("aside.db");
    drop(stored(&database, &["a"]));
    let folder = BackupFolder::new(database.clone(), dir.path().join("backups"));
    folder.set_database_aside(UtcMillis(7)).unwrap();
    assert!(!database.exists());
    assert_eq!(events_in(&database), 0);
    assert_eq!(events_in(&beside(&database, ".set-aside-7")), 1);
}

#[test]
fn only_the_newest_backups_are_kept() {
    let dir = TempDb::new();
    let (_store, storage) = stored(&dir.path().join("keep.db"), &[]);
    let regular = |at| storage.create_backup(UtcMillis(at), BackupReason::Regular);
    let count = i64::try_from(KEPT_BACKUPS).unwrap() + 2;
    for at in 1..=count {
        regular(at).unwrap();
    }
    let kept = storage.backups().unwrap();
    assert_eq!(kept.len(), KEPT_BACKUPS);
    assert_eq!(kept[0].created_at, UtcMillis(count), "newest first");
    // A daily backup is not taken again within a day of the newest.
    let daily = |at| storage.back_up_daily(UtcMillis(at)).unwrap();
    assert!(daily(count + 1).is_none());
    assert!(daily(count + DAY).is_some());
}

#[test]
fn backups_before_deletions_never_push_out_the_regular_ones() {
    let dir = TempDb::new();
    let (_store, storage) = stored(&dir.path().join("reasons.db"), &[]);
    storage
        .create_backup(UtcMillis(1), BackupReason::Regular)
        .unwrap();
    for at in 2..12 {
        storage
            .create_backup(UtcMillis(at), BackupReason::BeforeDeletion)
            .unwrap();
    }
    let backups = storage.backups().unwrap();
    let count = |reason| backups.iter().filter(|b| b.reason == reason).count();
    assert_eq!(count(BackupReason::Regular), 1);
    assert_eq!(count(BackupReason::BeforeDeletion), KEPT_BEFORE_DELETION);
    // Nor do they stand in for the daily one.
    assert!(storage.back_up_daily(UtcMillis(1 + DAY)).unwrap().is_some());
}

#[test]
fn an_interrupted_backup_is_cleaned_up_by_the_next() {
    let dir = TempDb::new();
    let (_store, storage) = stored(&dir.path().join("partial.db"), &[]);
    let backups = dir.path().join("backups");
    std::fs::create_dir(&backups).unwrap();
    for name in ["veyra-1.db.partial", "notes.partial"] {
        std::fs::write(backups.join(name), b"x").unwrap();
    }
    assert_eq!(storage.backups().unwrap(), []);
    storage
        .create_backup(UtcMillis(2), BackupReason::Regular)
        .unwrap();
    assert!(!backups.join("veyra-1.db.partial").exists());
    assert!(backups.join("notes.partial").exists(), "not Veyra's");
}

#[test]
fn names_outside_the_backup_folder_are_refused() {
    let dir = TempDb::new();
    let (_store, storage) = stored(&dir.path().join("x.db"), &[]);
    for name in ["../x.db", "veyra-1.db", "x.db"] {
        assert!(storage.backup_contents(name).is_err(), "{name}");
        assert!(storage.schedule_restore(name).is_err(), "{name}");
    }
}
