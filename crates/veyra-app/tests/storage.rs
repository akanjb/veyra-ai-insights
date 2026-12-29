//! Contract tests of the Storage page and of backups (ADR-033), on the ingested fixtures.

#![allow(
    clippy::unwrap_used,
    reason = "integration tests: a failure aborts the test"
)]

mod support;

use veyra_app::ApiError;
use veyra_app::dto::{
    CreateBackupRequest, DeleteDataRequest, PreviewDeleteRequest, RestoreRequest, StorageRequest,
};
use veyra_domain::audit::{AuditAction, AuditLog};

use support::{api, api_with_shell, ingested};

fn utc() -> StorageRequest {
    StorageRequest {
        time_zone: "UTC".to_owned(),
    }
}

#[test]
fn the_page_counts_what_is_stored() {
    let data = ingested();
    let page = api(&data).get_storage(utc()).unwrap();
    assert_eq!(page.events, 4, "the fixtures hold four requests");
    assert!(page.database_bytes > 0);
    assert!(page.tables.iter().any(|t| t.table == "usage_events"));
    let monthly: u64 = page.months.iter().map(|m| m.events).sum();
    assert_eq!(monthly, page.events);
    assert_eq!(page.months.last().unwrap().month, "2026-11");
    assert_eq!(page.backups.len(), 0);
    assert_eq!(page.kept_backups, 7);
}

#[test]
fn a_backup_is_previewed_then_restored_on_restart() {
    let data = ingested();
    let (api, _, shell) = api_with_shell(&data);
    let backup = api.create_backup(CreateBackupRequest {}).unwrap();
    assert_eq!(
        api.get_storage(utc()).unwrap().backups,
        vec![backup.clone()]
    );

    let preview = api
        .preview_restore(RestoreRequest {
            name: backup.name.clone(),
        })
        .unwrap();
    assert_eq!(preview.backup, backup);
    assert_eq!(preview.events, 4);
    assert_eq!(preview.current_events, Some(4));
    assert_eq!(shell.restarts(), 0, "a preview changes nothing");

    let request = || RestoreRequest {
        name: backup.name.clone(),
    };
    shell.decline(true);
    assert!(matches!(
        api.restore_backup(request()),
        Err(ApiError::Validation { .. })
    ));
    assert_eq!(shell.restarts(), 0, "not confirmed in the dialog");

    shell.decline(false);
    api.restore_backup(request()).unwrap();
    assert_eq!(shell.restarts(), 1);
    let audit = data.store.audit_entries(1).unwrap();
    assert_eq!(audit[0].action, AuditAction::Restore);
}

#[test]
fn unknown_or_outside_backups_are_refused() {
    let data = ingested();
    let api = api(&data);
    for name in ["veyra-1.db", "../veyra.db", "veyra.db"] {
        let request = || RestoreRequest {
            name: name.to_owned(),
        };
        assert!(matches!(
            api.preview_restore(request()),
            Err(ApiError::NotFound { .. })
        ));
        assert!(matches!(
            api.restore_backup(request()),
            Err(ApiError::NotFound { .. })
        ));
    }
    assert!(matches!(
        api.get_storage(StorageRequest {
            time_zone: "Nowhere/Else".to_owned()
        }),
        Err(ApiError::Validation { .. })
    ));
}

fn deletion(
    start: Option<&str>,
    end: Option<&str>,
    connector: Option<&str>,
) -> PreviewDeleteRequest {
    PreviewDeleteRequest {
        time_zone: "UTC".to_owned(),
        start: start.map(str::to_owned),
        end: end.map(str::to_owned),
        connector_id: connector.map(str::to_owned),
    }
}

#[test]
fn stored_usage_is_deleted_after_a_backup_and_audited() {
    let data = ingested();
    let (api, _, shell) = api_with_shell(&data);
    let everything = || deletion(None, None, Some("claude-code"));
    let preview = api.preview_delete(everything()).unwrap();
    assert_eq!(preview.events, 4);
    assert!(preview.first_event_at <= preview.last_event_at);
    assert_eq!(
        api.preview_delete(deletion(Some("2000-01-01"), Some("2000-01-31"), None))
            .unwrap()
            .events,
        0
    );

    let applications = api.get_storage(utc()).unwrap().applications;
    assert_eq!(
        applications.iter().map(|a| &a.key).collect::<Vec<_>>(),
        ["claude-code"]
    );

    // The user confirmed another number than is stored: nothing happens, not even a backup.
    let confirmed = |expected_events| DeleteDataRequest {
        scope: everything(),
        expected_events,
    };
    assert!(matches!(
        api.delete_data(confirmed(3)),
        Err(ApiError::Validation { .. })
    ));
    // The right number, but declined in the dialog: the same.
    shell.decline(true);
    assert!(matches!(
        api.delete_data(confirmed(4)),
        Err(ApiError::Validation { .. })
    ));
    let page = api.get_storage(utc()).unwrap();
    assert_eq!((page.events, page.backups.len()), (4, 0));
    shell.decline(false);

    let deleted = api.delete_data(confirmed(4)).unwrap();
    assert_eq!(deleted.events, 4);
    let page = api.get_storage(utc()).unwrap();
    assert_eq!(page.events, 0);
    assert_eq!(page.applications, vec![]);
    assert_eq!(page.backups, vec![deleted.backup.clone()]);
    let preview = api
        .preview_restore(RestoreRequest {
            name: deleted.backup.name,
        })
        .unwrap();
    assert_eq!(preview.events, 4, "the backup undoes the deletion");
    let audit = data.store.audit_entries(1).unwrap();
    assert_eq!(audit[0].action, AuditAction::Delete);
}

#[test]
fn invalid_deletions_are_refused_without_deleting() {
    let data = ingested();
    let api = api(&data);
    for request in [
        deletion(Some("2026-11-09"), Some("2026-11-08"), None),
        deletion(Some("November"), None, None),
        deletion(None, None, Some("no-such-connector")),
        PreviewDeleteRequest {
            time_zone: "Nowhere/Else".to_owned(),
            ..deletion(None, None, None)
        },
    ] {
        assert!(matches!(
            api.delete_data(DeleteDataRequest {
                scope: request,
                expected_events: 0,
            }),
            Err(ApiError::Validation { .. })
        ));
    }
    assert_eq!(api.get_storage(utc()).unwrap().events, 4);
}
