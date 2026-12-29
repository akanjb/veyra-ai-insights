//! The session explorer and the session timeline.

use std::collections::HashMap;

use veyra_analytics::activity::{DEFAULT_IDLE_THRESHOLD_MS, session_active_ms, session_lengths};
use veyra_analytics::composition::AccuracyComposition;
use veyra_analytics::dimension::Filters;
use veyra_analytics::port::RangeQuery;
use veyra_analytics::sessions::{self as reads, SessionQuery, SessionSummary};
use veyra_domain::time::UtcMillis;

use super::project_names::ProjectNames;
use super::{accuracy_class, internal, measures};
use crate::DataServices;
use crate::dto::{
    SessionDetail, SessionList, SessionRow, SessionSort, TimelineEvent, TokenBreakdown,
    ToolCallSummary,
};
use crate::error::ApiError;
use crate::names::DisplayNames;
use crate::scope::Resolved;

/// The largest page the explorer may request.
const MAX_PAGE_SIZE: u32 = 500;

fn row(
    data: &DataServices,
    projects: &ProjectNames,
    summary: &SessionSummary,
    active_ms: i64,
) -> SessionRow {
    let sums = &summary.sums;
    SessionRow {
        id: summary.id,
        key: summary.key.clone(),
        app: summary.app.clone(),
        project: projects.reference(summary.project),
        models: data.names.label_models(&summary.models),
        is_subagent: summary.is_subagent,
        parent_id: summary.parent_id,
        started_at: summary.first_at.0,
        ended_at: summary.last_at.0,
        active_ms,
        events: sums.events,
        measures: measures(sums),
        unpriced_requests: sums.events_unpriced,
        cost_assumptions: sums.events_partial > 0,
        accuracy: AccuracyComposition::of(sums).weakest().map(accuracy_class),
    }
}

const fn sort(sort: SessionSort) -> reads::SessionSort {
    match sort {
        SessionSort::LastActive => reads::SessionSort::LastActive,
        SessionSort::Tokens => reads::SessionSort::Tokens,
        SessionSort::Cost => reads::SessionSort::Cost,
        SessionSort::Events => reads::SessionSort::Events,
    }
}

/// The active time in `range` of the listed sessions only, by session id.
fn active_times(
    data: &DataServices,
    range: &RangeQuery,
    listed: &[SessionSummary],
) -> Result<HashMap<i64, i64>, ApiError> {
    let ids: Vec<i64> = listed.iter().map(|s| s.id).collect();
    let spans = data
        .analytics
        .session_spans(range, &ids)
        .map_err(|e| internal(&e))?;
    Ok(session_lengths(&spans, DEFAULT_IDLE_THRESHOLD_MS)
        .into_iter()
        .map(|length| (length.session, length.active_ms))
        .collect())
}

/// The whole buckets in which any of the sessions was active.
fn whole_range(sessions: &[SessionSummary]) -> RangeQuery {
    let first = sessions.iter().map(|s| s.first_at.bucket_start().0).min();
    let last = sessions.iter().map(|s| s.last_at.bucket_start().0).max();
    RangeQuery {
        from: UtcMillis(first.unwrap_or(0)),
        until: UtcMillis(last.map_or(0, |at| at + UtcMillis::BUCKET_MILLIS)),
        filters: Filters::new(),
    }
}

/// One page of sessions active in the scope; numbers cover the scope's period.
pub(crate) fn list(
    data: &DataServices,
    scope: &Resolved,
    order: SessionSort,
    page: u32,
    page_size: u32,
) -> Result<SessionList, ApiError> {
    if !(1..=MAX_PAGE_SIZE).contains(&page_size) {
        return Err(ApiError::Validation {
            message: format!("page size must be 1 to {MAX_PAGE_SIZE}"),
        });
    }
    let read = |page: u32| {
        let offset = page
            .checked_mul(page_size)
            .ok_or_else(|| ApiError::Validation {
                message: "page is out of range".to_owned(),
            })?;
        data.analytics
            .sessions(&SessionQuery {
                from: scope.period.from(),
                until: scope.period.until(),
                filters: scope.filters.clone(),
                sort: sort(order),
                limit: page_size,
                offset,
            })
            .map_err(|e| internal(&e))
    };
    let mut page = page;
    let mut result = read(page)?;
    if result.sessions.is_empty() && result.total > 0 {
        // Fewer sessions match than when the page was chosen: show the last page.
        let last = (result.total - 1) / u64::from(page_size);
        page = u32::try_from(last).unwrap_or(u32::MAX);
        result = read(page)?;
    }

    let active = active_times(data, &scope.range(scope.period), &result.sessions)?;
    let projects = ProjectNames::read(data)?;
    let rows = result
        .sessions
        .iter()
        .map(|s| row(data, &projects, s, active.get(&s.id).copied().unwrap_or(0)))
        .collect();
    Ok(SessionList {
        total: result.total,
        page,
        rows,
    })
}

fn timeline_event(names: &DisplayNames, event: &reads::SessionEvent) -> TimelineEvent {
    let t = &event.tokens;
    TimelineEvent {
        at: event.at.0,
        provider: event.provider.clone(),
        model: event
            .model
            .clone()
            .or_else(|| event.raw_model.clone())
            .map(|m| names.label_model(m)),
        tokens: TokenBreakdown {
            input: t.input_uncached,
            cache_read: t.cache_read,
            cache_write: t.cache_write_total(),
            output: t.output_total,
            reasoning: t.reasoning,
            total: t.total().unwrap_or(0),
        },
        cost_nano_usd: event.cost.map(|c| c.0),
        accuracy: accuracy_class(event.token_accuracy),
        tools: event
            .tools
            .iter()
            .map(|tool| ToolCallSummary {
                name: tool.name.clone(),
                mcp_server: tool.mcp_server.clone(),
                is_error: tool.is_error,
            })
            .collect(),
    }
}

fn active_of(events: &[reads::SessionEvent]) -> i64 {
    let times: Vec<UtcMillis> = events.iter().map(|e| e.at).collect();
    session_active_ms(&times, DEFAULT_IDLE_THRESHOLD_MS)
}

/// A whole session with its timeline and subagents.
pub(crate) fn detail(data: &DataServices, id: i64) -> Result<SessionDetail, ApiError> {
    let found = data
        .analytics
        .session(id)
        .map_err(|e| internal(&e))?
        .ok_or_else(|| ApiError::NotFound {
            message: format!("session {id} does not exist"),
        })?;
    let projects = ProjectNames::read(data)?;
    let active = active_times(data, &whole_range(&found.subagents), &found.subagents)?;
    let subagents = found
        .subagents
        .iter()
        .map(|s| row(data, &projects, s, active.get(&s.id).copied().unwrap_or(0)))
        .collect();
    Ok(SessionDetail {
        session: row(data, &projects, &found.summary, active_of(&found.events)),
        events: found
            .events
            .iter()
            .map(|e| timeline_event(&data.names, e))
            .collect(),
        subagents,
    })
}
