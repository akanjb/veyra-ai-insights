//! Turns one session's events into usage records.
//!
//! Copilot CLI writes no per-request usage. When a session ends it writes a summary of
//! tokens and requests per model (`session.shutdown`), so each record covers one run of
//! the session for one model. How summaries add up changed in version 1.0.66:
//! - before 1.0.66, each summary covers only its own run, so every summary counts;
//! - from 1.0.66, each summary covers the whole session so far, so a run is the
//!   difference from the previous summary. A summary whose totals went down started
//!   over (a session resumed by an older version), and counts in full.
//!
//! A run that crashed wrote no summary, and its usage is not recorded.

use std::collections::BTreeMap;

use veyra_domain::accuracy::{Accuracy, AccuracyMap};
use veyra_domain::event::{Granularity, ServiceTier};
use veyra_domain::identity::Interface;
use veyra_domain::source::RawUsage;
use veyra_domain::time::UtcMillis;
use veyra_domain::tokens::TokenCounts;
use veyra_domain::tooling::{ToolCall, ToolOutcome};

use super::record::{Data, Event, ModelMetrics, Usage};
use crate::shared::utc_millis;

/// The version from which shutdown summaries are cumulative.
const CUMULATIVE_FROM: (u64, u64, u64) = (1, 0, 66);

/// The service between the user and the model vendors.
const GATEWAY: &str = "github-copilot";

type Summary = BTreeMap<String, ModelMetrics>;

/// Accumulates one session file.
#[derive(Debug, Default)]
pub struct Session {
    id: Option<String>,
    /// The Copilot version of the current run, as written and as numbers.
    version_text: Option<String>,
    version: Option<(u64, u64, u64)>,
    cwd: Option<String>,
    /// What the summaries so far add up to, which the next cumulative one includes.
    previous: Summary,
    /// Tool calls since the previous summary, with the model that made each if known.
    pending_calls: Vec<(Option<String>, ToolCall)>,
    pub usage: Vec<RawUsage>,
    pub outcomes: Vec<ToolOutcome>,
}

impl Session {
    pub fn new(fallback_id: Option<String>) -> Self {
        Self {
            id: fallback_id,
            ..Self::default()
        }
    }

    pub fn event(&mut self, event: Event) {
        let Event {
            id,
            timestamp,
            kind,
            data,
        } = event;
        match kind.as_str() {
            "session.start" => {
                self.id = data.session_id.clone().or(self.id.take());
                self.run_by(&data);
                self.context(&data);
            }
            "session.resume" => {
                self.run_by(&data);
                self.context(&data);
            }
            "session.context_changed" if data.pending_git_context != Some(true) => {
                self.context(&data);
            }
            "tool.execution_start" => {
                if let (Some(id), Some(name)) = (data.tool_call_id, data.tool_name) {
                    self.pending_calls.push((data.model, ToolCall { id, name }));
                }
            }
            "tool.execution_complete" => {
                if let (Some(id), Some(success)) = (data.tool_call_id, data.success) {
                    self.outcomes.push(ToolOutcome {
                        tool_call_id: id,
                        is_error: !success,
                    });
                }
            }
            "session.shutdown" => {
                let at = timestamp.as_deref().and_then(utc_millis);
                if let (Some(event_id), Some(at), Some(summary)) = (id, at, data.model_metrics) {
                    self.shutdown(&event_id, at, summary);
                }
            }
            _ => {}
        }
    }

    /// A session can be resumed by another version than the one that started it.
    fn run_by(&mut self, data: &Data) {
        if let Some(text) = &data.copilot_version {
            self.version = Some(version(text));
            self.version_text = Some(text.clone());
        }
    }

    /// The project is where the session started, so the first directory reported is kept.
    fn context(&mut self, data: &Data) {
        if self.cwd.is_none() {
            self.cwd = data.context.as_ref().and_then(|c| c.cwd.clone());
        }
    }

    /// Records each model's usage in the run that ended with this summary.
    fn shutdown(&mut self, event_id: &str, at: UtcMillis, summary: Summary) {
        let Some(session) = self.id.clone() else {
            return;
        };
        let cumulative = self.version.is_none_or(|v| v >= CUMULATIVE_FROM);
        let previous = std::mem::take(&mut self.previous);
        let starts_over = summary.iter().any(|(model, now)| {
            previous
                .get(model)
                .is_some_and(|before| decreased(now, before))
        }) || previous.keys().any(|model| !summary.contains_key(model));
        let first_run = self.usage.len();
        for (model, now) in &summary {
            let run = match previous.get(model) {
                Some(before) if cumulative && !starts_over => difference(now, before),
                _ => *now,
            };
            if run == ModelMetrics::default() {
                continue;
            }
            let raw = self.raw(&session, event_id, at, model, run);
            self.usage.push(raw);
        }
        self.attach_calls(first_run);
        self.previous = if cumulative {
            summary
        } else {
            joined(previous, &summary)
        };
    }

    /// Gives each pending tool call to the record of the model that made it, among those of
    /// the run that start at `first_run`; to the first one when that model is not known or
    /// has none. Without usage in this run, the calls stay for the next.
    fn attach_calls(&mut self, first_run: usize) {
        let Some(run) = self.usage.get_mut(first_run..).filter(|r| !r.is_empty()) else {
            return;
        };
        for (model, call) in self.pending_calls.drain(..) {
            let by_model = run
                .iter()
                .position(|raw| model.is_some() && raw.model == model);
            run[by_model.unwrap_or(0)].tool_calls.push(call);
        }
    }

    fn raw(
        &self,
        session: &str,
        event_id: &str,
        at: UtcMillis,
        model: &str,
        run: ModelMetrics,
    ) -> RawUsage {
        RawUsage {
            natural_key: format!("copilot:{session}:{event_id}:{model}"),
            precedence: 0,
            occurred_at: at,
            model: Some(model.to_owned()),
            provider: None,
            gateway: Some(GATEWAY.to_owned()),
            tokens: canonical(run.usage),
            requests: u32::try_from(run.requests.count).ok(),
            reported_cost: None,
            interface: Interface::Cli,
            service_tier: ServiceTier::Standard,
            inference_geo_us: false,
            web_searches: None,
            // A total over a run, not one request.
            granularity: Granularity::Bucket,
            session_key: Some(format!("copilot:{session}")),
            parent_session_key: None,
            is_subagent: false,
            cwd: self.cwd.clone(),
            tool_version: self.version_text.clone(),
            accuracy: AccuracyMap {
                tokens: Accuracy::ProviderReported,
                // Whether the input count includes cache writes is not documented.
                cache: Accuracy::Partial,
                reasoning: Accuracy::ProviderReported,
                requests: Accuracy::ProviderReported,
                // Copilot bills premium requests; tokens are priced at API rates.
                cost: Accuracy::Estimated,
            },
            tool_calls: Vec::new(),
        }
    }
}

/// A version string such as `1.0.66` as comparable numbers; unknown parts are zero.
fn version(text: &str) -> (u64, u64, u64) {
    let mut parts = text
        .split(['.', '-'])
        .map(|p| p.parse::<u64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

/// Two summaries of separate runs as one.
fn joined(mut earlier: Summary, later: &Summary) -> Summary {
    for (model, run) in later {
        let sum = earlier.entry(model.clone()).or_default();
        let (s, r) = (&mut sum.usage, &run.usage);
        for (total, added) in [
            (&mut sum.requests.count, run.requests.count),
            (&mut s.input_tokens, r.input_tokens),
            (&mut s.output_tokens, r.output_tokens),
            (&mut s.cache_read_tokens, r.cache_read_tokens),
            (&mut s.cache_write_tokens, r.cache_write_tokens),
            (&mut s.reasoning_tokens, r.reasoning_tokens),
        ] {
            *total = total.saturating_add(added);
        }
    }
    earlier
}

fn decreased(now: &ModelMetrics, before: &ModelMetrics) -> bool {
    let (n, b) = (&now.usage, &before.usage);
    now.requests.count < before.requests.count
        || n.input_tokens < b.input_tokens
        || n.output_tokens < b.output_tokens
        || n.cache_read_tokens < b.cache_read_tokens
        || n.cache_write_tokens < b.cache_write_tokens
        || n.reasoning_tokens < b.reasoning_tokens
}

/// `now - before`; callers ensure no field decreased.
fn difference(now: &ModelMetrics, before: &ModelMetrics) -> ModelMetrics {
    let (n, b) = (&now.usage, &before.usage);
    let mut run = *now;
    run.requests.count = now.requests.count - before.requests.count;
    run.usage = Usage {
        input_tokens: n.input_tokens - b.input_tokens,
        output_tokens: n.output_tokens - b.output_tokens,
        cache_read_tokens: n.cache_read_tokens - b.cache_read_tokens,
        cache_write_tokens: n.cache_write_tokens - b.cache_write_tokens,
        reasoning_tokens: n.reasoning_tokens - b.reasoning_tokens,
    };
    run
}

/// Canonical tokens: the cached tokens are taken out of Copilot's input count.
fn canonical(usage: Usage) -> TokenCounts {
    let cached = usage.cache_read_tokens.min(usage.input_tokens);
    let written = usage.cache_write_tokens.min(usage.input_tokens - cached);
    TokenCounts {
        input_uncached: Some(usage.input_tokens - cached - written),
        cache_read: Some(cached),
        cache_write_unspecified: Some(written),
        output_total: Some(usage.output_tokens),
        reasoning: Some(usage.reasoning_tokens.min(usage.output_tokens)),
        ..TokenCounts::default()
    }
}
