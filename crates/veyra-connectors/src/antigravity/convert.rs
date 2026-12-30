//! Turns the rows of the Antigravity queries into usage records.
//!
//! Input is counted without cache reads and writes, and thinking is part of the output.

use std::collections::HashMap;

use serde::Deserialize;
use veyra_domain::accuracy::{Accuracy, AccuracyMap};
use veyra_domain::event::{Granularity, ServiceTier};
use veyra_domain::identity::Interface;
use veyra_domain::source::RawUsage;
use veyra_domain::time::UtcMillis;
use veyra_domain::tokens::TokenCounts;

use crate::shared::BestByKey;

/// The parts of a record's precedence, above its total tokens: a request with a time of its
/// own wins over one dated by its conversation, and then the original conversation over a
/// copy of it, which repeats the requests made before the copy.
const DATED: i64 = 1 << 54;
const ORIGINAL: i64 = 1 << 53;

/// Seconds between which a time is believable: 2025, the year Antigravity appeared, to 2100.
const SECONDS: std::ops::Range<i64> = 1_735_689_600..4_102_444_800;

/// The longest model name or response id.
const MAX_NAME_BYTES: usize = 200;

/// The name of the router that picks a model, which does not say which model replied.
const ROUTER: &str = "gemini-default";

/// How long a model thinks, as Antigravity adds it to a model id (`gemini-4-neon-xhigh`).
const EFFORTS: [&str; 7] = [
    "-minimal",
    "-low",
    "-medium",
    "-high",
    "-xhigh",
    "-max",
    "-thinking",
];

/// The model families whose display names can be without a number, such as `Gemini Helium`.
const FAMILIES: [&str; 3] = ["Gemini ", "Claude ", "Nano Banana "];

/// One query row; `kind` says which.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Row {
    kind: String,
    /// When the conversation began, the model replied or the request was made.
    seconds: Option<i64>,
    nanos: Option<i64>,
    // Conversation row.
    folder: Option<String>,
    parent: Option<String>,
    // Step and usage rows.
    response: Option<String>,
    /// The number of the request in its conversation.
    idx: Option<i64>,
    // Usage rows.
    input: Option<u64>,
    output: Option<u64>,
    cache_write: Option<u64>,
    cache_read: Option<u64>,
    thinking: Option<u64>,
    reply: Option<u64>,
    model: Option<String>,
    label: Option<String>,
}

impl Row {
    fn at(&self) -> Option<UtcMillis> {
        let seconds = self.seconds.filter(|s| SECONDS.contains(s))?;
        let nanos = self.nanos.filter(|n| (0..1_000_000_000).contains(n));
        Some(UtcMillis(seconds * 1_000 + nanos.unwrap_or(0) / 1_000_000))
    }

    /// Whether the conversation was started from another one.
    fn is_copy(&self) -> bool {
        self.parent.as_deref().is_some_and(|id| !id.is_empty())
    }

    fn response_id(&self) -> Option<&str> {
        self.response.as_deref().and_then(name)
    }

    /// The counts of a request. A count of zero is not stored, so a missing one is zero.
    fn tokens(&self) -> TokenCounts {
        let thinking = self.thinking.unwrap_or(0);
        let output = self
            .output
            .unwrap_or_else(|| thinking.saturating_add(self.reply.unwrap_or(0)));
        TokenCounts {
            input_uncached: Some(self.input.unwrap_or(0)),
            cache_read: Some(self.cache_read.unwrap_or(0)),
            cache_write_unspecified: Some(self.cache_write.unwrap_or(0)),
            output_total: Some(output),
            reasoning: Some(thinking.min(output)),
            ..TokenCounts::default()
        }
    }

    /// The model that replied. Its display name says so more reliably than its id, which
    /// is often an internal route (`gemini-pro-default`) that Google points to another
    /// model over time.
    fn model(&self) -> Option<String> {
        self.label.as_deref().and_then(model_of_label).or_else(|| {
            self.model
                .as_deref()
                .and_then(name)
                .filter(|model| !model.eq_ignore_ascii_case(ROUTER))
                .map(|model| without_effort(model).to_owned())
        })
    }
}

fn without_effort(model: &str) -> &str {
    EFFORTS
        .iter()
        .find_map(|effort| model.strip_suffix(effort))
        .unwrap_or(model)
}

/// A trimmed id or name; `None` when it is empty or cannot be one, such as a sentence.
fn name(text: &str) -> Option<&str> {
    let text = text.trim();
    let plain = !text.is_empty()
        && text.len() <= MAX_NAME_BYTES
        && text.bytes().all(|b| b.is_ascii_graphic());
    plain.then_some(text)
}

/// The model id in a display name: `Gemini 3.1 Pro (High)`, whose last part is how long the
/// model thinks, is `gemini-3.1-pro`. `None` for a text in another form, or with neither a
/// known family nor a number, so that a sentence is not taken for one.
fn model_of_label(label: &str) -> Option<String> {
    let label = label.trim();
    let model = match label.split_once('(') {
        Some((model, effort)) if effort.ends_with(')') => model.trim_end(),
        Some(_) => return None,
        None => label,
    };
    let words = model.split(' ').count();
    let plain = (2..=6).contains(&words)
        && (FAMILIES.iter().any(|family| model.starts_with(family))
            || model.bytes().any(|b| b.is_ascii_digit()))
        && model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" .-".contains(&b));
    let id = model.to_ascii_lowercase().replace(' ', "-");
    if plain {
        name(&id).map(str::to_owned)
    } else {
        None
    }
}

/// The path of a `file://` address, which is how Antigravity stores a folder.
fn folder_of(address: &str) -> Option<String> {
    let encoded = address.trim().strip_prefix("file://")?;
    let mut path = Vec::with_capacity(encoded.len());
    let mut rest = encoded.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        let escaped = (byte == b'%')
            .then(|| after.get(..2))
            .flatten()
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        path.push(escaped.unwrap_or(byte));
        rest = if escaped.is_some() {
            &after[2..]
        } else {
            after
        };
    }
    let path = String::from_utf8(path).ok()?;
    match path.strip_prefix('/') {
        // `/c:/work` is the Windows folder `c:/work`.
        Some(drive) if drive.as_bytes().get(1) == Some(&b':') => Some(drive.to_owned()),
        Some(_) => Some(path),
        // `server/share` is a folder of another computer.
        None if !path.is_empty() => Some(format!("//{path}")),
        None => None,
    }
}

/// Accumulates the rows of one conversation.
#[derive(Debug, Default)]
pub struct Rows {
    conversation: Row,
    /// When the model gave each response, by its id and by the number of its request.
    by_response: HashMap<String, UtcMillis>,
    by_index: HashMap<i64, UtcMillis>,
    /// Requests, each with the offset of its row.
    usage: Vec<(u64, Row)>,
}

impl Rows {
    /// Adds a row; `false` when it is not usable.
    pub fn add(&mut self, row: Row, offset: u64) -> bool {
        match row.kind.as_str() {
            "conversation" => self.conversation = row,
            "step" => {
                if let Some(at) = row.at() {
                    if let Some(id) = row.response_id() {
                        self.by_response.entry(id.to_owned()).or_insert(at);
                    }
                    if let Some(index) = row.idx {
                        self.by_index.entry(index).or_insert(at);
                    }
                }
            }
            "usage" => {
                // A request that failed is stored without counts.
                if row.tokens().total() != Some(0) {
                    self.usage.push((offset, row));
                }
            }
            _ => return false,
        }
        true
    }

    /// One usage record per response, and the offsets of the requests left out because
    /// nothing tells when they were made.
    pub fn into_usage(self, conversation: &str, interface: Interface) -> (Vec<RawUsage>, Vec<u64>) {
        let mut best = BestByKey::default();
        let mut undated = Vec::new();
        for (offset, row) in &self.usage {
            match self.record(row, conversation, interface) {
                Some(usage) => best.add(usage),
                None => undated.push(*offset),
            }
        }
        (best.into_records(), undated)
    }

    fn record(&self, row: &Row, conversation: &str, interface: Interface) -> Option<RawUsage> {
        let response = row.response_id();
        let own_time = row
            .at()
            .or_else(|| self.by_response.get(response?).copied())
            .or_else(|| self.by_index.get(&row.idx?).copied());
        let tokens = row.tokens();
        let model = row.model();
        Some(RawUsage {
            // A copy of a conversation repeats the response ids of the original.
            natural_key: match (response, row.idx) {
                (Some(id), _) => format!("antigravity:{id}"),
                (None, index) => format!("antigravity:{conversation}:{}", index?),
            },
            precedence: if own_time.is_some() { DATED } else { 0 }
                | if self.conversation.is_copy() {
                    0
                } else {
                    ORIGINAL
                }
                | i64::try_from(tokens.total().unwrap_or(0))
                    .unwrap_or(i64::MAX)
                    .min(ORIGINAL - 1),
            occurred_at: own_time.or_else(|| self.conversation.at())?,
            // For models the registry does not know; Antigravity offers other vendors' too.
            provider: model
                .as_deref()
                .filter(|m| m.starts_with("gemini"))
                .map(|_| "google".to_owned()),
            model,
            gateway: None,
            tokens,
            requests: Some(1),
            reported_cost: None,
            interface,
            service_tier: ServiceTier::Standard,
            inference_geo_us: false,
            web_searches: None,
            granularity: Granularity::Request,
            session_key: Some(format!("antigravity:{conversation}")),
            parent_session_key: None,
            is_subagent: false,
            cwd: self.conversation.folder.as_deref().and_then(folder_of),
            tool_version: None,
            // Exact once the fields are checked against real conversations.
            accuracy: AccuracyMap {
                cost: Accuracy::Estimated,
                ..AccuracyMap::uniform(Accuracy::Partial)
            },
            tool_calls: Vec::new(),
        })
    }
}
