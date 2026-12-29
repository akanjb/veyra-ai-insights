//! GitHub Copilot CLI connector tests against the synthetic session fixtures.

use std::path::{Path, PathBuf};

use veyra_domain::event::Granularity;
use veyra_domain::source::{DiscoveryEnv, FileContext, ParsedRecords, SourceConnector};
use veyra_domain::tokens::TokenCounts;
use veyra_domain::tooling::ToolOutcome;
use veyra_testkit::copilot_home;

use super::CopilotCli;

const NEW: &str = "session-state/s-new/events.jsonl";
const OLD: &str = "session-state/s-old/events.jsonl";
const CRASHED: &str = "session-state/s-crash/events.jsonl";

fn parse(relative: &str) -> ParsedRecords {
    let root = copilot_home();
    parse_data(relative, &std::fs::read(root.join(relative)).unwrap())
}

fn parse_data(relative: &str, data: &[u8]) -> ParsedRecords {
    let root = copilot_home();
    CopilotCli::new().parse(
        &FileContext {
            root: &root,
            relative: Path::new(relative),
            base_offset: 0,
            side_files: &[],
            state: None,
        },
        data,
    )
}

fn tokens(input: u64, cached: u64, output: u64, reasoning: u64) -> TokenCounts {
    TokenCounts {
        input_uncached: Some(input),
        cache_read: Some(cached),
        cache_write_unspecified: Some(0),
        output_total: Some(output),
        reasoning: Some(reasoning),
        ..TokenCounts::default()
    }
}

#[test]
fn reads_only_session_event_logs() {
    let copilot = CopilotCli::new();
    for accepted in [NEW, OLD, "session-state/s-flat.jsonl"] {
        assert!(copilot.is_source_file(Path::new(accepted)), "{accepted}");
    }
    for refused in [
        "logs/process-1794150000000-42.log",
        "config.json",
        "session-store.db",
        "history-session-state/old.json",
        "session-state/s-new/workspace.yaml",
        "session-state/.jsonl",
        "../session-state/s-new/events.jsonl",
    ] {
        assert!(!copilot.is_source_file(Path::new(refused)), "{refused}");
    }
    let mut env = DiscoveryEnv {
        home: Some(PathBuf::from("/home/dev")),
        ..DiscoveryEnv::default()
    };
    assert_eq!(
        copilot.default_roots(&env),
        [PathBuf::from("/home/dev/.copilot")]
    );
    env.location_overrides
        .insert("COPILOT_HOME".to_owned(), PathBuf::from("/data/copilot"));
    assert_eq!(
        copilot.default_roots(&env),
        [PathBuf::from("/data/copilot")]
    );
}

#[test]
fn cumulative_summaries_count_only_what_each_run_added() {
    let parsed = parse(NEW);
    let [first, second] = parsed.usage.as_slice() else {
        panic!("one model per run: {:?}", parsed.usage);
    };
    // Run one: Sonnet. Run two: Sonnet unchanged (not counted again), GPT-5.5 added.
    assert_eq!(first.model.as_deref(), Some("claude-sonnet-4.5"));
    assert_eq!(first.tokens, tokens(30_000, 60_000, 3_000, 0));
    assert_eq!(first.requests, Some(5));
    assert_eq!(second.model.as_deref(), Some("gpt-5.5"));
    assert_eq!(second.tokens, tokens(4_000, 8_000, 800, 200));
    assert_eq!(second.requests, Some(2));

    assert_eq!(first.gateway.as_deref(), Some("github-copilot"));
    assert_eq!(first.provider, None, "the vendor comes from the model");
    assert_eq!(first.granularity, Granularity::Bucket);
    assert_eq!(first.session_key.as_deref(), Some("copilot:s-new"));
    assert_eq!(first.cwd.as_deref(), Some("/home/dev/web"));
    assert_eq!(first.tool_version.as_deref(), Some("1.0.100"));
    assert_eq!(first.tool_calls[0].name, "bash");
    assert_eq!(second.tool_calls[0].name, "view");
    assert_eq!(
        parsed.tool_outcomes,
        [
            ToolOutcome {
                tool_call_id: "tc1".into(),
                is_error: false
            },
            ToolOutcome {
                tool_call_id: "tc2".into(),
                is_error: true
            },
        ]
    );
    let kinds: Vec<&str> = parsed.issues.iter().map(|i| i.kind).collect();
    assert_eq!(kinds, ["malformed-json"]);
}

#[test]
fn older_versions_count_every_summary_in_full() {
    let parsed = parse(OLD);
    let totals: Vec<_> = parsed.usage.iter().map(|u| u.tokens.total()).collect();
    // The second summary is larger, but 0.0.430 summaries each cover one run.
    assert_eq!(totals, [Some(1_100), Some(3_250)]);
    assert_eq!(parsed.usage[1].tokens, tokens(2_000, 1_000, 250, 0));
}

#[test]
fn a_session_that_never_ended_has_no_usage() {
    let parsed = parse(CRASHED);
    assert_eq!(parsed.usage, []);
    assert_eq!(parsed.issues, []);
}

/// An old version's summaries cover one run each. A new version's cover the whole session,
/// so after an update the first one repeats what the old ones said.
#[test]
fn a_session_resumed_by_a_newer_version_counts_no_run_twice() {
    let shutdown = |id: &str, requests: u64, input: u64, output: u64| {
        format!(
            r#"{{"id":"{id}","timestamp":"2026-11-08T10:00:00Z","type":"session.shutdown","data":{{"modelMetrics":{{"gpt-5.5":{{"requests":{{"count":{requests}}},"usage":{{"inputTokens":{input},"outputTokens":{output}}}}}}}}}}}"#
        )
    };
    let log = [
        r#"{"id":"1","type":"session.start","data":{"sessionId":"s","copilotVersion":"0.0.430"}}"#
            .to_owned(),
        shutdown("2", 2, 1_000, 100),
        shutdown("3", 1, 500, 50),
        r#"{"id":"4","type":"session.resume","data":{"copilotVersion":"1.0.100"}}"#.to_owned(),
        shutdown("5", 4, 1_700, 170),
        shutdown("6", 5, 2_000, 200),
    ]
    .join("\n");
    let parsed = parse_data("session-state/s/events.jsonl", log.as_bytes());
    let runs: Vec<_> = parsed
        .usage
        .iter()
        .map(|u| {
            (
                u.tokens.total().unwrap(),
                u.tool_version.as_deref().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        runs,
        [
            (1_100, "0.0.430"),
            (550, "0.0.430"),
            (220, "1.0.100"),
            (330, "1.0.100")
        ]
    );
}

/// A run can end without usage; the tools it called are counted with the next run.
#[test]
fn tool_calls_of_a_run_without_usage_are_kept() {
    let log = [
        r#"{"id":"1","type":"session.start","data":{"sessionId":"s","copilotVersion":"1.0.100"}}"#,
        r#"{"id":"2","type":"tool.execution_start","data":{"toolCallId":"tc","toolName":"bash"}}"#,
        r#"{"id":"3","timestamp":"2026-11-08T10:00:00Z","type":"session.shutdown","data":{"modelMetrics":{}}}"#,
        r#"{"id":"4","timestamp":"2026-11-08T11:00:00Z","type":"session.shutdown","data":{"modelMetrics":{"gpt-5.5":{"requests":{"count":1},"usage":{"inputTokens":10,"outputTokens":5}}}}}"#,
    ]
    .join("\n");
    let parsed = parse_data(NEW, log.as_bytes());
    let [run] = parsed.usage.as_slice() else {
        panic!("one run has usage: {:?}", parsed.usage);
    };
    assert_eq!(run.tool_calls.len(), 1);
    assert_eq!(run.tool_calls[0].name, "bash");
}

#[test]
fn a_tool_call_belongs_to_the_model_that_made_it() {
    let log = [
        r#"{"id":"1","type":"session.start","data":{"sessionId":"s","copilotVersion":"1.0.100"}}"#,
        r#"{"id":"2","type":"tool.execution_start","data":{"toolCallId":"a","toolName":"bash","model":"gpt-5.5"}}"#,
        r#"{"id":"3","type":"tool.execution_start","data":{"toolCallId":"b","toolName":"view","model":"claude-sonnet-4.5"}}"#,
        r#"{"id":"4","type":"tool.execution_start","data":{"toolCallId":"c","toolName":"grep"}}"#,
        r#"{"id":"5","type":"tool.execution_start","data":{"toolCallId":"d","toolName":"edit","model":"not-in-summary"}}"#,
        r#"{"id":"6","timestamp":"2026-11-08T10:00:00Z","type":"session.shutdown","data":{"modelMetrics":{"claude-sonnet-4.5":{"requests":{"count":1},"usage":{"inputTokens":10,"outputTokens":5}},"gpt-5.5":{"requests":{"count":1},"usage":{"inputTokens":20,"outputTokens":5}}}}}"#,
    ]
    .join("\n");
    let parsed = parse_data(NEW, log.as_bytes());
    let calls: Vec<(&str, Vec<&str>)> = parsed
        .usage
        .iter()
        .map(|run| {
            let names = run.tool_calls.iter().map(|c| c.name.as_str()).collect();
            (run.model.as_deref().unwrap(), names)
        })
        .collect();
    // A call whose model is not known goes to the first one.
    assert_eq!(
        calls,
        [
            ("claude-sonnet-4.5", vec!["view", "grep", "edit"]),
            ("gpt-5.5", vec!["bash"])
        ]
    );
}
