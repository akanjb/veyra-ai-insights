//! Turns the lines of one rollout file into usage records, in file order.
//!
//! Two sources of usage, never both for the same response:
//! - `token_usage_record` lines (newer versions): the exact usage of each model response,
//!   written before the running total that includes it.
//! - `token_count` running totals (older versions), until the first such record: usage is
//!   the increase between consecutive totals. A total that goes down (Codex overwrote it
//!   after compacting or exceeding the context window) starts a new baseline, and counts
//!   the response it was reported with.
//!
//! Forked threads copy their parent's lines first. Copied usage records carry the
//! parent's thread id and are skipped; for older files, totals before the fork's first
//! own turn are its baseline.
//!
//! A rollout is read as it grows, so what later lines depend on is kept between reads as
//! the serialised [`Rollout`]: thread details, model, folder, totals and the ids and names
//! of open tool calls. It never holds content.

use serde::{Deserialize, Serialize};
use veyra_domain::accuracy::{Accuracy, AccuracyMap};
use veyra_domain::event::{Granularity, ServiceTier};
use veyra_domain::identity::Interface;
use veyra_domain::source::RawUsage;
use veyra_domain::time::UtcMillis;
use veyra_domain::tokens::TokenCounts;
use veyra_domain::tooling::{ToolCall, ToolOutcome};

use super::record::{CallResult, CompletedItem, Event, ResponseItem, SessionMeta, TokenUsage};

/// Response item types that are tool calls, with the name used when the item has none.
const TOOL_CALLS: [(&str, &str); 4] = [
    ("function_call", ""),
    ("custom_tool_call", ""),
    ("local_shell_call", "local_shell"),
    ("web_search_call", "web_search"),
];

/// Accumulates one file's usage and tool outcomes.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Rollout {
    /// Whether the line that describes the thread was read.
    pub has_meta: bool,
    meta: SessionMeta,
    model: Option<String>,
    cwd: Option<String>,
    #[serde(skip)]
    usage: Vec<RawUsage>,
    /// Id and name of the tool calls made since the previous usage.
    pending_calls: Vec<(String, String)>,
    /// Whether this thread has exact records; from the first one on, only they count.
    exact: bool,
    last_total: Option<TokenUsage>,
    /// False in a forked file until its first own turn starts.
    counting: bool,
    #[serde(skip)]
    outcomes: Vec<ToolOutcome>,
    /// Outcomes (id, failed) of calls that are still pending: they can only be recorded
    /// once the usage their call belongs to is stored.
    early_outcomes: Vec<(String, bool)>,
}

impl Rollout {
    /// Continues from the text of [`into_parts`](Self::into_parts).
    pub fn resume(state: &str) -> serde_json::Result<Self> {
        let mut rollout: Self = serde_json::from_str(state)?;
        rollout.outcomes = std::mem::take(&mut rollout.early_outcomes)
            .into_iter()
            .map(|(tool_call_id, is_error)| ToolOutcome {
                tool_call_id,
                is_error,
            })
            .collect();
        Ok(rollout)
    }

    pub fn session_meta(&mut self, mut meta: SessionMeta) {
        self.has_meta = true;
        meta.source = meta.source.map(known_source);
        self.counting = meta.forked_from_id.is_none();
        self.cwd.clone_from(&meta.cwd);
        self.meta = meta;
    }

    pub fn turn_context(&mut self, model: Option<String>, cwd: Option<String>) {
        if model.is_some() {
            self.model = model;
        }
        // The project is where the session started; a turn can run in a sub-folder.
        if self.cwd.is_none() {
            self.cwd = cwd;
        }
    }

    pub fn response_item(&mut self, item: &ResponseItem) {
        let Some((_, fallback)) = TOOL_CALLS.iter().find(|(kind, _)| *kind == item.kind) else {
            return;
        };
        let (Some(id), Some(name)) = (
            item.call_id.clone(),
            item.name
                .clone()
                .or_else(|| (!fallback.is_empty()).then(|| (*fallback).to_owned())),
        ) else {
            return;
        };
        self.pending_calls.push((id, name));
    }

    /// An exact per-response record. Records copied from a parent thread are skipped.
    pub fn usage_record(
        &mut self,
        at: UtcMillis,
        thread: Option<&str>,
        response: Option<&str>,
        usage: TokenUsage,
    ) {
        if thread.is_some_and(|t| t != self.meta.id) {
            return;
        }
        let Some(response) = response else { return };
        let raw = self.raw(
            format!("codex:{response}"),
            at,
            usage,
            Some(1),
            Accuracy::Exact,
        );
        self.exact = true;
        self.push(raw);
    }

    pub fn event(&mut self, at: UtcMillis, event: Event) {
        match event {
            Event::TokenCount { info } => {
                if let Some(info) = info
                    && let Some(total) = info.total_token_usage
                {
                    self.running_total(at, total, info.last_token_usage);
                }
            }
            Event::TaskStarted {} | Event::TurnStarted {} => self.counting = true,
            Event::ItemCompleted { item } => self.outcomes.extend(item_outcome(item)),
            Event::McpToolCallEnd { call_id, result } => {
                if let Some(result) = result {
                    self.outcomes.push(ToolOutcome {
                        tool_call_id: call_id,
                        is_error: match result {
                            CallResult::Ok(reply) => reply.is_error == Some(true),
                            CallResult::Err(_) => true,
                        },
                    });
                }
            }
            Event::ExecCommandEnd { call_id, exit_code } => {
                if let Some(code) = exit_code {
                    self.outcomes.push(ToolOutcome {
                        tool_call_id: call_id,
                        is_error: code != 0,
                    });
                }
            }
            Event::PatchApplyEnd { call_id, success } => {
                if let Some(success) = success {
                    self.outcomes.push(ToolOutcome {
                        tool_call_id: call_id,
                        is_error: !success,
                    });
                }
            }
            Event::Other => {}
        }
    }

    /// The usage and outcomes found, and what the next lines need to be read.
    pub fn into_parts(mut self) -> (Vec<RawUsage>, Vec<ToolOutcome>, Option<String>) {
        let usage = std::mem::take(&mut self.usage);
        let (early, outcomes): (Vec<_>, Vec<_>) = std::mem::take(&mut self.outcomes)
            .into_iter()
            .partition(|outcome| {
                self.pending_calls
                    .iter()
                    .any(|(id, _)| *id == outcome.tool_call_id)
            });
        self.early_outcomes = early
            .into_iter()
            .map(|outcome| (outcome.tool_call_id, outcome.is_error))
            .collect();
        (usage, outcomes, serde_json::to_string(&self).ok())
    }

    /// Adds usage with the tool calls made since the previous one.
    fn push(&mut self, mut usage: RawUsage) {
        usage.tool_calls = std::mem::take(&mut self.pending_calls)
            .into_iter()
            .map(|(id, name)| ToolCall { id, name })
            .collect();
        self.usage.push(usage);
    }

    /// `last` is the usage of the latest response, as far as Codex knows it.
    fn running_total(&mut self, at: UtcMillis, total: TokenUsage, last: Option<TokenUsage>) {
        let previous = self.last_total.replace(total);
        let increase = match previous {
            None => Some(total),
            Some(previous) if previous == total => None,
            Some(previous) => difference(&total, &previous).or(last),
        };
        let Some(increase) = increase.filter(|_| self.counting && !self.exact) else {
            return;
        };
        // An overwritten total has no response behind it, only a context size.
        if increase.input_tokens == 0 && increase.output_tokens == 0 {
            return;
        }
        // The running total identifies the increase, whichever copy of the file
        // (live, archived or compressed) it is read from.
        let key = format!(
            "codex:{}:{}-{}-{}",
            self.meta.id, total.input_tokens, total.output_tokens, total.total_tokens
        );
        // One increase may span several responses (retries), so requests are partial.
        let raw = self.raw(key, at, increase, Some(1), Accuracy::Partial);
        self.push(raw);
    }

    fn raw(
        &self,
        natural_key: String,
        occurred_at: UtcMillis,
        usage: TokenUsage,
        requests: Option<u32>,
        request_accuracy: Accuracy,
    ) -> RawUsage {
        let is_subagent = self.meta.parent_thread_id.is_some()
            || self
                .meta
                .source
                .as_ref()
                .is_some_and(|s| s.get("subagent").is_some());
        RawUsage {
            natural_key,
            precedence: 0,
            occurred_at,
            model: self.model.clone(),
            provider: self.meta.model_provider.clone(),
            gateway: None,
            tokens: canonical(&usage),
            requests,
            reported_cost: None,
            interface: interface(&self.meta),
            service_tier: ServiceTier::Standard,
            inference_geo_us: false,
            web_searches: None,
            granularity: Granularity::Request,
            session_key: Some(format!("codex:{}", self.meta.id)),
            parent_session_key: self
                .meta
                .parent_thread_id
                .as_ref()
                .map(|p| format!("codex:{p}")),
            is_subagent,
            cwd: self.cwd.clone(),
            tool_version: self.meta.cli_version.clone(),
            accuracy: AccuracyMap {
                tokens: Accuracy::Exact,
                cache: Accuracy::Exact,
                reasoning: Accuracy::Exact,
                requests: request_accuracy,
                // Cost is always derived from tokens and published prices.
                cost: Accuracy::Estimated,
            },
            tool_calls: Vec::new(),
        }
    }
}

/// The part of a thread's source that is used: its name, or that it is a subagent. Details
/// of a subagent are left out, because the result is stored between reads.
fn known_source(source: serde_json::Value) -> serde_json::Value {
    match source {
        serde_json::Value::Object(details) if details.contains_key("subagent") => {
            serde_json::json!({ "subagent": true })
        }
        serde_json::Value::String(_) => source,
        _ => serde_json::Value::Null,
    }
}

/// `total - previous`, field by field; `None` when any field decreased (a reset).
fn difference(total: &TokenUsage, previous: &TokenUsage) -> Option<TokenUsage> {
    let fields = [
        (total.input_tokens, previous.input_tokens),
        (total.cached_input_tokens, previous.cached_input_tokens),
        (
            total.cache_write_input_tokens,
            previous.cache_write_input_tokens,
        ),
        (total.output_tokens, previous.output_tokens),
        (
            total.reasoning_output_tokens,
            previous.reasoning_output_tokens,
        ),
        (total.total_tokens, previous.total_tokens),
    ];
    if fields.iter().any(|(now, before)| now < before) {
        return None;
    }
    Some(TokenUsage {
        input_tokens: total.input_tokens.saturating_sub(previous.input_tokens),
        cached_input_tokens: total
            .cached_input_tokens
            .saturating_sub(previous.cached_input_tokens),
        cache_write_input_tokens: total
            .cache_write_input_tokens
            .saturating_sub(previous.cache_write_input_tokens),
        output_tokens: total.output_tokens.saturating_sub(previous.output_tokens),
        reasoning_output_tokens: total
            .reasoning_output_tokens
            .saturating_sub(previous.reasoning_output_tokens),
        total_tokens: total.total_tokens.saturating_sub(previous.total_tokens),
    })
}

/// Canonical tokens: cache reads and writes are separated out of the input count, and
/// reasoning stays a subset of output.
fn canonical(usage: &TokenUsage) -> TokenCounts {
    let count = |n: i64| u64::try_from(n.max(0)).ok();
    let input = usage.input_tokens.max(0);
    let cached = usage.cached_input_tokens.clamp(0, input);
    let written = usage.cache_write_input_tokens.clamp(0, input - cached);
    TokenCounts {
        input_uncached: count(input - cached - written),
        cache_read: count(cached),
        cache_write_unspecified: count(written),
        output_total: count(usage.output_tokens),
        reasoning: count(usage.reasoning_output_tokens.min(usage.output_tokens)),
        ..TokenCounts::default()
    }
}

/// The interface, from the client that wrote the file.
fn interface(meta: &SessionMeta) -> Interface {
    let originator = meta
        .originator
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    let source = meta.source.as_ref().and_then(|s| s.as_str()).unwrap_or("");
    if originator.contains("desktop") {
        Interface::Desktop
    } else if originator.contains("vscode") || source == "vscode" {
        Interface::Ide
    } else {
        Interface::Cli
    }
}

/// The outcome of a finished command or MCP tool call.
fn item_outcome(item: CompletedItem) -> Option<ToolOutcome> {
    if item.kind != "CommandExecution" && item.kind != "McpToolCall" {
        return None;
    }
    let is_error = match item.status.as_deref()? {
        "completed" => false,
        "failed" | "declined" => true,
        _ => return None,
    };
    Some(ToolOutcome {
        tool_call_id: item.id?,
        is_error,
    })
}
