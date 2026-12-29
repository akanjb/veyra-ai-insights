//! Sources & Health: consent state, freshness, files, stored requests and issues.

use veyra_domain::connector::{Capabilities, Support};
use veyra_domain::source::{ConnectorDescriptor, SourceHealth, SourceRecord};
use veyra_domain::time::UtcMillis;

use super::internal;
use crate::DataServices;
use crate::dto::{Capability, IssueCount, SourceList, SourceSummary, SupportLevel};
use crate::error::ApiError;

/// How far back "recent issues" reach.
const ISSUE_WINDOW_MS: i64 = 7 * 86_400_000;

/// The connector a source belongs to (absent for connectors not in this build).
fn descriptor<'a>(data: &'a DataServices, connector_id: &str) -> Option<&'a ConnectorDescriptor> {
    data.connectors
        .iter()
        .find(|d| d.id.as_str() == connector_id)
}

/// The capability matrix shown for a connector, in display order.
fn capabilities(capabilities: &Capabilities) -> Vec<Capability> {
    [
        ("Tokens", capabilities.tokens),
        ("Cache", capabilities.cache),
        ("Reasoning", capabilities.reasoning),
        ("Tools", capabilities.tools),
        ("Sessions", capabilities.sessions),
        ("Projects", capabilities.projects),
    ]
    .into_iter()
    .map(|(label, support)| {
        let (support, note) = match support {
            Support::Full => (SupportLevel::Full, None),
            Support::Partial(note) => (SupportLevel::Partial, Some(note.to_owned())),
            Support::None => (SupportLevel::Unsupported, None),
        };
        Capability {
            label: label.to_owned(),
            support,
            note,
        }
    })
    .collect()
}

/// Builds one source's summary.
pub(crate) fn summary(
    data: &DataServices,
    record: &SourceRecord,
    health: Option<&SourceHealth>,
) -> SourceSummary {
    let descriptor = descriptor(data, &record.connector_id);
    let health = health.cloned().unwrap_or_default();
    SourceSummary {
        id: record.id,
        connector_id: record.connector_id.clone(),
        display_name: descriptor.map_or_else(
            || record.connector_id.clone(),
            |d| d.display_name.to_owned(),
        ),
        root: record.root.clone(),
        enabled: record.enabled,
        documented_format: descriptor.is_some_and(|d| d.documented_format),
        consented_at: record.consented_at.map(|t| t.0),
        last_scan_at: record.last_scan_at.map(|t| t.0),
        last_success_at: record.last_success_at.map(|t| t.0),
        last_error: record.last_error.clone(),
        files_active: health.files_active,
        files_missing: health.files_missing,
        last_ingested_at: health.last_ingested_at.map(|t| t.0),
        events: health.events,
        recent_problems: health.recent_issues.iter().map(|(_, n)| n).sum(),
        recent_issues: health
            .recent_issues
            .into_iter()
            .map(|(kind, occurrences)| IssueCount { kind, occurrences })
            .collect(),
        capabilities: descriptor.map_or_else(Vec::new, |d| capabilities(&d.capabilities)),
    }
}

/// Every source with its health.
pub(crate) fn list(data: &DataServices, now: UtcMillis) -> Result<SourceList, ApiError> {
    let records = data.sources.sources().map_err(|e| internal(&e))?;
    let health = data
        .sources
        .health(UtcMillis(now.0 - ISSUE_WINDOW_MS))
        .map_err(|e| internal(&e))?;
    let sources = records
        .iter()
        .map(|record| {
            let health = health.iter().find(|h| h.source_id == record.id);
            summary(data, record, health)
        })
        .collect();
    let not_found = data
        .connectors
        .iter()
        .filter(|d| !records.iter().any(|r| r.connector_id == d.id.as_str()))
        .map(|d| d.display_name.to_owned())
        .collect();
    Ok(SourceList { sources, not_found })
}
