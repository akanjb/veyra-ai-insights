//! What still works when the database cannot be opened: the reason, restoring a backup,
//! starting with an empty database, and the facts for a problem report.

#![allow(
    clippy::unwrap_used,
    reason = "integration tests: a failure aborts the test"
)]

mod support;

use std::path::PathBuf;
use std::sync::Arc;

use veyra_app::dto::{
    BuildProfile, DiagnosticsRequest, FreshStartRequest, RestoreRequest, StartPhase, StartProblem,
    StartStatusRequest, StorageRequest,
};
use veyra_app::{Api, ApiError, AppMetadata, Recovery, StartFailure};
use veyra_domain::storage::{BackupReason, StorageRepository};
use veyra_domain::time::UtcMillis;
use veyra_store::{BackupFolder, Storage, Store};
use veyra_testkit::TempDir;

use support::{Shell, ingested};

fn unattached() -> Api {
    Api::new(AppMetadata {
        product_name: "Veyra".to_owned(),
        version: "0.0.0".to_owned(),
        build_profile: BuildProfile::Debug,
    })
}

/// An installation whose database file is damaged and which has one backup.
struct Damaged {
    dir: TempDir,
    api: Api,
    shell: Shell,
}

impl Damaged {
    fn new() -> Self {
        let dir = TempDir::new("veyra-start");
        let database = dir.path().join("veyra.db");
        let store = Arc::new(Store::open(&database).unwrap());
        Storage::new(store, database.clone(), dir.path().join("backups"))
            .create_backup(UtcMillis(1), BackupReason::Regular)
            .unwrap();
        std::fs::write(&database, "not a database, and longer than its header").unwrap();
        let shell = Shell::default();
        let api = unattached();
        api.attach(Err(StartFailure {
            problem: StartProblem::Damaged,
            details: "VEYRA-CANARY details".to_owned(),
            recovery: Some(Recovery {
                backups: Arc::new(BackupFolder::new(database, dir.path().join("backups"))),
                control: Box::new(shell.clone()),
            }),
        }));
        Self { dir, api, shell }
    }

    fn database(&self) -> PathBuf {
        self.dir.path().join("veyra.db")
    }
}

#[test]
fn the_status_follows_the_start() {
    let api = unattached();
    let status = |api: &Api| api.get_start_status(StartStatusRequest {}).unwrap();
    assert_eq!(status(&api).phase, StartPhase::Starting);
    assert!(matches!(
        api.start_fresh(FreshStartRequest {}),
        Err(ApiError::Busy { .. })
    ));
    let data = ingested();
    assert_eq!(status(&support::api(&data)).phase, StartPhase::Ready);
    // Another copy of Veyra has the database: there is nothing to restore here.
    api.attach(Err(StartFailure {
        problem: StartProblem::AlreadyRunning,
        details: String::new(),
        recovery: None,
    }));
    let status = status(&api);
    assert_eq!(status.problem, Some(StartProblem::AlreadyRunning));
    assert!(!status.recoverable);
    assert!(matches!(
        api.start_fresh(FreshStartRequest {}),
        Err(ApiError::Internal { .. })
    ));
}

#[test]
fn the_first_open_is_known_from_the_start_and_after_a_failure() {
    let first_open = |api: &Api| {
        api.get_start_status(StartStatusRequest {})
            .unwrap()
            .first_open
    };
    let later = unattached();
    assert!(!first_open(&later));
    let damaged = Damaged::new();
    damaged.api.set_first_open(true);
    assert!(first_open(&damaged.api));
    let starting = unattached();
    starting.set_first_open(true);
    assert!(first_open(&starting));
}

#[test]
fn a_backup_replaces_a_damaged_database() {
    let damaged = Damaged::new();
    let status = damaged.api.get_start_status(StartStatusRequest {}).unwrap();
    assert_eq!(status.phase, StartPhase::Failed);
    assert_eq!(status.problem, Some(StartProblem::Damaged));
    assert!(status.recoverable && status.reference.is_some());
    // Pages answer with an error instead of data.
    let storage = StorageRequest {
        time_zone: "UTC".to_owned(),
    };
    assert!(damaged.api.get_storage(storage).is_err());

    let request = || RestoreRequest {
        name: status.backups[0].name.clone(),
    };
    let preview = damaged.api.preview_restore(request()).unwrap();
    assert_eq!((preview.events, preview.current_events), (0, None));
    damaged.api.restore_backup(request()).unwrap();
    assert_eq!(damaged.shell.restarts(), 1);
    assert!(Store::open_installed(&damaged.database()).is_ok());
}

#[test]
fn a_damaged_database_is_set_aside_not_deleted() {
    let damaged = Damaged::new();
    // Nothing happens until the user agrees in the dialog.
    damaged.shell.decline(true);
    assert!(matches!(
        damaged.api.start_fresh(FreshStartRequest {}),
        Err(ApiError::Validation { .. })
    ));
    assert!(damaged.database().exists());
    assert_eq!(damaged.shell.restarts(), 0);

    damaged.shell.decline(false);
    damaged.api.start_fresh(FreshStartRequest {}).unwrap();
    assert_eq!(damaged.shell.restarts(), 1);
    assert!(!damaged.database().exists());
    let kept = std::fs::read_dir(damaged.dir.path())
        .unwrap()
        .filter(|entry| {
            let name = entry.as_ref().unwrap().file_name();
            name.to_string_lossy().starts_with("veyra.db.set-aside-")
        });
    assert_eq!(kept.count(), 1);

    // A database that works is never set aside this way.
    let data = ingested();
    assert!(matches!(
        support::api(&data).start_fresh(FreshStartRequest {}),
        Err(ApiError::Validation { .. })
    ));
}

#[test]
fn diagnostics_say_how_starting_went_and_end_with_the_log() {
    let damaged = Damaged::new();
    let log = damaged.dir.path().join("veyra.log");
    let lines: Vec<String> = (0..300).map(|n| format!("line {n}.")).collect();
    std::fs::write(&log, lines.join("\n")).unwrap();
    damaged.api.set_log_file(log);
    let text = damaged
        .api
        .get_diagnostics(DiagnosticsRequest {})
        .unwrap()
        .text;
    assert!(text.starts_with("Veyra 0.0.0 (Debug)\n"));
    assert!(text.contains("Data: failed (Damaged)"));
    assert!(text.contains("line 299.") && !text.contains("line 99."));
    assert!(!text.contains("VEYRA-CANARY"));
}
