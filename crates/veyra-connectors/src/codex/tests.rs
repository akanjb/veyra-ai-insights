//! Codex connector tests against the synthetic rollout fixtures.

use std::path::{Path, PathBuf};

use veyra_domain::accuracy::Accuracy;
use veyra_domain::connector::{Compression, Reading};
use veyra_domain::identity::Interface;
use veyra_domain::source::{DiscoveryEnv, FileContext, ParsedRecords, RawUsage, SourceConnector};
use veyra_domain::tokens::TokenCounts;
use veyra_domain::tooling::ToolOutcome;
use veyra_testkit::codex_home;

use super::Codex;

const CURRENT: &str =
    "sessions/2026/11/08/rollout-2026-11-08T10-00-00-0190aaaa-0000-7000-8000-000000000001.jsonl";
const LEGACY: &str =
    "sessions/2026/11/08/rollout-2026-11-08T11-00-00-0190aaaa-0000-7000-8000-000000000002.jsonl";
const FORK: &str =
    "sessions/2026/11/08/rollout-2026-11-08T12-00-00-0190aaaa-0000-7000-8000-000000000003.jsonl";
const SUBAGENT: &str =
    "archived_sessions/rollout-2026-11-07T09-00-00-0190aaaa-0000-7000-8000-000000000004.jsonl";

fn parse(relative: &str) -> ParsedRecords {
    let root = codex_home();
    parse_data(relative, &std::fs::read(root.join(relative)).unwrap())
}

fn parse_data(relative: &str, data: &[u8]) -> ParsedRecords {
    let root = codex_home();
    Codex::new().parse(
        &FileContext {
            root: &root,
            relative: Path::new(relative),
            base_offset: 0,
            side_files: &[],
        },
        data,
    )
}

fn total(usage: &[RawUsage]) -> u64 {
    usage
        .iter()
        .map(|u| {
            let t = &u.tokens;
            [
                t.input_uncached,
                t.cache_read,
                t.cache_write_unspecified,
                t.output_total,
            ]
            .iter()
            .map(|n| n.unwrap_or(0))
            .sum::<u64>()
        })
        .sum()
}

fn tokens(input: u64, cached: u64, written: u64, output: u64, reasoning: u64) -> TokenCounts {
    TokenCounts {
        input_uncached: Some(input),
        cache_read: Some(cached),
        cache_write_unspecified: Some(written),
        output_total: Some(output),
        reasoning: Some(reasoning),
        ..TokenCounts::default()
    }
}

#[test]
fn reads_only_rollouts_and_decompresses_archives() {
    let codex = Codex::new();
    for accepted in [CURRENT, SUBAGENT, "archived_sessions/rollout-x.jsonl.zst"] {
        assert!(codex.is_source_file(Path::new(accepted)), "{accepted}");
    }
    for refused in [
        "history.jsonl",
        "auth.json",
        "sessions/2026/11/08/notes.txt",
        "sessions/2026/11/rollout-x.jsonl",
        "sessions/26/11/08/rollout-x.jsonl",
        "state_5.sqlite",
        "../sessions/2026/11/08/rollout-x.jsonl",
    ] {
        assert!(!codex.is_source_file(Path::new(refused)), "{refused}");
    }
    assert_eq!(
        codex.reading(Path::new("archived_sessions/rollout-x.jsonl.zst")),
        Reading::WholeFile(Compression::Zstd)
    );
    assert_eq!(
        codex.reading(Path::new(CURRENT)),
        Reading::WholeFile(Compression::None)
    );
}

#[test]
fn finds_the_home_from_codex_home_or_the_user_home() {
    let codex = Codex::new();
    let home = DiscoveryEnv {
        home: Some(PathBuf::from("/home/dev")),
        ..DiscoveryEnv::default()
    };
    assert_eq!(
        codex.default_roots(&home),
        [PathBuf::from("/home/dev/.codex")]
    );
    let mut moved = home;
    moved
        .location_overrides
        .insert("CODEX_HOME".to_owned(), PathBuf::from("/data/codex"));
    assert_eq!(codex.default_roots(&moved), [PathBuf::from("/data/codex")]);
}

#[test]
fn current_rollouts_count_each_response_once_from_its_record() {
    let parsed = parse(CURRENT);
    let [first, second] = parsed.usage.as_slice() else {
        panic!(
            "two responses, not the token_count totals too: {:?}",
            parsed.usage
        );
    };
    assert_eq!(first.natural_key, "codex:resp_1");
    assert_eq!(first.model.as_deref(), Some("gpt-5.5"));
    assert_eq!(first.provider.as_deref(), Some("openai"));
    assert_eq!(first.tokens, tokens(200, 800, 0, 50, 20));
    assert_eq!(first.interface, Interface::Cli);
    assert_eq!(
        first.session_key.as_deref(),
        Some("codex:0190aaaa-0000-7000-8000-000000000001")
    );
    assert_eq!(first.cwd.as_deref(), Some("/home/dev/demo"));
    assert_eq!(first.tool_version.as_deref(), Some("0.167.0"));
    assert_eq!(first.accuracy.requests, Accuracy::Exact);
    let names: Vec<&str> = first.tool_calls.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["exec_command"]);

    // Cache writes are part of the input count: 2000 = 400 + 1500 + 100.
    assert_eq!(second.model.as_deref(), Some("gpt-5.3-codex"));
    assert_eq!(second.tokens, tokens(400, 1500, 100, 120, 60));
    assert_eq!(second.tool_calls[0].name, "apply_patch");

    assert_eq!(
        parsed.tool_outcomes,
        [
            ToolOutcome {
                tool_call_id: "call_1".into(),
                is_error: false
            },
            ToolOutcome {
                tool_call_id: "call_2".into(),
                is_error: true
            },
        ]
    );
    let kinds: Vec<&str> = parsed.issues.iter().map(|i| i.kind).collect();
    assert_eq!(kinds, ["malformed-json"]);
}

#[test]
fn older_rollouts_count_increases_that_add_up_to_the_final_total() {
    let parsed = parse(LEGACY);
    // A repeated total and a rate-limit-only update add nothing.
    assert_eq!(parsed.usage.len(), 2);
    assert_eq!(total(&parsed.usage), 3300, "the final running total");
    assert_eq!(parsed.usage[0].tokens, tokens(1000, 0, 0, 100, 0));
    assert_eq!(parsed.usage[1].tokens, tokens(1000, 1000, 0, 200, 50));
    assert_eq!(parsed.usage[0].interface, Interface::Ide);
    assert_eq!(parsed.usage[0].accuracy.requests, Accuracy::Partial);
    assert_eq!(parsed.usage[0].tool_calls[0].name, "local_shell");
    assert_eq!(
        parsed.tool_outcomes,
        [ToolOutcome {
            tool_call_id: "call_s1".into(),
            is_error: false
        }]
    );
}

#[test]
fn forks_skip_copied_totals_and_resets_start_a_new_baseline() {
    let parsed = parse(FORK);
    // Own turn: 4180 - 3300 = 880. Then the total was overwritten (a reset), and the
    // next response added 630.
    let totals: Vec<u64> = parsed
        .usage
        .iter()
        .map(|u| total(std::slice::from_ref(u)))
        .collect();
    assert_eq!(totals, [880, 630]);
}

#[test]
fn subagent_threads_link_to_their_parent_and_skip_copied_records() {
    let parsed = parse(SUBAGENT);
    let [usage] = parsed.usage.as_slice() else {
        panic!("the copied parent record is skipped: {:?}", parsed.usage);
    };
    assert_eq!(usage.natural_key, "codex:resp_s1");
    assert!(usage.is_subagent);
    assert_eq!(
        usage.parent_session_key.as_deref(),
        Some("codex:0190aaaa-0000-7000-8000-000000000001")
    );
    assert_eq!(usage.interface, Interface::Desktop);
}

/// A rollout of thread `t1` with these events, one second apart.
fn rollout(events: &[&str]) -> Vec<u8> {
    let mut lines = vec![
        r#"{"timestamp":"2026-11-08T10:00:00Z","type":"session_meta","payload":{"id":"t1"}}"#
            .to_owned(),
    ];
    for (second, event) in (1..).zip(events) {
        lines.push(format!(
            r#"{{"timestamp":"2026-11-08T10:00:{second:02}Z",{event}}}"#
        ));
    }
    (lines.join("\n") + "\n").into_bytes()
}

fn total_event(input: u64, output: u64, last: Option<(u64, u64)>) -> String {
    let last = last.map_or(String::new(), |(input, output)| {
        format!(
            r#","last_token_usage":{{"input_tokens":{input},"output_tokens":{output},"total_tokens":{}}}"#,
            input + output
        )
    });
    format!(
        r#""type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{input},"output_tokens":{output},"total_tokens":{}}}{last}}}}}"#,
        input + output
    )
}

#[test]
fn a_reset_counts_the_response_it_was_reported_with() {
    let data = rollout(&[
        &total_event(9_000, 900, Some((9_000, 900))),
        // Compacted: the total starts again with the response that did it.
        &total_event(2_000, 50, Some((4_000, 70))),
        &total_event(2_500, 80, Some((500, 30))),
        // Overwritten with a context size, which no response used.
        &total_event(0, 0, Some((0, 0))),
    ]);
    let usage = parse_data(LEGACY, &data).usage;
    let totals: Vec<_> = usage.iter().map(|u| u.tokens.total().unwrap()).collect();
    assert_eq!(totals, [9_900, 4_070, 530]);
}

#[test]
fn a_thread_continued_by_a_newer_version_keeps_its_earlier_usage() {
    let record = r#""type":"token_usage_record","payload":{"thread_id":"t1","response_id":"r1","usage":{"input_tokens":200,"output_tokens":20,"total_tokens":220}}"#;
    let events = [
        total_event(1_000, 100, None),
        record.to_owned(),
        total_event(1_200, 120, None),
    ];
    let events: Vec<&str> = events.iter().map(String::as_str).collect();
    let all = parse_data(LEGACY, &rollout(&events)).usage;
    assert_eq!(total(&all), 1_320, "the final running total");
    // Whether read as it grows or all at once, the records have the same keys.
    let early = parse_data(LEGACY, &rollout(&events[..1])).usage;
    assert_eq!(early[0].natural_key, all[0].natural_key);
}

#[test]
fn failures_reported_by_mcp_servers_and_exit_codes_count_as_failures() {
    let end = |call: &str, result: &str| {
        format!(
            r#""type":"event_msg","payload":{{"type":"mcp_tool_call_end","call_id":"{call}","result":{result}}}"#
        )
    };
    let exec = |call: &str, code: i64| {
        format!(
            r#""type":"event_msg","payload":{{"type":"exec_command_end","call_id":"{call}","exit_code":{code}}}"#
        )
    };
    let events = [
        end("ok", r#"{"Ok":{"content":[{"text":"VEYRA-CANARY"}]}}"#),
        end("refused", r#"{"Ok":{"content":[],"isError":true}}"#),
        end("lost", r#"{"Err":"VEYRA-CANARY"}"#),
        exec("built", 0),
        exec("broken", 101),
    ];
    let events: Vec<&str> = events.iter().map(String::as_str).collect();
    let parsed = parse_data(LEGACY, &rollout(&events));
    let failed: Vec<&str> = parsed
        .tool_outcomes
        .iter()
        .filter(|o| o.is_error)
        .map(|o| o.tool_call_id.as_str())
        .collect();
    assert_eq!(parsed.tool_outcomes.len(), 5);
    assert_eq!(failed, ["refused", "lost", "broken"]);
}
