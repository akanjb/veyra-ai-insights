//! Importing a chat app's data export the user chooses (ADR-040).

use veyra_domain::audit::AuditAction;
use veyra_domain::import::ImportError;

use crate::DataServices;
use crate::dto::ExportImported;
use crate::error::ApiError;
use crate::views::audit::note;
use crate::views::internal;

/// File types the dialog offers: the archive as the provider sends it, or the
/// conversations document from inside it.
const EXTENSIONS: [&str; 2] = ["zip", "json"];

/// What the user is told about a failed import, after recording what it stored.
fn failed(data: &DataServices, error: &ImportError) -> ApiError {
    if let ImportError::Interrupted {
        app_name, stored, ..
    } = error
    {
        note(
            data,
            AuditAction::Import,
            &format!("a {app_name} export was read in part: {stored} replies stored"),
        );
    }
    match error {
        ImportError::NotRecognized
        | ImportError::Unreadable(_)
        | ImportError::Interrupted { .. } => ApiError::Validation {
            message: error.to_string(),
        },
        ImportError::Storage(_) => internal(error),
    }
}

/// Asks for an export, reads it and records the import in the audit log.
pub fn import(data: &DataServices) -> Result<ExportImported, ApiError> {
    let picked = data
        .picker
        .pick("Data export", &EXTENSIONS)
        .map_err(|message| ApiError::SourceUnavailable { message })?;
    let Some(mut file) = picked else {
        return Ok(ExportImported {
            imported: false,
            app: None,
            conversations: 0,
            skipped: 0,
            replies: 0,
            added: 0,
            updated: 0,
            unchanged: 0,
        });
    };
    let summary = data
        .importer
        .import(&mut *file)
        .map_err(|e| failed(data, &e))?;
    let counts = summary.counts;
    // The detail names the app, never the file.
    note(
        data,
        AuditAction::Import,
        &format!(
            "{} replies read from a {} export: {} added, {} updated, {} already stored",
            counts.replies, summary.app_name, summary.inserted, summary.updated, summary.unchanged
        ),
    );
    Ok(ExportImported {
        imported: true,
        app: Some(summary.app_name.to_owned()),
        conversations: counts.conversations,
        skipped: counts.skipped,
        replies: counts.replies,
        added: summary.inserted,
        updated: summary.updated,
        unchanged: summary.unchanged,
    })
}
