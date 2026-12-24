//! The Storage page: the database's size, what it holds and its backups (ADR-033).

use std::collections::{BTreeMap, HashSet};

use jiff::tz::TimeZone;
use veyra_analytics::dimension::{Dimension, Filters};
use veyra_analytics::engine::QueryResult;
use veyra_analytics::query::{Period, QuerySpec, TimeGrain};
use veyra_domain::source::ConnectorDescriptor;
use veyra_domain::storage::{Backup, BackupContents, BackupReason, DeletionScope, Footprint};
use veyra_domain::time::UtcMillis;

use super::{evaluated, internal, local_time};
use crate::DataServices;
use crate::dto::{
    BackupInfo, DeletePreview, Labelled, MonthEvents, PreviewDeleteRequest, StorageOverview,
    TableBytes,
};
use crate::error::ApiError;
use crate::scope::date;

pub(crate) fn backup_info(backup: Backup) -> BackupInfo {
    BackupInfo {
        name: backup.name,
        created_at: backup.created_at.0,
        bytes: backup.bytes,
        before_deletion: backup.reason == BackupReason::BeforeDeletion,
    }
}

/// Everything stored, per application and local month, from the first event's month to the
/// last's. `None` when nothing is stored.
fn stored_usage(
    data: &DataServices,
    footprint: &Footprint,
    time_zone: &TimeZone,
) -> Result<Option<QueryResult>, ApiError> {
    let (Some(first), Some(last)) = (footprint.first_event_at, footprint.last_event_at) else {
        return Ok(None);
    };
    let first_day = local_time(first, time_zone)?.date().first_of_month();
    let after_last = local_time(last, time_zone)?
        .date()
        .tomorrow()
        .map_err(|e| internal(&e))?;
    let days = first_day
        .until(after_last)
        .map_err(|e| internal(&e))?
        .get_days();
    let period = Period::local_days(first_day, days, time_zone).map_err(|e| internal(&e))?;
    evaluated(
        data,
        &QuerySpec {
            period,
            comparison: None,
            filters: Filters::new(),
            group_by: vec![Dimension::App],
            grain: TimeGrain::Month,
            time_zone: time_zone.clone(),
        },
    )
    .map(Some)
}

fn months(usage: &QueryResult, time_zone: &TimeZone) -> Result<Vec<MonthEvents>, ApiError> {
    usage
        .series
        .iter()
        .map(|point| {
            let month = local_time(point.start, time_zone)?.date();
            Ok(MonthEvents {
                month: format!("{:04}-{:02}", month.year(), month.month()),
                events: point.sums.events,
            })
        })
        .collect()
}

/// Every connector, capture route and importer whose usage Veyra can store.
fn descriptors(data: &DataServices) -> Vec<ConnectorDescriptor> {
    let routes = data.capture_routes.iter().map(|r| r.descriptor());
    data.connectors
        .iter()
        .chain(routes)
        .cloned()
        .chain(data.importer.apps())
        .collect()
}

/// The applications with stored usage, each named by its connector, by name.
fn applications(data: &DataServices, usage: &QueryResult) -> Vec<Labelled> {
    let stored: HashSet<&str> = usage
        .groups
        .iter()
        .filter_map(|group| group.key.first()?.as_deref())
        .collect();
    // Two readers of one application, such as its log and its receiver, share a connector.
    let by_name: BTreeMap<_, _> = descriptors(data)
        .into_iter()
        .filter(|d| stored.contains(d.app.as_str()))
        .map(|d| ((d.display_name, d.id.as_str().to_owned()), d))
        .collect();
    by_name
        .into_values()
        .map(|d| Labelled {
            key: d.id.as_str().to_owned(),
            label: d.display_name.to_owned(),
        })
        .collect()
}

/// The Storage page in `time_zone`.
pub(crate) fn overview(
    data: &DataServices,
    time_zone: &TimeZone,
) -> Result<StorageOverview, ApiError> {
    let footprint = data.storage.footprint().map_err(|e| internal(&e))?;
    let backups = data.storage.backups().map_err(|e| internal(&e))?;
    let usage = stored_usage(data, &footprint, time_zone)?;
    Ok(StorageOverview {
        database_bytes: footprint.database_bytes,
        months: usage
            .as_ref()
            .map_or_else(|| Ok(Vec::new()), |usage| months(usage, time_zone))?,
        applications: usage
            .as_ref()
            .map_or_else(Vec::new, |usage| applications(data, usage)),
        tables: footprint
            .tables
            .iter()
            .map(|t| TableBytes {
                table: t.table.clone(),
                bytes: t.bytes,
            })
            .collect(),
        events: footprint.events,
        first_event_at: footprint.first_event_at.map(|at: UtcMillis| at.0),
        last_event_at: footprint.last_event_at.map(|at| at.0),
        backups: backups.into_iter().map(backup_info).collect(),
        kept_backups: data.storage.kept_backups(),
        audit_log: super::audit::latest(data)?,
    })
}

/// The stored events a deletion request covers: its local days as UTC bounds on bucket
/// edges, and its connector.
///
/// # Errors
/// [`ApiError::Validation`] for an unknown time zone or connector, a malformed day, or a
/// last day before the first.
pub(crate) fn deletion_scope(
    data: &DataServices,
    request: PreviewDeleteRequest,
) -> Result<DeletionScope, ApiError> {
    let invalid = |message: String| ApiError::Validation { message };
    let zone = TimeZone::get(&request.time_zone)
        .map_err(|_| invalid(format!("unknown time zone `{}`", request.time_zone)))?;
    let start = request
        .start
        .as_deref()
        .map(|d| date(d, "start"))
        .transpose()?;
    let end = request.end.as_deref().map(|d| date(d, "end")).transpose()?;
    if let (Some(start), Some(end)) = (start, end)
        && end < start
    {
        return Err(invalid("the last day is before the first".to_owned()));
    }
    let day = |date| Period::local_days(date, 1, &zone).map_err(|e| invalid(e.to_string()));
    let known = |connector: &str| descriptors(data).iter().any(|d| d.id.as_str() == connector);
    if let Some(connector) = &request.connector_id
        && !known(connector)
    {
        return Err(invalid(format!("unknown connector `{connector}`")));
    }
    Ok(DeletionScope {
        from: start.map(day).transpose()?.map(|p| p.from()),
        until: end.map(day).transpose()?.map(|p| p.until()),
        connector: request.connector_id,
    })
}

/// What a deletion covers, for the dashboard.
pub(crate) fn delete_preview(held: &BackupContents) -> DeletePreview {
    DeletePreview {
        events: held.events,
        first_event_at: held.first_event_at.map(|at| at.0),
        last_event_at: held.last_event_at.map(|at| at.0),
    }
}
