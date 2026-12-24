//! Records what the user changed in the audit log, and shows the latest entries.

use veyra_domain::audit::{AuditAction, AuditActor, AuditEntry};
use veyra_domain::time::UtcMillis;

use super::internal;
use crate::DataServices;
use crate::dto::AuditedAction;
use crate::error::ApiError;

/// Entries the Storage page shows.
const SHOWN: u32 = 20;

/// Records a change that was already made. A failure is logged rather than reported,
/// because the change itself succeeded.
pub(crate) fn note(data: &DataServices, action: AuditAction, detail: &str) {
    let recorded = data.audit.record(&AuditEntry {
        at: UtcMillis::now(),
        actor: AuditActor::User,
        action,
        detail: detail.to_owned(),
    });
    if let Err(error) = recorded {
        log::error!("cannot record \"{detail}\" in the audit log: {error}");
    }
}

/// The latest entries, newest first.
pub(crate) fn latest(data: &DataServices) -> Result<Vec<AuditedAction>, ApiError> {
    Ok(data
        .audit
        .audit_entries(SHOWN)
        .map_err(|e| internal(&e))?
        .into_iter()
        .map(|entry| AuditedAction {
            at: entry.at.0,
            detail: entry.detail,
        })
        .collect())
}
