//! Antigravity connector tests on query rows. The queries themselves run against made-up
//! conversations in the ingest tests.

use std::path::{Path, PathBuf};

use veyra_domain::accuracy::Accuracy;
use veyra_domain::connector::{Reading, Support};
use veyra_domain::identity::Interface;
use veyra_domain::source::{DiscoveryEnv, FileContext, ParsedRecords, RawUsage, SourceConnector};
use veyra_domain::time::UtcMillis;

use super::Antigravity;

fn parse_in(app: &str, conversation: &str, rows: &[&str]) -> ParsedRecords {
    Antigravity::new().parse(
        &FileContext {
            root: &Path::new("/home/dev/.gemini")
                .join(app)
                .join("conversations"),
            relative: Path::new(&format!("{conversation}.db")),
            base_offset: 0,
            side_files: &[],
            state: None,
        },
        (rows.join("\n") + "\n").as_bytes(),
    )
}

fn parse(rows: &[&str]) -> ParsedRecords {
    parse_in("antigravity", "conv", rows)
}

/// The only record of `rows`.
fn one(rows: &[&str]) -> RawUsage {
    let parsed = parse(rows);
    assert_eq!((parsed.usage.len(), parsed.issues.len()), (1, 0));
    parsed.usage.into_iter().next().unwrap()
}

const CONVERSATION: &str = r#"{"kind":"conversation","folder":"file:///home/dev/shop","parent":null,"seconds":1794214800,"nanos":0}"#;
const COPY: &str = r#"{"kind":"conversation","folder":"file:///home/dev/shop","parent":"conv","seconds":1794214800,"nanos":0}"#;
const USAGE: &str = r#"{"kind":"usage","idx":0,"response":"resp-1","input":1000,"output":300,"cache_write":10,"cache_read":5000,"thinking":200,"reply":100,"model":"gemini-pro-default","label":"Gemini 3.1 Pro (High)","seconds":1794214900,"nanos":250000000}"#;

fn without_time(usage: &str) -> String {
    usage
        .replace("1794214900", "null")
        .replace("250000000", "null")
}

#[test]
fn reads_only_the_conversation_databases_of_the_four_apps() {
    let antigravity = Antigravity::new();
    let env = DiscoveryEnv {
        home: Some(PathBuf::from("/home/dev")),
        ..DiscoveryEnv::default()
    };
    let roots = antigravity.default_roots(&env);
    let expected = [
        "antigravity",
        "antigravity-cli",
        "antigravity-ide",
        "antigravity-acp",
    ]
    .map(|app| {
        Path::new("/home/dev/.gemini")
            .join(app)
            .join("conversations")
    });
    assert_eq!(roots, expected);
    assert!(antigravity.is_source_file(Path::new("0b1c.db")));
    for refused in [
        "0b1c.pb",
        "0b1c.db-wal",
        "0b1c.meta",
        "brain/0b1c.db",
        "../0b1c.db",
        ".db",
    ] {
        assert!(!antigravity.is_source_file(Path::new(refused)), "{refused}");
    }
    assert!(matches!(
        antigravity.reading(Path::new("0b1c.db")),
        Reading::Database(queries) if queries.len() == 3
    ));
}

#[test]
fn no_count_is_shown_as_exact_before_it_is_checked_on_real_conversations() {
    let usage = one(&[CONVERSATION, USAGE]);
    let accuracy = usage.accuracy;
    for class in [
        accuracy.tokens,
        accuracy.cache,
        accuracy.reasoning,
        accuracy.requests,
    ] {
        assert_eq!(class, Accuracy::Partial);
    }
    assert_eq!(accuracy.cost, Accuracy::Estimated);
    let capabilities = Antigravity::new().descriptor().capabilities;
    for support in [
        capabilities.tokens,
        capabilities.cache,
        capabilities.reasoning,
    ] {
        assert!(matches!(support, Support::Partial(_)));
    }
}

#[test]
fn thinking_is_part_of_the_output_and_cached_input_is_apart() {
    let usage = one(&[CONVERSATION, USAGE]);
    assert_eq!(usage.natural_key, "antigravity:resp-1");
    assert_eq!(usage.tokens.input_uncached, Some(1000));
    assert_eq!(usage.tokens.cache_read, Some(5000));
    assert_eq!(usage.tokens.cache_write_unspecified, Some(10));
    assert_eq!(usage.tokens.output_total, Some(300));
    assert_eq!(usage.tokens.reasoning, Some(200));
    assert_eq!(usage.tokens.total(), Some(6310));
    assert_eq!(usage.occurred_at, UtcMillis(1_794_214_900_250));
    assert_eq!(usage.session_key.as_deref(), Some("antigravity:conv"));
    assert_eq!(usage.cwd.as_deref(), Some("/home/dev/shop"));

    // Without a total, the output is its two parts.
    let split = one(&[
        CONVERSATION,
        &USAGE.replace("\"output\":300", "\"output\":null"),
    ]);
    assert_eq!(split.tokens.output_total, Some(300));
}

#[test]
fn a_failed_request_without_counts_is_no_usage_and_no_problem() {
    let failed = r#"{"kind":"usage","idx":3,"response":"resp-9"}"#;
    let parsed = parse(&[CONVERSATION, failed]);
    assert_eq!((parsed.usage.len(), parsed.issues.len()), (0, 0));
}

#[test]
fn the_time_comes_from_the_request_its_step_or_its_conversation() {
    let undated = without_time(USAGE);
    let by_id = r#"{"kind":"step","response":"resp-1","idx":null,"seconds":1794214950}"#;
    let by_index = r#"{"kind":"step","response":null,"idx":0,"seconds":1794214960}"#;
    let at = |rows: &[&str]| one(rows).occurred_at.0 / 1_000;
    assert_eq!(at(&[CONVERSATION, by_id, USAGE]), 1_794_214_900);
    assert_eq!(
        at(&[CONVERSATION, by_index, by_id, &undated]),
        1_794_214_950
    );
    assert_eq!(at(&[CONVERSATION, by_index, &undated]), 1_794_214_960);
    assert_eq!(at(&[CONVERSATION, &undated]), 1_794_214_800);
    assert!(
        one(&[CONVERSATION, by_id, &undated]).precedence
            > one(&[CONVERSATION, &undated]).precedence,
        "a later reading that knows the time replaces the first"
    );

    // A number that is no believable time is none, and a request without any is reported.
    let unbelievable = USAGE.replace("1794214900", "1794214900250");
    let parsed = parse(&[&undated, &unbelievable]);
    assert_eq!((parsed.usage.len(), parsed.issues.len()), (0, 2));
}

#[test]
fn a_copied_conversation_leaves_its_requests_to_the_original() {
    let original = one(&[CONVERSATION, USAGE]);
    let copy = parse_in("antigravity", "copy", &[COPY, USAGE])
        .usage
        .remove(0);
    assert_eq!(copy.natural_key, original.natural_key);
    assert!(original.precedence > copy.precedence);
}

#[test]
fn a_request_without_a_response_id_is_known_by_its_place() {
    for id in ["null", "\"\"", "\"a whole sentence\""] {
        let usage = one(&[CONVERSATION, &USAGE.replace("\"resp-1\"", id)]);
        assert_eq!(usage.natural_key, "antigravity:conv:0", "{id}");
    }
}

#[test]
fn the_model_comes_from_its_display_name_first() {
    let model = |label: &str, id: &str| {
        let row = USAGE
            .replace("\"Gemini 3.1 Pro (High)\"", label)
            .replace("\"gemini-pro-default\"", id);
        let usage = one(&[CONVERSATION, &row]);
        (usage.model, usage.provider)
    };
    let google = |name: &str| (Some(name.to_owned()), Some("google".to_owned()));
    let default = "\"gemini-pro-default\"";
    assert_eq!(
        model("\"Gemini 3.1 Pro (High)\"", default),
        google("gemini-3.1-pro")
    );
    assert_eq!(
        model("\"Gemini 3.8 Flash\"", default),
        google("gemini-3.8-flash")
    );
    assert_eq!(
        model("\"Claude Opus 4.6 (Thinking)\"", default),
        (Some("claude-opus-4.6".to_owned()), None)
    );
    for (label, id) in [
        ("Gemini Neon (Extra)", "gemini-neon"),
        ("Gemini Helium (High)", "gemini-helium"),
        ("Gemini 3.7 Flash", "gemini-3.7-flash"),
        ("Nano Banana Pro", "nano-banana-pro"),
        ("GPT-OSS 120B (Medium)", "gpt-oss-120b"),
    ] {
        let found = model(&format!("\"{label}\""), default).0;
        assert_eq!(found.as_deref(), Some(id), "{label}");
    }
    // An id can end in how long the model thinks.
    for (stored, id) in [
        ("gemini-4-neon-xhigh", "gemini-4-neon"),
        ("gemini-helium-high", "gemini-helium"),
        ("claude-opus-5-5-medium", "claude-opus-5-5"),
        ("claude-opus-4-6-thinking", "claude-opus-4-6"),
        ("gemini-pro-orchestrator", "gemini-pro-orchestrator"),
    ] {
        let found = model("\"Orchestrator (Neon)\"", &format!("\"{stored}\"")).0;
        assert_eq!(found.as_deref(), Some(id), "{stored}");
    }
    // Without a usable name, the id as it is; the router's name says nothing.
    for unusable in [
        "null",
        "\"\"",
        "\"モデル (高)\"",
        "\"Pro (High\"",
        "\"Hello, how are you?\"",
        "\"fix the login page\"",
    ] {
        assert_eq!(
            model(unusable, default),
            google("gemini-pro-default"),
            "{unusable}"
        );
    }
    assert_eq!(model("null", "\"gemini-default\""), (None, None));
    assert_eq!(model("null", "\"tell me a story\""), (None, None));
}

#[test]
fn each_app_has_its_interface() {
    for (app, interface) in [
        ("antigravity", Interface::Desktop),
        ("antigravity-cli", Interface::Cli),
        ("antigravity-ide", Interface::Ide),
        ("antigravity-acp", Interface::Ide),
        ("moved-elsewhere", Interface::Desktop),
    ] {
        let usage = parse_in(app, "conv", &[CONVERSATION, USAGE])
            .usage
            .remove(0);
        assert_eq!(usage.interface, interface, "{app}");
    }
}

#[test]
fn folders_are_read_from_file_addresses_only() {
    let folder = |address: &str| {
        one(&[
            &CONVERSATION.replace("file:///home/dev/shop", address),
            USAGE,
        ])
        .cwd
    };
    for (address, expected) in [
        ("file:///home/dev/my%20shop", Some("/home/dev/my shop")),
        ("file:///c%3A/Users/dev/app", Some("c:/Users/dev/app")),
        ("file://server/share/app", Some("//server/share/app")),
        ("file:///home/dev/100%", Some("/home/dev/100%")),
        ("file:///home/%C3%A9", Some("/home/é")),
        ("file:///home/%FF", None),
        ("file://", None),
        ("vscode-remote://ssh/home/dev", None),
        ("any other text", None),
    ] {
        assert_eq!(folder(address).as_deref(), expected, "{address}");
    }
}

#[test]
fn rows_it_cannot_use_are_counted() {
    let parsed = parse(&[CONVERSATION, "not json", r#"{"kind":"other"}"#, USAGE]);
    assert_eq!(parsed.usage.len(), 1);
    let kinds: Vec<&str> = parsed.issues.iter().map(|i| i.kind).collect();
    assert_eq!(kinds, ["invalid-record", "invalid-record"]);
}
