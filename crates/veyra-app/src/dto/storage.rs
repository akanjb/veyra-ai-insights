use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::analytics::Labelled;

/// Request for [`crate::Api::get_storage`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StorageRequest {
    /// IANA time zone the months are counted in.
    pub time_zone: String,
}

/// The space one table takes, its indexes included.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TableBytes {
    pub table: String,
    #[ts(type = "number")]
    pub bytes: u64,
}

/// Events recorded in one local month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MonthEvents {
    /// `YYYY-MM`.
    pub month: String,
    #[ts(type = "number")]
    pub events: u64,
}

/// A backup of the database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    /// Identifies the backup in restore requests.
    pub name: String,
    /// UTC epoch milliseconds.
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number")]
    pub bytes: u64,
    /// Taken just before stored usage was deleted, rather than daily or on request.
    pub before_deletion: bool,
}

/// Something the user did that the audit log records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AuditedAction {
    /// UTC epoch milliseconds.
    #[ts(type = "number")]
    pub at: i64,
    /// What was done, in words, without personal data.
    pub detail: String,
}

/// The Storage page: Veyra's own database and its backups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StorageOverview {
    /// The database file and its write-ahead log.
    #[ts(type = "number")]
    pub database_bytes: u64,
    /// Largest first.
    pub tables: Vec<TableBytes>,
    #[ts(type = "number")]
    pub events: u64,
    #[ts(type = "number | null")]
    pub first_event_at: Option<i64>,
    #[ts(type = "number | null")]
    pub last_event_at: Option<i64>,
    /// Every application with stored usage, by name: what a deletion can be limited to.
    /// `key` is the connector.
    pub applications: Vec<Labelled>,
    /// From the first event's month to the last's, empty months included.
    pub months: Vec<MonthEvents>,
    /// Newest first.
    pub backups: Vec<BackupInfo>,
    /// How many regular backups are kept; older ones are deleted.
    pub kept_backups: u32,
    /// The latest entries of the audit log, newest first.
    pub audit_log: Vec<AuditedAction>,
}

/// Request for [`crate::Api::create_backup`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CreateBackupRequest {}

/// Request for [`crate::Api::preview_restore`] and [`crate::Api::restore_backup`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RestoreRequest {
    /// A backup name from [`StorageOverview::backups`].
    pub name: String,
}

/// What restoring a backup would change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RestorePreview {
    pub backup: BackupInfo,
    /// Events in the backup.
    #[ts(type = "number")]
    pub events: u64,
    #[ts(type = "number | null")]
    pub first_event_at: Option<i64>,
    #[ts(type = "number | null")]
    pub last_event_at: Option<i64>,
    /// Events stored now, which the backup replaces. Unknown when the database could not be
    /// opened.
    #[ts(type = "number | null")]
    pub current_events: Option<u64>,
}

/// A restore is staged; Veyra restarts to apply it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RestoreScheduled {}

/// Request for [`crate::Api::preview_delete`], and what [`crate::Api::delete_data`]
/// deletes: which stored usage to delete. Every part left out widens the scope; all left out means
/// everything Veyra stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PreviewDeleteRequest {
    /// IANA time zone the days are in.
    pub time_zone: String,
    /// First local day (`YYYY-MM-DD`), inclusive.
    pub start: Option<String>,
    /// Last local day (`YYYY-MM-DD`), inclusive.
    pub end: Option<String>,
    /// Only usage read by this connector.
    pub connector_id: Option<String>,
}

/// Request for [`crate::Api::delete_data`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DeleteDataRequest {
    pub scope: PreviewDeleteRequest,
    /// The events the user was shown and confirmed ([`DeletePreview::events`]). Nothing is
    /// deleted when the scope covers a different number by now.
    #[ts(type = "number")]
    pub expected_events: u64,
}

/// The stored usage a deletion covers, before anything changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DeletePreview {
    #[ts(type = "number")]
    pub events: u64,
    #[ts(type = "number | null")]
    pub first_event_at: Option<i64>,
    #[ts(type = "number | null")]
    pub last_event_at: Option<i64>,
}

/// Stored usage was deleted after a backup was taken.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DataDeleted {
    #[ts(type = "number")]
    pub events: u64,
    /// The backup taken just before, which undoes the deletion when restored.
    pub backup: BackupInfo,
}
