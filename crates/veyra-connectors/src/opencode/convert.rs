//! Turns the rows of the OpenCode queries into usage records.
//!
//! OpenCode counts input without cache reads and writes. Version 1.4 and later, and the
//! 2.0 tables, count reasoning apart from output; earlier 1.x versions count it within
//! output. Versions before 1.0.100 recorded the raw provider values, whose cache
//! semantics vary by provider, so their tokens are marked partial.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Number;
use veyra_domain::accuracy::{Accuracy, AccuracyMap};
use veyra_domain::event::{Granularity, ServiceTier};
use veyra_domain::identity::Interface;
use veyra_domain::source::RawUsage;
use veyra_domain::time::UtcMillis;
use veyra_domain::tokens::TokenCounts;
use veyra_domain::tooling::{ToolCall, ToolOutcome};

use crate::shared::BestByKey;

/// Providers that route requests to model vendors; the vendor comes from the model.
const GATEWAYS: [&str; 3] = ["github-copilot", "openrouter", "opencode"];

/// The part of a record's precedence that says its reply is complete. Above it is the
/// schema, so the newer copy of an imported message wins; below it the total tokens, so a
/// later look at an unfinished reply does.
const COMPLETED: i64 = 1 << 52;

/// One query row; `kind` says which.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Row {
    pub kind: String,
    // Usage rows.
    pub schema: u8,
    pub id: Option<String>,
    pub session: Option<String>,
    pub parent: Option<String>,
    pub directory: Option<String>,
    pub version: Option<String>,
    /// When the message was started, which stays the same while it is being written.
    pub at: Option<i64>,
    /// 1 once the reply is complete.
    pub completed: u8,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub input: Option<Number>,
    pub output: Option<Number>,
    pub reasoning: Option<Number>,
    pub cache_read: Option<Number>,
    pub cache_write: Option<Number>,
    // Tool rows.
    pub message: Option<String>,
    pub call: Option<String>,
    pub name: Option<String>,
    pub status: Option<String>,
}

/// Accumulates the rows of one database.
#[derive(Debug, Default)]
pub struct Rows {
    usage: Vec<RawUsage>,
    /// Tool calls by the key of their message.
    calls: HashMap<String, Vec<ToolCall>>,
    pub outcomes: Vec<ToolOutcome>,
}

impl Rows {
    /// Adds a row; `false` when it is not usable.
    pub fn add(&mut self, row: Row) -> bool {
        match row.kind.as_str() {
            "usage" => {
                let Some(usage) = usage(row) else {
                    return false;
                };
                // A reply is stored with zero tokens before it is complete.
                if usage.precedence & COMPLETED != 0 || usage.tokens.total() != Some(0) {
                    self.usage.push(usage);
                }
                true
            }
            "tool" => self.tool(row),
            _ => false,
        }
    }

    fn tool(&mut self, row: Row) -> bool {
        let (Some(message), Some(call), Some(name)) = (row.message, row.call, row.name) else {
            return false;
        };
        // Some models number their calls anew in every session (`functions.bash:0`).
        let id = format!("{}:{call}", natural_key(&message));
        match row.status.as_deref() {
            Some("completed") => self.outcomes.push(ToolOutcome {
                tool_call_id: id.clone(),
                is_error: false,
            }),
            Some("error") => self.outcomes.push(ToolOutcome {
                tool_call_id: id.clone(),
                is_error: true,
            }),
            _ => {}
        }
        let calls = self.calls.entry(natural_key(&message)).or_default();
        if !calls.iter().any(|c| c.id == id) {
            calls.push(ToolCall { id, name });
        }
        true
    }

    /// One usage record per message (the newer copy of an imported message), with its
    /// tool calls attached.
    pub fn into_usage(self) -> Vec<RawUsage> {
        let mut best = BestByKey::default();
        for mut usage in self.usage {
            usage.tool_calls = self
                .calls
                .get(&usage.natural_key)
                .cloned()
                .unwrap_or_default();
            best.add(usage);
        }
        best.into_records()
    }
}

/// What identifies a message's usage in the store.
fn natural_key(message: &str) -> String {
    format!("opencode:{message}")
}

/// A version string such as `1.3.17` as comparable numbers; unknown parts are zero.
fn version(text: Option<&str>) -> (u64, u64, u64) {
    let mut parts = text
        .unwrap_or("")
        .split(['.', '-'])
        .map(|p| p.parse::<u64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

/// A token count. One that is negative or fractional, which a provider's own arithmetic can
/// cause, is brought to the nearest possible count, and `whole` becomes `false`.
fn count(value: &Number, whole: &mut bool) -> u64 {
    value.as_u64().unwrap_or_else(|| {
        *whole = false;
        let rounded = value.as_f64().unwrap_or(0.0).round().max(0.0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "rounded and not negative; too large a value becomes the largest count"
        )]
        {
            rounded as u64
        }
    })
}

fn usage(row: Row) -> Option<RawUsage> {
    let id = row.id?;
    let session = row.session?;
    let created_by = version(row.version.as_deref());
    let mut whole = true;
    let mut count = |value: Option<Number>| value.map(|v| count(&v, &mut whole));
    let input = count(row.input);
    let output = count(row.output).unwrap_or(0);
    let reasoning = count(row.reasoning).unwrap_or(0);
    let cache_read = count(row.cache_read);
    let cache_write = count(row.cache_write);
    // The 2.0 tables and 1.4 or later count reasoning apart from output. The version is the
    // one that created the session, which a later one may have continued: more reasoning
    // than output can only be counted apart.
    let reasoning_apart = row.schema >= 2 || created_by >= (1, 4, 0) || reasoning > output;
    let raw_values = row.schema < 2 && created_by < (1, 0, 100);
    let completed = row.completed != 0;
    let measured = if raw_values || !completed || !whole {
        Accuracy::Partial
    } else {
        Accuracy::Exact
    };
    let tokens = TokenCounts {
        input_uncached: input,
        cache_read,
        cache_write_unspecified: cache_write,
        output_total: Some(if reasoning_apart {
            output.saturating_add(reasoning)
        } else {
            output
        }),
        reasoning: Some(if reasoning_apart {
            reasoning
        } else {
            reasoning.min(output)
        }),
        ..TokenCounts::default()
    };
    let gateway = row
        .provider
        .as_deref()
        .filter(|p| GATEWAYS.contains(p))
        .map(str::to_owned);
    Some(RawUsage {
        natural_key: natural_key(&id),
        precedence: (i64::from(row.schema) << 53)
            | if completed { COMPLETED } else { 0 }
            | i64::try_from(tokens.total().unwrap_or(0))
                .unwrap_or(i64::MAX)
                .min(COMPLETED - 1),
        occurred_at: UtcMillis(row.at?),
        model: row.model,
        provider: if gateway.is_some() {
            None
        } else {
            row.provider
        },
        gateway,
        tokens,
        requests: Some(1),
        reported_cost: None,
        interface: Interface::Cli,
        service_tier: ServiceTier::Standard,
        inference_geo_us: false,
        web_searches: None,
        granularity: Granularity::Request,
        session_key: Some(format!("opencode:{session}")),
        parent_session_key: row.parent.as_ref().map(|p| format!("opencode:{p}")),
        is_subagent: row.parent.is_some(),
        cwd: row.directory,
        tool_version: row.version,
        accuracy: AccuracyMap {
            tokens: measured,
            cache: measured,
            reasoning: if completed {
                Accuracy::Exact
            } else {
                Accuracy::Partial
            },
            requests: Accuracy::Exact,
            // Veyra prices tokens itself; OpenCode's own cost is an estimate too.
            cost: Accuracy::Estimated,
        },
        tool_calls: Vec::new(),
    })
}
