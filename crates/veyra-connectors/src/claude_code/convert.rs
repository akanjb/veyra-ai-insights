//! Converts one Claude Code log line into canonical records.
//!
//! Rules (from the M2 validation spike, see `docs/connectors/claude-code.md`):
//! - Streaming writes the same request on several lines; the line with a `stop_reason`
//!   and the most tokens is the complete one ([`STOP_BIT`] precedence).
//! - `thinking_tokens` is part of `output_tokens`; a line reporting more thinking than
//!   output is inconsistent, so its reasoning is left unreported (never clamped).
//! - Cache writes are split into 5-minute and 1-hour TTLs; when the split does not add
//!   up to the total, the total is kept as unspecified TTL.
//! - The counts of a request leave out the calls that summarised the conversation or asked
//!   an advisor model; each is billed on its own and becomes a record beside the request.
//! - `<synthetic>` lines are client-generated placeholders, not API usage.

use std::path::Path;

use serde::Deserialize as _;

use veyra_domain::accuracy::{Accuracy, AccuracyMap};
use veyra_domain::event::{Granularity, ServiceTier};
use veyra_domain::identity::Interface;
use veyra_domain::source::RawUsage;
use veyra_domain::telemetry::TelemetryRecord;
use veyra_domain::tokens::TokenCounts;
use veyra_domain::tooling::{ToolCall, ToolOutcome};

use super::record::{Block, CacheCreation, Content, Line, Usage};
use crate::shared::{plain_components, utc_millis};

const SYNTHETIC_MODEL: &str = "<synthetic>";

/// Precedence bit for observations that completed (carry a `stop_reason`); the lower
/// bits hold the observation's total tokens.
pub const STOP_BIT: i64 = 1 << 52;

/// Whether a file is a main session log or a subagent log, judged from its path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileKind {
    Main,
    Subagent { agent: String },
}

impl FileKind {
    pub fn of(relative: &Path) -> Self {
        match plain_components(relative).as_deref() {
            Some([_, _, "subagents", file]) => Self::Subagent {
                // `agent-<id>.jsonl`, where `<id>` is what its lines call `agentId`.
                agent: {
                    let name = file.trim_end_matches(".jsonl");
                    name.strip_prefix("agent-").unwrap_or(name).to_owned()
                },
            },
            _ => Self::Main,
        }
    }
}

fn blocks(line: &Line) -> &[Block] {
    match line.message.as_ref().map(|m| &m.content) {
        Some(Content::Blocks(blocks)) => blocks,
        _ => &[],
    }
}

/// Outcomes of earlier tool calls reported on this line.
pub fn tool_outcomes(line: &Line) -> impl Iterator<Item = ToolOutcome> + '_ {
    blocks(line).iter().filter_map(|block| {
        (block.kind.as_deref() == Some("tool_result"))
            .then(|| block.tool_use_id.clone())
            .flatten()
            .map(|tool_call_id| ToolOutcome {
                tool_call_id,
                is_error: block.is_error.unwrap_or(false),
            })
    })
}

/// The usage records on this line, none when the line carries no API usage, or the kind of
/// problem that made it unusable.
pub fn usage(line: &Line, file: &FileKind) -> Result<Vec<RawUsage>, &'static str> {
    let Some(message) = &line.message else {
        return Ok(Vec::new());
    };
    let Some(usage) = &message.usage else {
        return Ok(Vec::new());
    };
    if message.model.as_deref() == Some(SYNTHETIC_MODEL) {
        return Ok(Vec::new());
    }
    let request = line
        .request_id
        .as_deref()
        .or(message.id.as_deref())
        .ok_or("missing-request-id")?;
    let occurred_at = line
        .timestamp
        .as_deref()
        .and_then(utc_millis)
        .ok_or("invalid-timestamp")?;

    let (tokens, reasoning_consistent) = canonical_tokens(usage);
    let completed = message.stop_reason.is_some();
    let is_subagent = matches!(file, FileKind::Subagent { .. }) || line.is_sidechain == Some(true);
    let agent = line.agent_id.clone().or_else(|| match file {
        FileKind::Subagent { agent } => Some(agent.clone()),
        FileKind::Main => None,
    });
    let (session_key, parent_session_key) =
        session_keys(line.session_id.as_deref(), is_subagent, agent.as_deref());

    let request = RawUsage {
        natural_key: format!("anthropic:{request}"),
        precedence: precedence(completed, &tokens),
        occurred_at,
        model: message.model.clone(),
        provider: Some("anthropic".to_owned()),
        gateway: None,
        tokens,
        requests: Some(1),
        reported_cost: None,
        interface: interface(line.entrypoint.as_deref()),
        service_tier: service_tier(usage),
        inference_geo_us: usage.inference_geo.as_deref() == Some("us"),
        web_searches: web_searches(usage),
        granularity: Granularity::Request,
        session_key,
        parent_session_key,
        is_subagent,
        // Set by the caller, which knows the log's folder.
        cwd: None,
        tool_version: line.version.clone(),
        accuracy: accuracy(completed, reasoning_consistent),
        tool_calls: blocks(line)
            .iter()
            .filter(|b| b.kind.as_deref() == Some("tool_use"))
            .filter_map(|b| {
                Some(ToolCall {
                    id: b.id.clone()?,
                    name: b.name.clone()?,
                })
            })
            .collect(),
    };
    Ok(with_inner_calls(request, usage))
}

/// Web searches the provider made for a request.
fn web_searches(usage: &Usage) -> Option<u32> {
    let searches = usage.server_tool_use.as_ref()?.web_search_requests?;
    u32::try_from(searches).ok()
}

/// A request, then a record for each model call inside it that its own counts leave out:
/// a summary of the conversation, on the same model, and advice from another model. They
/// have the request's key and their position, and count as no request of their own.
pub(crate) fn with_inner_calls(request: RawUsage, usage: &Usage) -> Vec<RawUsage> {
    let total = |tokens: &TokenCounts| i64::try_from(tokens.total().unwrap_or(0)).unwrap_or(0);
    let calls = usage.iterations.as_deref().unwrap_or_default();
    let inner: Vec<RawUsage> = calls
        .iter()
        .enumerate()
        .filter_map(|(position, call)| {
            let (model, service_tier) = match call.kind.as_deref()? {
                "compaction" => (request.model.clone(), request.service_tier),
                "advisor_message" => (call.model.clone(), ServiceTier::Standard),
                _ => return None,
            };
            let (tokens, reasoning_consistent) = canonical_tokens(call);
            let mut accuracy = request.accuracy;
            if !reasoning_consistent {
                accuracy.reasoning = Accuracy::Partial;
            }
            Some(RawUsage {
                natural_key: format!("{}:{position}", request.natural_key),
                precedence: request.precedence - total(&request.tokens) + total(&tokens),
                model,
                tokens,
                requests: Some(0),
                service_tier,
                web_searches: None,
                reported_cost: None,
                accuracy,
                tool_calls: Vec::new(),
                ..request.clone()
            })
        })
        .collect();
    std::iter::once(request).chain(inner).collect()
}

/// The usage in Claude Code's documented `api_request` OpenTelemetry event (ADR-038).
///
/// - The request id gives the same natural key as the log line of the same request, so
///   enabling both sources never counts a request twice.
/// - The event has no `stop_reason`, so its precedence is that of an incomplete line:
///   the completed log line, which also knows the project, always supersedes it.
/// - `cost_usd` is Claude Code's own estimate, not a charge, so it is not kept.
pub fn telemetry_usage(record: &TelemetryRecord) -> Option<RawUsage> {
    if record.text("event.name") != Some("api_request") {
        return None;
    }
    let request = record.text("request_id")?;
    let occurred_at = record
        .text("event.timestamp")
        .and_then(utc_millis)
        .or(record.time)?;
    let usage = Usage {
        input_tokens: record.count("input_tokens"),
        output_tokens: record.count("output_tokens"),
        cache_creation_input_tokens: record.count("cache_creation_tokens"),
        cache_read_input_tokens: record.count("cache_read_tokens"),
        cache_creation: match (
            record.count("cache_creation_5m_tokens"),
            record.count("cache_creation_1h_tokens"),
        ) {
            (None, None) => None,
            (short, long) => Some(CacheCreation {
                ephemeral_5m_input_tokens: short,
                ephemeral_1h_input_tokens: long,
            }),
        },
        speed: record.text("speed").map(str::to_owned),
        ..Usage::default()
    };
    let (tokens, reasoning_consistent) = canonical_tokens(&usage);
    let agent = record.text("agent_id");
    let is_subagent = agent.is_some();
    let (session_key, parent_session_key) =
        session_keys(record.text("session.id"), is_subagent, agent);
    Some(RawUsage {
        natural_key: format!("anthropic:{request}"),
        precedence: precedence(false, &tokens),
        occurred_at,
        model: record.text("model").map(str::to_owned),
        provider: Some("anthropic".to_owned()),
        gateway: None,
        tokens,
        requests: Some(1),
        reported_cost: None,
        interface: interface(record.text("app.entrypoint")),
        service_tier: service_tier(&usage),
        inference_geo_us: false,
        web_searches: None,
        granularity: Granularity::Request,
        session_key,
        parent_session_key,
        is_subagent,
        cwd: None,
        tool_version: record.service_version.clone(),
        // Sent once the request is over, so its counts are final.
        accuracy: accuracy(true, reasoning_consistent),
        tool_calls: Vec::new(),
    })
}

/// Session keys: a subagent with a known id is its own session under the main one.
fn session_keys(
    session: Option<&str>,
    is_subagent: bool,
    agent: Option<&str>,
) -> (Option<String>, Option<String>) {
    match (session, is_subagent, agent) {
        (Some(s), true, Some(agent)) => (
            Some(format!("claude-code:{s}:{agent}")),
            Some(format!("claude-code:{s}")),
        ),
        (session, _, _) => (session.map(|s| format!("claude-code:{s}")), None),
    }
}

/// Token counts come straight from the API; cost is always derived from published
/// prices.
///
/// Recent versions never log the final usage of a turn that ends in a tool call: its
/// lines hold the counts from the start of the response, whose output is a placeholder.
/// Such a request is Partial, since its real output is higher.
const fn accuracy(completed: bool, reasoning_consistent: bool) -> AccuracyMap {
    AccuracyMap {
        tokens: if completed {
            Accuracy::Exact
        } else {
            Accuracy::Partial
        },
        cache: Accuracy::Exact,
        reasoning: if completed && reasoning_consistent {
            Accuracy::Exact
        } else {
            Accuracy::Partial
        },
        requests: Accuracy::Exact,
        cost: Accuracy::Estimated,
    }
}

/// Canonical tokens, and whether the reported reasoning was consistent with output.
fn canonical_tokens(usage: &Usage) -> (TokenCounts, bool) {
    let output = usage.output_tokens;
    let thinking = usage
        .output_tokens_details
        .as_ref()
        .and_then(|d| d.thinking_tokens);
    let reasoning = match (thinking, output) {
        (Some(t), Some(o)) if t <= o => Some(t),
        _ => None,
    };
    let split = usage.cache_creation.as_ref().map(|c| {
        (
            c.ephemeral_5m_input_tokens.unwrap_or(0),
            c.ephemeral_1h_input_tokens.unwrap_or(0),
        )
    });
    let (short, long, unspecified) = match (usage.cache_creation_input_tokens, split) {
        (Some(total), Some((s, l))) if s.checked_add(l) == Some(total) => (Some(s), Some(l), None),
        (Some(total), _) => (None, None, Some(total)),
        (None, Some((s, l))) => (Some(s), Some(l), None),
        (None, None) => (None, None, None),
    };
    let tokens = TokenCounts {
        input_uncached: usage.input_tokens,
        cache_read: usage.cache_read_input_tokens,
        cache_write_short: short,
        cache_write_long: long,
        cache_write_unspecified: unspecified,
        output_total: output,
        reasoning,
        tool_tokens: None,
    };
    (tokens, thinking.is_none() || reasoning.is_some())
}

/// What an Anthropic Messages API `usage` block says of its request.
pub(crate) struct ApiUsage {
    pub tokens: TokenCounts,
    pub service_tier: ServiceTier,
    pub reasoning_consistent: bool,
    pub web_searches: Option<u32>,
    /// The block itself, for [`with_inner_calls`].
    pub block: Usage,
}

/// Reads a `usage` block relayed by the capture proxy (ADR-039). It is the block Claude
/// Code logs, so the same rules apply.
pub(crate) fn api_usage(usage: &serde_json::Value) -> Option<ApiUsage> {
    let block = Usage::deserialize(usage).ok()?;
    let (tokens, reasoning_consistent) = canonical_tokens(&block);
    Some(ApiUsage {
        tokens,
        service_tier: service_tier(&block),
        reasoning_consistent,
        web_searches: web_searches(&block),
        block,
    })
}

fn precedence(completed: bool, tokens: &TokenCounts) -> i64 {
    let total = i64::try_from(tokens.total().unwrap_or(0)).unwrap_or(i64::MAX);
    (if completed { STOP_BIT } else { 0 }) | total.min(STOP_BIT - 1)
}

/// The interface, from Claude Code's `entrypoint`. Unknown values count as CLI.
fn interface(entrypoint: Option<&str>) -> Interface {
    match entrypoint {
        Some("claude-desktop") => Interface::Desktop,
        Some(e)
            if e.split('-')
                .any(|part| matches!(part, "vscode" | "jetbrains" | "ide")) =>
        {
            Interface::Ide
        }
        Some(e) if e.starts_with("sdk") => Interface::Api,
        _ => Interface::Cli,
    }
}

fn service_tier(usage: &Usage) -> ServiceTier {
    if usage.speed.as_deref() == Some("fast") {
        return ServiceTier::Fast;
    }
    match usage.service_tier.as_deref() {
        Some("batch") => ServiceTier::Batch,
        Some("priority") => ServiceTier::Priority,
        Some("flex") => ServiceTier::Flex,
        _ => ServiceTier::Standard,
    }
}
