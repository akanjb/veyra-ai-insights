//! The dashboard's sample client must answer like the core. This test stores the sample
//! usage, answers the requests recorded with it, and compares the answers with the
//! recorded ones, which the sample client is compared with in turn
//! (`apps/desktop/src/shared/api/fixtures/core-parity.test.ts`).
//!
//! After an intended change of an answer, run this test with `UPDATE_SAMPLE_RESPONSES=1`.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration tests: a failure aborts the test"
)]

mod support;

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};
use veyra_app::{Api, ApiError};
use veyra_domain::accuracy::{Accuracy, AccuracyMap};
use veyra_domain::audit::{AuditAction, AuditActor, AuditEntry};
use veyra_domain::event::{
    Attribution, DedupKey, EventContext, Granularity, ServiceTier, SourceRef, UsageEvent,
};
use veyra_domain::identity::{AppId, ConnectorId, Interface, ModelId, ProviderId};
use veyra_domain::pricing::price_event;
use veyra_domain::storage::{DeletionScope, StorageRepository};
use veyra_domain::time::UtcMillis;
use veyra_domain::tokens::TokenCounts;
use veyra_domain::tooling::{ToolCall, ToolOutcome};
use veyra_registry::Registry;
use veyra_store::{IngestBatch, PricedEvent, Storage};

use support::{Ingested, api, empty};

#[derive(Deserialize)]
struct Usage {
    /// Project folders in the order of their ids.
    projects: Vec<String>,
    /// Sessions in the order of their ids.
    sessions: Vec<Session>,
    requests: Vec<Asked>,
}

#[derive(Deserialize)]
struct Asked {
    command: String,
    request: Value,
}

#[derive(Deserialize)]
struct Session {
    key: String,
    parent: Option<String>,
    app: String,
    interface: String,
    project: String,
    events: Vec<Event>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    at: i64,
    model: String,
    provider: String,
    input: u64,
    cache_read: u64,
    cache_write: u64,
    output: u64,
    reasoning: u64,
    tools: Vec<Tool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tool {
    name: String,
    is_error: Option<bool>,
}

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/sample-client")
}

fn usage_event(session: &Session, event: &Event, key: String) -> UsageEvent {
    UsageEvent {
        dedup_key: DedupKey::new(key).unwrap(),
        occurred_at: UtcMillis(event.at),
        source: SourceRef {
            connector: ConnectorId::new("claude-code").unwrap(),
            parser_version: 1,
            tool_version: None,
        },
        attribution: Attribution {
            provider: Some(ProviderId::new(event.provider.as_str()).unwrap()),
            model: Some(ModelId::new(event.model.as_str()).unwrap()),
            raw_model: None,
            app: AppId::new(session.app.as_str()).unwrap(),
            interface: Interface::parse(&session.interface).unwrap(),
            gateway: None,
        },
        context: EventContext {
            session_key: Some(session.key.clone()),
            parent_session_key: session.parent.clone(),
            project_key: Some(session.project.clone()),
            device_key: None,
            is_subagent: session.parent.is_some(),
        },
        tokens: TokenCounts {
            input_uncached: Some(event.input),
            cache_read: Some(event.cache_read),
            cache_write_short: Some(event.cache_write),
            output_total: Some(event.output),
            reasoning: Some(event.reasoning),
            ..TokenCounts::default()
        },
        requests: Some(1),
        reported_cost: None,
        accuracy: AccuracyMap::uniform(Accuracy::Exact),
        granularity: Granularity::Request,
        service_tier: ServiceTier::Standard,
        inference_geo_us: false,
        web_searches: None,
    }
}

/// Gives the projects their ids in order: a project gets one with its first event, and
/// keeps it when the event is deleted.
fn number_projects(data: &Ingested, usage: &Usage) {
    let registry = Registry::bundled().unwrap();
    let first = &usage.sessions[0];
    let events: Vec<PricedEvent> = usage
        .projects
        .iter()
        .map(|project| {
            let mut event = usage_event(first, &first.events[0], format!("project:{project}"));
            event.context = EventContext {
                project_key: Some(project.clone()),
                ..EventContext::default()
            };
            let cost = price_event(&event, registry.catalog());
            PricedEvent::new(event, cost)
        })
        .collect();
    data.store.write_events(&events, UtcMillis(1)).unwrap();
    let everything = DeletionScope {
        from: None,
        until: None,
        connector: None,
    };
    let entry = AuditEntry {
        at: UtcMillis(1),
        actor: AuditActor::User,
        action: AuditAction::Delete,
        detail: String::new(),
    };
    Storage::new(data.store.clone(), data.database(), data.backups())
        .delete_events(&everything, events.len() as u64, &entry)
        .unwrap();
}

fn store(data: &Ingested, usage: &Usage) {
    number_projects(data, usage);
    let registry = Registry::bundled().unwrap();
    let mut batch = IngestBatch::default();
    for session in &usage.sessions {
        for (n, event) in session.events.iter().enumerate() {
            let key = format!("{}:{n}", session.key);
            let usage = usage_event(session, event, key.clone());
            let cost = price_event(&usage, registry.catalog());
            let mut priced = PricedEvent::new(usage, cost);
            for (n, tool) in event.tools.iter().enumerate() {
                let id = format!("{key}:{n}");
                priced.tool_calls.push(ToolCall {
                    id: id.clone(),
                    name: tool.name.clone(),
                });
                batch
                    .tool_outcomes
                    .extend(tool.is_error.map(|is_error| ToolOutcome {
                        tool_call_id: id,
                        is_error,
                    }));
            }
            batch.events.push(priced);
        }
    }
    data.store.commit(&batch, UtcMillis(1)).unwrap();
}

macro_rules! answers {
    ($($name:ident($request:ty) -> $response:ty;)*) => {
        /// The answer to a command given by name, as the dashboard receives it.
        fn answer(api: &Api, command: &str, request: Value) -> Value {
            fn sent<T: serde::Serialize>(answer: Result<T, ApiError>) -> Value {
                match answer {
                    Ok(response) => json!({ "ok": response }),
                    Err(error) => json!({ "error": error }),
                }
            }
            match command {
                $(stringify!($name) => {
                    sent(api.$name(serde_json::from_value::<$request>(request).unwrap()))
                })*
                other => panic!("no command is named {other}"),
            }
        }
    };
}
veyra_app::for_each_command!(answers);

/// Whether two answers are the same. The last digits of a fraction depend on the
/// platform's mathematics library.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| same(a, b)))
        }
        (Value::Number(a), Value::Number(b)) if a.is_f64() && b.is_f64() => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            (a - b).abs() <= b.abs() * 1e-9
        }
        _ => a == b,
    }
}

#[test]
fn the_core_answers_as_recorded_for_the_sample_client() {
    let usage = std::fs::read_to_string(folder().join("usage.json")).unwrap();
    let usage: Usage = serde_json::from_str(&usage).unwrap();
    let data = empty();
    store(&data, &usage);
    let api = api(&data);
    let answers: Vec<Value> = usage
        .requests
        .iter()
        .map(|asked| answer(&api, &asked.command, asked.request.clone()))
        .collect();

    let recorded = folder().join("responses.json");
    if std::env::var_os("UPDATE_SAMPLE_RESPONSES").is_some() {
        let lines: Vec<String> = answers.iter().map(Value::to_string).collect();
        std::fs::write(&recorded, format!("[\n{}\n]\n", lines.join(",\n"))).unwrap();
        return;
    }
    let expected: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(&recorded).unwrap()).unwrap();
    assert_eq!(expected.len(), answers.len());
    for ((asked, expected), answer) in usage.requests.iter().zip(expected).zip(answers) {
        assert!(
            same(&expected, &answer),
            "`{}` answers {} differently than recorded",
            asked.command,
            asked.request
        );
    }
}
