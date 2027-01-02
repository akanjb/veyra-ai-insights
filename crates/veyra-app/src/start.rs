//! How starting went, and what is possible when it failed: the backups can be restored or
//! the database set aside, because neither needs the database to open.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use veyra_domain::source::PortError;
use veyra_domain::storage::BackupFiles;
use veyra_domain::time::UtcMillis;

use crate::dto::{
    AppInfoRequest, Diagnostics, DiagnosticsRequest, FreshStart, FreshStartRequest, StartPhase,
    StartProblem, StartStatus, StartStatusRequest,
};
use crate::error::ApiError;
use crate::shell::{AppControl, Question, confirmed};
use crate::views::storage::backup_info;
use crate::{Api, DataServices};

/// The most recent lines of the log that diagnostics include.
const DIAGNOSTIC_LINES: usize = 200;

/// Why the data services did not start.
pub struct StartFailure {
    pub problem: StartProblem,
    /// For the log only: it can hold technical details.
    pub details: String,
    /// What can still be done, unless another copy of Veyra is using the database.
    pub recovery: Option<Recovery>,
}

/// What works without the database.
pub struct Recovery {
    pub backups: Arc<dyn BackupFiles>,
    pub control: Box<dyn AppControl>,
}

/// How starting ended.
pub(crate) enum Started {
    Ready(Box<DataServices>),
    Failed {
        problem: StartProblem,
        /// What every data command answers.
        error: ApiError,
        recovery: Option<Recovery>,
    },
}

impl std::fmt::Debug for Started {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ready(_) => f.write_str("Ready"),
            Self::Failed { problem, .. } => f.debug_tuple("Failed").field(problem).finish(),
        }
    }
}

impl Started {
    pub(crate) fn new(services: Result<DataServices, StartFailure>) -> Self {
        match services {
            Ok(data) => Self::Ready(Box::new(data)),
            Err(failure) => Self::Failed {
                problem: failure.problem,
                error: ApiError::internal(&failure.details),
                recovery: failure.recovery,
            },
        }
    }

    /// The backups and the way to restart, when there are any.
    fn files(&self) -> Option<(&dyn BackupFiles, &dyn AppControl)> {
        match self {
            Self::Ready(data) => Some((&*data.storage as &dyn BackupFiles, &*data.control)),
            Self::Failed { recovery, .. } => recovery
                .as_ref()
                .map(|recovery| (&*recovery.backups, &*recovery.control)),
        }
    }
}

/// The last lines of a text file, or nothing when it cannot be read.
fn last_lines(path: &Path, count: usize) -> String {
    let text = std::fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

impl Api {
    /// The backups and the way to restart, also when the database could not be opened.
    pub(crate) fn backup_files(&self) -> Result<(&dyn BackupFiles, &dyn AppControl), ApiError> {
        match self.started().and_then(Started::files) {
            Some(files) => Ok(files),
            // Still starting, or another copy of Veyra has the database.
            None => Err(self.data().err().unwrap_or_else(ApiError::starting)),
        }
    }

    /// Whether Veyra's data is ready, and if it could not be opened, why and which backups
    /// can be restored.
    ///
    /// # Errors
    /// [`ApiError::Internal`] when the backup folder cannot be read.
    pub fn get_start_status(&self, _request: StartStatusRequest) -> Result<StartStatus, ApiError> {
        let status = |phase| StartStatus {
            phase,
            first_open: self.first_open.get().copied().unwrap_or(false),
            problem: None,
            reference: None,
            recoverable: false,
            backups: Vec::new(),
        };
        let (problem, error, recovery) = match self.started() {
            None => return Ok(status(StartPhase::Starting)),
            Some(Started::Ready(_)) => return Ok(status(StartPhase::Ready)),
            Some(Started::Failed {
                problem,
                error,
                recovery,
            }) => (problem, error, recovery),
        };
        let backups = match recovery {
            Some(recovery) => recovery
                .backups
                .backups()
                .map_err(|e: PortError| ApiError::internal(&e))?,
            None => Vec::new(),
        };
        Ok(StartStatus {
            problem: Some(*problem),
            reference: match error {
                ApiError::Internal { correlation_id } => Some(correlation_id.clone()),
                _ => None,
            },
            recoverable: recovery.is_some(),
            backups: backups.into_iter().map(backup_info).collect(),
            ..status(StartPhase::Failed)
        })
    }

    /// Asks the user, sets a database that cannot be opened aside, under another name in the same folder,
    /// and restarts with an empty one. Usage is read again once the sources are turned on.
    ///
    /// # Errors
    /// [`ApiError::Validation`] when the database is open or the user does not agree;
    /// [`ApiError::Busy`] while starting; [`ApiError::Internal`] when the file cannot be moved.
    pub fn start_fresh(&self, _request: FreshStartRequest) -> Result<FreshStart, ApiError> {
        if self.data().is_ok() {
            return Err(ApiError::Validation {
                message: "the database is in use; delete stored usage instead".to_owned(),
            });
        }
        let (backups, control) = self.backup_files()?;
        confirmed(
            control,
            &Question {
                title: "Start with an empty database",
                message: "Set the damaged database aside and start with an empty one? Veyra \
                          restarts, and reads your usage again once you turn the sources on."
                    .to_owned(),
                agree: "Start empty",
            },
        )?;
        backups
            .set_database_aside(UtcMillis::now())
            .map_err(|e| ApiError::internal(&e))?;
        log::info!("the database was set aside to start with an empty one");
        control.restart();
        Ok(FreshStart {})
    }

    /// Names the file that problems are logged to, for [`Self::get_diagnostics`]. Only the
    /// first call has an effect.
    pub fn set_log_file(&self, path: PathBuf) {
        let _ = self.log_file.set(path);
    }

    /// Says whether Veyra is opened for the first time since the computer was started, for
    /// [`Self::get_start_status`]. Only the first call has an effect.
    pub fn set_first_open(&self, first: bool) {
        let _ = self.first_open.set(first);
    }

    /// Facts for a problem report: the version, the system, how starting went and the latest
    /// lines of the log. None of it names a file, a project or any usage.
    ///
    /// # Errors
    /// Never fails today; the `Result` keeps the signature uniform across commands.
    pub fn get_diagnostics(&self, _request: DiagnosticsRequest) -> Result<Diagnostics, ApiError> {
        let app = self.get_app_info(AppInfoRequest {})?;
        let start = match self.started() {
            None => "starting".to_owned(),
            Some(Started::Ready(_)) => "ready".to_owned(),
            Some(Started::Failed { problem, .. }) => format!("failed ({problem:?})"),
        };
        let mut text = format!(
            "{} {} ({:?})\n{} {}\nData: {start}\n",
            app.product_name, app.version, app.build_profile, app.os, app.arch
        );
        let log = self
            .log_file
            .get()
            .map(|path| last_lines(path, DIAGNOSTIC_LINES))
            .unwrap_or_default();
        let log = if log.is_empty() { "(empty)" } else { &log };
        let _ = write!(text, "\nLog:\n{log}\n");
        Ok(Diagnostics { text })
    }

    /// Stops reading sources, before the process ends.
    pub fn shut_down(&self) {
        if let Ok(data) = self.data() {
            data.ingest.stop();
        }
    }
}
