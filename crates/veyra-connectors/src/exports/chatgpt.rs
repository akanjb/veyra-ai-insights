//! The ChatGPT data export (Settings → Data controls → Export data).
//!
//! The archive's `conversations.json` lists every conversation as a tree of messages
//! (`mapping`), each with its author's role, creation time and, for replies, the model
//! that wrote it. A model turn is a chain of assistant messages, such as its thoughts, a
//! recap of them and the answer. Every turn becomes one Estimated record:
//! - output: the text of its messages, of which thoughts and recaps are reasoning;
//! - input: the text of every message above it in the tree, which is what the model
//!   was sent, capped at [`MAX_CONTEXT`] because ChatGPT trims long conversations.
//!
//! Text is read only to be measured, one conversation at a time, and is never kept.
//! Images and files count nothing, so long multimodal chats are underestimated.

use std::collections::HashMap;

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;
use serde_json::value::RawValue;
use veyra_domain::accuracy::{Accuracy, AccuracyMap};
use veyra_domain::event::{Granularity, ServiceTier};
use veyra_domain::identity::Interface;
use veyra_domain::import::{ExportImporter, ImportCounts, ImportError, ReadSeek};
use veyra_domain::source::{ConnectorDescriptor, RawUsage};
use veyra_domain::time::UtcMillis;
use veyra_domain::tokens::TokenCounts;

use super::archive::{each_document, each_element};
use super::{descriptor, estimate};

/// Largest context counted for one reply.
pub const MAX_CONTEXT: u64 = 128_000;

/// Content fields that name things rather than hold text.
const NOT_TEXT: [&str; 3] = ["content_type", "asset_pointer", "language"];

#[derive(Deserialize)]
struct Conversation<'a> {
    id: Option<String>,
    #[serde(rename = "conversation_id")]
    alt_id: Option<String>,
    create_time: Option<f64>,
    default_model_slug: Option<String>,
    /// Read one by one, so a node of an unknown shape does not lose the others.
    #[serde(borrow)]
    mapping: HashMap<String, &'a RawValue>,
}

/// What tells this export apart from others with the same file name.
#[derive(Deserialize)]
struct Shape {
    #[serde(rename = "mapping")]
    _mapping: IgnoredAny,
}

#[derive(Default, Deserialize)]
struct Node {
    parent: Option<String>,
    message: Option<Message>,
}

/// The place of a node whose message cannot be read.
#[derive(Deserialize)]
struct Place {
    parent: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    author: Option<Author>,
    create_time: Option<f64>,
    content: Option<Value>,
    metadata: Option<Metadata>,
}

#[derive(Deserialize)]
struct Author {
    role: Option<String>,
}

#[derive(Deserialize)]
struct Metadata {
    model_slug: Option<String>,
}

/// The messages of a conversation by node id.
type Nodes = HashMap<String, Node>;

impl Node {
    fn read(raw: &RawValue) -> Self {
        serde_json::from_str(raw.get()).unwrap_or_else(|_| Self {
            parent: serde_json::from_str::<Place>(raw.get())
                .ok()
                .and_then(|place| place.parent),
            message: None,
        })
    }

    /// The message, when the model wrote it.
    fn reply(&self) -> Option<&Message> {
        self.message.as_ref().filter(|message| {
            let role = message.author.as_ref().and_then(|a| a.role.as_deref());
            role == Some("assistant")
        })
    }
}

/// Reads ChatGPT data exports.
#[derive(Debug, Clone)]
pub struct ChatGpt {
    descriptor: ConnectorDescriptor,
}

impl ChatGpt {
    #[must_use]
    pub fn new() -> Self {
        Self {
            descriptor: descriptor("chatgpt", "ChatGPT"),
        }
    }
}

impl Default for ChatGpt {
    fn default() -> Self {
        Self::new()
    }
}

impl ExportImporter for ChatGpt {
    fn descriptor(&self) -> &ConnectorDescriptor {
        &self.descriptor
    }

    fn import(
        &self,
        file: &mut dyn ReadSeek,
        emit: &mut dyn FnMut(RawUsage) -> Result<(), ImportError>,
    ) -> Result<Option<ImportCounts>, ImportError> {
        let mut counts = ImportCounts::default();
        let mut recognized = false;
        let found = each_document(file, is_conversations, &mut |reader| {
            each_element(reader, &mut |element| {
                recognized |= serde_json::from_str::<Shape>(element.get()).is_ok();
                conversation(element, &mut counts, emit)
            })
        });
        match found {
            Ok(true) if recognized => Ok(Some(counts)),
            Ok(_) | Err(ImportError::NotRecognized) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// `conversations.json`, or one of its numbered parts in large exports.
fn is_conversations(name: &str) -> bool {
    name.starts_with("conversations")
        && std::path::Path::new(name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
}

fn conversation(
    element: &RawValue,
    counts: &mut ImportCounts,
    emit: &mut dyn FnMut(RawUsage) -> Result<(), ImportError>,
) -> Result<(), ImportError> {
    let parsed = serde_json::from_str::<Conversation<'_>>(element.get());
    let Some((id, conversation)) = parsed
        .ok()
        .and_then(|c| Some((c.id.clone().or_else(|| c.alt_id.clone())?, c)))
    else {
        counts.skipped += 1;
        return Ok(());
    };
    counts.conversations += 1;
    for usage in replies(&id, &conversation) {
        counts.replies += 1;
        emit(usage)?;
    }
    Ok(())
}

/// The messages of one model turn, summed up.
#[derive(Default)]
struct Turn {
    output: u64,
    reasoning: u64,
    model: Option<String>,
}

/// One record per model turn, in time order.
fn replies(id: &str, conversation: &Conversation<'_>) -> Vec<RawUsage> {
    let nodes: Nodes = conversation
        .mapping
        .iter()
        .map(|(key, raw)| (key.clone(), Node::read(raw)))
        .collect();
    let own: HashMap<&str, u64> = nodes
        .iter()
        .map(|(key, node)| {
            let content = node.message.as_ref().and_then(|m| m.content.as_ref());
            (key.as_str(), content.map_or(0, text_tokens))
        })
        .collect();
    let mut turns: HashMap<&str, Turn> = HashMap::new();
    for (key, node) in &nodes {
        let Some(message) = node.reply() else {
            continue;
        };
        let turn = turns.entry(first_of_turn(&nodes, key)).or_default();
        let tokens = own.get(key.as_str()).copied().unwrap_or(0);
        turn.output += tokens;
        if is_reasoning(message) {
            turn.reasoning += tokens;
        }
        let model = message.metadata.as_ref().and_then(|m| m.model_slug.clone());
        // The same for all of them. The order only makes damaged exports read alike.
        turn.model = turn.model.take().max(model);
    }
    let mut above = HashMap::new();
    let mut out: Vec<RawUsage> = turns
        .into_iter()
        .filter(|(_, turn)| turn.output > 0)
        .filter_map(|(key, mut turn)| {
            let first = nodes.get(key)?;
            let message = first.reply()?;
            let at = message.create_time.or(conversation.create_time)?;
            let input = context(&nodes, &own, &mut above, first.parent.as_deref());
            turn.model = turn
                .model
                .or_else(|| conversation.default_model_slug.clone());
            let message = message.id.as_deref().unwrap_or(key);
            Some(record(id, message, at, input, turn))
        })
        .collect();
    out.sort_by_key(|u| (u.occurred_at, u.natural_key.clone()));
    out
}

/// The node of the first message of the model turn that `key` is part of: the topmost of
/// the replies directly above it. Takes no more steps than there are nodes, for damaged
/// exports with a loop.
fn first_of_turn<'a>(nodes: &'a Nodes, key: &'a str) -> &'a str {
    let mut first = key;
    for _ in 0..nodes.len() {
        let parent = nodes.get(first).and_then(|node| node.parent.as_deref());
        match parent.filter(|p| nodes.get(*p).is_some_and(|node| node.reply().is_some())) {
            Some(parent) => first = parent,
            None => break,
        }
    }
    first
}

/// Whether a message holds the model's thoughts or a recap of them.
fn is_reasoning(message: &Message) -> bool {
    let kind = message
        .content
        .as_ref()
        .and_then(|c| c.get("content_type"))
        .and_then(Value::as_str);
    matches!(kind, Some("thoughts" | "reasoning_recap"))
}

/// Estimated tokens of every text field in a message's content.
fn text_tokens(content: &Value) -> u64 {
    match content {
        Value::String(text) => estimate::tokens(text),
        Value::Array(items) => items.iter().map(text_tokens).sum(),
        Value::Object(fields) => fields
            .iter()
            .filter(|(name, _)| !NOT_TEXT.contains(&name.as_str()))
            .map(|(_, value)| text_tokens(value))
            .sum(),
        Value::Null | Value::Bool(_) | Value::Number(_) => 0,
    }
}

/// Tokens of `node` and every message above it, remembered per node. Walks up without
/// recursion, and stops at a missing parent or after more steps than there are nodes,
/// which only a damaged export with a loop can need.
fn context<'a>(
    nodes: &'a Nodes,
    own: &HashMap<&'a str, u64>,
    above: &mut HashMap<&'a str, u64>,
    node: Option<&'a str>,
) -> u64 {
    let mut path = Vec::new();
    let mut base = 0;
    let mut next = node;
    while let Some(key) = next {
        if let Some(&known) = above.get(key) {
            base = known;
            break;
        }
        if path.len() > nodes.len() {
            break;
        }
        path.push(key);
        next = nodes.get(key).and_then(|n| n.parent.as_deref());
    }
    for key in path.into_iter().rev() {
        base += own.get(key).copied().unwrap_or(0);
        above.insert(key, base);
    }
    base.min(MAX_CONTEXT)
}

fn record(conversation: &str, message: &str, at: f64, input: u64, turn: Turn) -> RawUsage {
    let tokens = TokenCounts {
        input_uncached: Some(input),
        output_total: Some(turn.output),
        reasoning: Some(turn.reasoning),
        ..TokenCounts::default()
    };
    RawUsage {
        natural_key: format!("chatgpt:{conversation}:{message}"),
        precedence: i64::try_from(input + turn.output).unwrap_or(i64::MAX),
        occurred_at: seconds(at),
        model: turn.model,
        provider: Some("openai".to_owned()),
        gateway: None,
        tokens,
        requests: Some(1),
        reported_cost: None,
        // The export does not say which client was used.
        interface: Interface::Browser,
        service_tier: ServiceTier::Standard,
        inference_geo_us: false,
        web_searches: None,
        granularity: Granularity::Request,
        session_key: Some(format!("chatgpt:{conversation}")),
        parent_session_key: None,
        is_subagent: false,
        cwd: None,
        tool_version: None,
        accuracy: AccuracyMap::uniform(Accuracy::Estimated),
        tool_calls: Vec::new(),
    }
}

/// Unix seconds with a fraction, as ChatGPT writes them.
#[allow(
    clippy::cast_possible_truncation,
    reason = "clamped to a range far inside i64"
)]
fn seconds(at: f64) -> UtcMillis {
    let millis = (at * 1000.0).round();
    UtcMillis(if millis.is_finite() {
        millis.clamp(0.0, 1e15) as i64
    } else {
        0
    })
}
