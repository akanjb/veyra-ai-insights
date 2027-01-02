use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::storage::BackupInfo;

/// Request for [`crate::Api::get_start_status`]. Intentionally empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct StartStatusRequest {}

/// How far starting has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum StartPhase {
    /// The database is being opened, which takes longer after an update or a restore.
    Starting,
    Ready,
    Failed,
}

/// Why the database could not be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum StartProblem {
    /// Another copy of Veyra is using it.
    AlreadyRunning,
    /// A newer version of Veyra wrote it.
    NewerVersion,
    /// The file is damaged.
    Damaged,
    /// Anything else, such as a full disk or missing rights.
    Other,
}

/// Whether Veyra's data is ready, and what can be done when it is not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StartStatus {
    pub phase: StartPhase,
    /// Whether Veyra is opened for the first time since the computer was started.
    pub first_open: bool,
    /// Why starting failed.
    pub problem: Option<StartProblem>,
    /// Finds the failure in the log.
    pub reference: Option<String>,
    /// Whether a backup can be restored or the database set aside.
    pub recoverable: bool,
    /// The backups that can be restored after a failure, newest first.
    pub backups: Vec<BackupInfo>,
}

/// Request for [`crate::Api::start_fresh`]. Intentionally empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FreshStartRequest {}

/// The database was set aside; Veyra restarts with an empty one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FreshStart {}

/// Request for [`crate::Api::get_diagnostics`]. Intentionally empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DiagnosticsRequest {}

/// Facts for a problem report, as text to copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    pub text: String,
}
