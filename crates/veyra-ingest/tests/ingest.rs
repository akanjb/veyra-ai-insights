//! End-to-end ingestion tests: the Claude Code connector over synthetic fixtures, through
//! scoped reads, checkpoints, normalisation, pricing and the store.

#![allow(
    clippy::unwrap_used,
    reason = "integration tests: a failure aborts the test"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use veyra_analytics::dimension::Filters;
use veyra_analytics::port::{BaseSumsQuery, BaseSumsReader};
use veyra_analytics::sums::BaseSums;
use veyra_domain::connector::Reading;
use veyra_domain::source::{
    ConnectorDescriptor, DiscoveryEnv, FileContext, ParsedRecords, SourceConnector,
};
use veyra_domain::time::UtcMillis;
use veyra_ingest::{
    Changes, DEFAULT_CHUNK_BYTES, IngestContext, IngestWorker, ScanReport, WorkerConfig, discover,
    reprice, scan_all, scan_changes, scan_source,
};
use veyra_registry::{BUNDLED, Registry, Sources};
use veyra_store::{SourceRecord, Store};
use veyra_testkit::{TempDir, claude_code_projects};

const SESSION: &str = "C--work-demo/11111111-1111-4111-8111-111111111111.jsonl";
const SUBAGENT: &str = "C--work-demo/11111111-1111-4111-8111-111111111111/subagents/agent-a1.jsonl";

/// A temporary home directory holding a copy of the fixtures, plus a database.
struct Fixture {
    dir: TempDir,
    store: Store,
    registry: Registry,
    connectors: Vec<Box<dyn SourceConnector>>,
    cancel: AtomicBool,
}

impl Fixture {
    fn new() -> Self {
        let dir = TempDir::new("veyra-ingest-test");
        let _home = dir.with_claude_code_home();
        let store = Store::open(&dir.path().join("veyra.db")).unwrap();
        Self {
            dir,
            store,
            registry: Registry::bundled().unwrap(),
            connectors: veyra_connectors::all(),
            cancel: AtomicBool::new(false),
        }
    }

    fn env(&self) -> DiscoveryEnv {
        DiscoveryEnv {
            home: Some(self.dir.path().join("home")),
            location_overrides: BTreeMap::new(),
        }
    }

    fn projects(&self) -> PathBuf {
        self.dir.path().join("home/.claude/projects")
    }

    fn context(&self, chunk_bytes: u64) -> IngestContext<'_> {
        IngestContext {
            store: &self.store,
            registry: &self.registry,
            connectors: &self.connectors,
            cancel: &self.cancel,
            chunk_bytes,
            throttle: None,
            scratch: self.dir.path(),
        }
    }

    /// Discovers the fixture root and enables it.
    fn enabled(self) -> Self {
        let sources = discover(&self.store, &self.connectors, &self.env()).unwrap();
        for source in sources {
            self.store
                .set_source_enabled(source.id, true, UtcMillis(1))
                .unwrap();
        }
        self
    }

    fn scan(&self) -> ScanReport {
        scan_all(&self.context(DEFAULT_CHUNK_BYTES), "manual").unwrap()
    }

    fn totals(&self) -> BaseSums {
        let rows = self
            .store
            .read_base_sums(&BaseSumsQuery {
                from: UtcMillis(0),
                until: UtcMillis(4_000_000_000_000),
                filters: Filters::new(),
                group_by: vec![],
                by_bucket: false,
            })
            .unwrap();
        BaseSums::total(rows.iter().map(|r| &r.sums))
    }

    fn append(&self, relative: &str, text: &str) {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(self.projects().join(relative))
            .unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }

    fn source(&self) -> SourceRecord {
        self.store.sources().unwrap().remove(0)
    }
}

/// A new, complete subagent request line, based on the fixture's `req_D`.
fn request_line(id: &str, timestamp: &str) -> String {
    let fixture = std::fs::read_to_string(claude_code_projects().join(SUBAGENT)).unwrap();
    let template = fixture.lines().find(|l| l.contains("\"req_D\"")).unwrap();
    format!(
        "{}\n",
        template
            .replace("\"req_D\"", &format!("\"req_{id}\""))
            .replace("\"msg_D\"", &format!("\"msg_{id}\""))
            .replace("\"toolu_D1\"", &format!("\"toolu_{id}\""))
            .replace("\"sa-1\"", &format!("\"sa-{id}\""))
            .replace("2026-11-08T10:05:04.000Z", timestamp)
    )
}

/// The fixture holds four distinct requests (A, B, C in the session; D in a subagent).
fn assert_fixture_totals(totals: &BaseSums, extra_requests: u64) {
    assert_eq!(totals.events, 4 + extra_requests);
    assert_eq!(totals.tokens.output_total, Some(300 + 40 * extra_requests));
    assert_eq!(totals.tokens.input_uncached, Some(21 + 3 * extra_requests));
    assert_eq!(totals.tokens.cache_read, Some(35_000));
}

#[test]
fn discovery_registers_sources_disabled_and_nothing_is_read_before_consent() {
    let fixture = Fixture::new();
    let sources = discover(&fixture.store, &fixture.connectors, &fixture.env()).unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].connector_id, "claude-code");
    assert_eq!(Path::new(&sources[0].root), fixture.projects());
    assert!(!sources[0].enabled);
    assert_eq!(sources[0].consented_at, None);

    // Discovering again changes nothing.
    assert_eq!(
        discover(&fixture.store, &fixture.connectors, &fixture.env()).unwrap(),
        sources
    );

    assert_eq!(fixture.scan(), ScanReport::default());
    let direct = scan_source(&fixture.context(DEFAULT_CHUNK_BYTES), &sources[0], 0).unwrap();
    assert_eq!(
        direct,
        ScanReport::default(),
        "a disabled source is never opened"
    );
    assert!(fixture.store.checkpoints(sources[0].id).unwrap().is_empty());
    assert_eq!(fixture.totals().events, 0);
}

#[test]
fn the_documented_location_override_replaces_the_default_root() {
    let fixture = Fixture::new();
    let relocated = fixture.dir.path().join("relocated");
    std::fs::create_dir_all(relocated.join("projects")).unwrap();
    let env = DiscoveryEnv {
        home: Some(fixture.dir.path().join("home")),
        location_overrides: BTreeMap::from([("CLAUDE_CONFIG_DIR".to_owned(), relocated.clone())]),
    };
    let sources = discover(&fixture.store, &fixture.connectors, &env).unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(Path::new(&sources[0].root), relocated.join("projects"));
}

#[test]
fn ingests_each_request_once_and_a_rescan_changes_nothing() {
    let fixture = Fixture::new().enabled();
    let first = fixture.scan();
    assert_eq!(
        first.files_seen, 2,
        "only session and subagent logs are read"
    );
    assert_eq!(first.files_read, 2);
    assert_eq!(first.inserted, 4);
    assert!(first.issues >= 1, "the malformed line is reported");
    assert_fixture_totals(&fixture.totals(), 0);

    let version = fixture.store.data_version();
    let second = fixture.scan();
    assert_eq!(second.files_read, 0, "unchanged files are skipped");
    assert_eq!(second.inserted + second.updated, 0);
    assert_eq!(fixture.store.data_version(), version);
    assert_fixture_totals(&fixture.totals(), 0);

    let source = fixture.source();
    assert!(source.enabled);
    assert!(source.consented_at.is_some());
    assert!(source.last_success_at.is_some());
    assert_eq!(source.last_error, None);
}

#[test]
fn no_content_reaches_the_database() {
    let fixture = Fixture::new().enabled();
    let session = std::fs::read(fixture.projects().join(SESSION)).unwrap();
    assert!(
        contains(&session, b"VEYRA-CANARY"),
        "the fixture carries canaries"
    );
    fixture.scan();
    let mut checked = 0;
    for entry in std::fs::read_dir(fixture.dir.path()).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            let bytes = std::fs::read(&path).unwrap();
            assert!(
                !contains(&bytes, b"VEYRA-CANARY"),
                "{} holds content",
                path.display()
            );
            checked += 1;
        }
    }
    assert!(
        checked >= 2,
        "the database and its write-ahead log were checked"
    );
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[test]
fn appended_lines_are_read_incrementally() {
    let fixture = Fixture::new().enabled();
    fixture.scan();
    fixture.append(SUBAGENT, &request_line("E", "2026-11-08T11:00:00.000Z"));
    let report = fixture.scan();
    assert_eq!(report.files_read, 1);
    assert_eq!(report.restarts, 0);
    assert_eq!(report.inserted, 1);
    assert_eq!(report.lines, 1, "only the new line is read");
    assert_fixture_totals(&fixture.totals(), 1);
}

#[test]
fn a_partial_last_line_is_read_once_complete() {
    let fixture = Fixture::new().enabled();
    fixture.scan();
    let line = request_line("F", "2026-11-08T11:00:00.000Z");
    let (head, tail) = line.split_at(line.len() / 2);
    fixture.append(SUBAGENT, head);
    let report = fixture.scan();
    assert_eq!((report.inserted, report.lines), (0, 0));
    fixture.append(SUBAGENT, tail);
    let report = fixture.scan();
    assert_eq!((report.inserted, report.lines), (1, 1));
    assert_fixture_totals(&fixture.totals(), 1);
}

#[test]
fn truncated_and_replaced_files_are_reread_without_double_counting() {
    let fixture = Fixture::new().enabled();
    fixture.scan();
    let path = fixture.projects().join(SUBAGENT);
    let original = std::fs::read_to_string(&path).unwrap();

    // Truncated to its last line: re-read from the start, nothing counted twice.
    let last = original.lines().last().unwrap();
    std::fs::write(&path, format!("{last}\n")).unwrap();
    let report = fixture.scan();
    assert_eq!(report.restarts, 1);
    assert_eq!(report.inserted, 0);
    assert_fixture_totals(&fixture.totals(), 0);

    // Replaced by a longer file with different first bytes.
    let replacement = format!(
        "{}{}",
        request_line("G", "2026-11-08T12:00:00.000Z"),
        original
    );
    std::fs::write(&path, replacement).unwrap();
    let report = fixture.scan();
    assert_eq!(report.restarts, 1);
    assert_eq!(report.inserted, 1);
    assert_fixture_totals(&fixture.totals(), 1);
}

#[test]
fn deleted_logs_keep_their_history() {
    let fixture = Fixture::new().enabled();
    fixture.scan();
    std::fs::remove_file(fixture.projects().join(SUBAGENT)).unwrap();
    let report = fixture.scan();
    assert_eq!(report.files_missing, 1);
    assert_fixture_totals(&fixture.totals(), 0);
}

#[test]
fn source_health_reports_files_and_the_latest_issues() {
    let fixture = Fixture::new().enabled();
    fixture.scan();
    let health = fixture.store.source_health(UtcMillis(0)).unwrap();
    assert_eq!(health.len(), 1);
    assert_eq!((health[0].files_active, health[0].files_missing), (2, 0));
    assert!(health[0].last_ingested_at.is_some());
    assert!(
        health[0]
            .recent_issues
            .iter()
            .any(|(kind, n)| kind == "malformed-json" && *n >= 1),
        "{:?}",
        health[0].recent_issues
    );

    std::fs::remove_file(fixture.projects().join(SUBAGENT)).unwrap();
    fixture.scan();
    let health = fixture.store.source_health(UtcMillis(0)).unwrap();
    assert_eq!((health[0].files_active, health[0].files_missing), (1, 1));
}

#[test]
fn a_file_that_comes_back_unchanged_is_no_longer_missing() {
    let fixture = Fixture::new().enabled();
    fixture.scan();
    let (log, away) = (
        fixture.projects().join(SUBAGENT),
        fixture.dir.path().join("away.jsonl"),
    );
    std::fs::rename(&log, &away).unwrap();
    assert_eq!(fixture.scan().files_missing, 1);
    std::fs::rename(&away, &log).unwrap();
    assert_eq!(fixture.scan().files_read, 0, "its content is known");
    let health = fixture.store.source_health(UtcMillis(0)).unwrap();
    assert_eq!((health[0].files_active, health[0].files_missing), (2, 0));
}

/// Links are not followed while reading, so a linked folder is registered as its target.
#[test]
fn a_known_change_reads_only_that_file() {
    let fixture = Fixture::new().enabled();
    fixture.scan();
    let source = fixture.source().id;
    let context = fixture.context(DEFAULT_CHUNK_BYTES);
    let changed = |path: &str| Changes::from([(source, BTreeSet::from([path.to_owned()]))]);
    fixture.append(SUBAGENT, &request_line("K", "2026-11-08T11:00:00.000Z"));
    fixture.append(SESSION, &request_line("L", "2026-11-08T11:00:00.000Z"));

    let report = scan_changes(&context, "change", &changed(SUBAGENT)).unwrap();
    assert_eq!((report.files_seen, report.inserted), (1, 1), "{report:?}");
    let report = scan_changes(&context, "change", &Changes::new()).unwrap();
    assert_eq!(report, ScanReport::default());

    // A file that has gone, or is back, has the whole source looked through.
    let path = fixture.projects().join(SUBAGENT);
    let away = path.with_extension("away");
    std::fs::rename(&path, &away).unwrap();
    let report = scan_changes(&context, "change", &changed(SUBAGENT)).unwrap();
    assert_eq!(
        (report.files_missing, report.inserted),
        (1, 1),
        "{report:?}"
    );
    std::fs::rename(&away, &path).unwrap();
    scan_changes(&context, "change", &changed(SUBAGENT)).unwrap();
    let health = fixture.store.source_health(UtcMillis(0)).unwrap();
    assert_eq!(health[0].files_missing, 0);
}

#[test]
fn a_touched_file_is_checked_once() {
    let fixture = Fixture::new().enabled();
    fixture.scan();
    let path = fixture.projects().join(SUBAGENT);
    let file = std::fs::File::options().append(true).open(&path).unwrap();
    let touched = std::time::SystemTime::now() + Duration::from_secs(5);
    file.set_modified(touched).unwrap();
    assert_eq!(fixture.scan().files_read, 0);
    let stored = fixture.store.checkpoint(fixture.source().id, SUBAGENT);
    let noted = stored.unwrap().unwrap().modified_at.unwrap().0;
    let expected = touched.duration_since(std::time::UNIX_EPOCH).unwrap();
    assert_eq!(u128::try_from(noted).unwrap(), expected.as_millis());
}

#[cfg(unix)]
#[test]
fn a_linked_folder_is_read_where_it_is() {
    let fixture = Fixture::new();
    let target = fixture.dir.path().join("elsewhere");
    std::fs::rename(fixture.projects(), &target).unwrap();
    std::os::unix::fs::symlink(&target, fixture.projects()).unwrap();
    let fixture = fixture.enabled();
    fixture.scan();
    assert_fixture_totals(&fixture.totals(), 0);
}

#[test]
fn a_disabled_source_is_not_read_again() {
    let fixture = Fixture::new().enabled();
    fixture.scan();
    let source = fixture.source();
    fixture
        .store
        .set_source_enabled(source.id, false, UtcMillis(2))
        .unwrap();
    fixture.append(SUBAGENT, &request_line("H", "2026-11-08T11:00:00.000Z"));
    assert_eq!(fixture.scan(), ScanReport::default());
    assert_fixture_totals(&fixture.totals(), 0);
}

#[test]
fn oversize_lines_are_skipped_with_an_issue_and_never_loop() {
    let fixture = Fixture::new().enabled();
    // Every fixture line is longer than 64 bytes, the longest a line may be here.
    let report = scan_all(&fixture.context(8), "manual").unwrap();
    assert_eq!(report.inserted, 0);
    assert!(report.issues >= 13);
    let checkpoints = fixture.store.checkpoints(fixture.source().id).unwrap();
    let session_len = std::fs::metadata(fixture.projects().join(SESSION))
        .unwrap()
        .len();
    assert_eq!(
        checkpoints[SESSION].offset, session_len,
        "skipped to the end"
    );
}

#[test]
fn small_chunks_give_the_same_result_as_one_read() {
    let fixture = Fixture::new().enabled();
    let report = scan_all(&fixture.context(1_024), "manual").unwrap();
    assert_eq!(report.inserted, 4);
    assert_fixture_totals(&fixture.totals(), 0);
}

#[test]
fn cancellation_stops_between_chunks_and_resumes_later() {
    let fixture = Fixture::new().enabled();
    fixture.cancel.store(true, Ordering::Relaxed);
    assert!(scan_all(&fixture.context(DEFAULT_CHUNK_BYTES), "manual").is_err());
    assert_eq!(fixture.totals().events, 0);
    fixture.cancel.store(false, Ordering::Relaxed);
    assert_eq!(fixture.scan().inserted, 4);
}

#[test]
fn reads_while_the_tool_keeps_appending() {
    let fixture = Fixture::new().enabled();
    let path = fixture.projects().join(SUBAGENT);
    let writer = std::thread::spawn(move || {
        let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
        for i in 0..200 {
            let line = request_line(&format!("W{i}"), "2026-11-08T13:00:00.000Z");
            // Two writes per line, so readers regularly see half-written lines.
            let (head, tail) = line.split_at(line.len() / 2);
            file.write_all(head.as_bytes()).unwrap();
            file.flush().unwrap();
            file.write_all(tail.as_bytes()).unwrap();
            file.flush().unwrap();
            if i % 20 == 0 {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    });
    while !writer.is_finished() {
        fixture.scan();
    }
    writer.join().unwrap();
    fixture.scan();
    assert_fixture_totals(&fixture.totals(), 200);
}

fn worker(fixture: &Fixture, watch: bool, changes: mpsc::Sender<u64>) -> IngestWorker {
    IngestWorker {
        store: Arc::new(Store::open(&fixture.dir.path().join("veyra.db")).unwrap()),
        registry: Arc::new(Registry::bundled().unwrap()),
        connectors: veyra_connectors::all().into(),
        env: fixture.env(),
        scratch: fixture.dir.path().join("snapshots"),
        config: WorkerConfig {
            periodic: Duration::from_hours(1),
            debounce: Duration::from_millis(100),
            watch,
            ..WorkerConfig::default()
        },
        on_change: Box::new(move |report| {
            let _ = changes.send(report.inserted);
        }),
    }
}

#[test]
fn the_worker_scans_at_startup_and_on_request() {
    let fixture = Fixture::new().enabled();
    let (sender, changes) = mpsc::channel();
    let handle = veyra_ingest::spawn(worker(&fixture, false, sender)).unwrap();
    assert_eq!(changes.recv_timeout(Duration::from_secs(20)).unwrap(), 4);
    fixture.append(SUBAGENT, &request_line("M", "2026-11-08T11:00:00.000Z"));
    handle.request_scan();
    assert_eq!(changes.recv_timeout(Duration::from_secs(20)).unwrap(), 1);
    let stopped = Instant::now();
    handle.shutdown();
    assert!(stopped.elapsed() < Duration::from_secs(5));
    assert_fixture_totals(&fixture.totals(), 1);
}

#[test]
fn the_worker_picks_up_changes_without_being_asked() {
    let fixture = Fixture::new().enabled();
    let (sender, changes) = mpsc::channel();
    let handle = veyra_ingest::spawn(worker(&fixture, true, sender)).unwrap();
    assert_eq!(changes.recv_timeout(Duration::from_secs(20)).unwrap(), 4);
    fixture.append(SUBAGENT, &request_line("N", "2026-11-08T11:00:00.000Z"));
    assert_eq!(changes.recv_timeout(Duration::from_secs(30)).unwrap(), 1);
    handle.shutdown();
}

#[test]
fn a_source_turned_off_during_a_scan_is_not_read_any_further() {
    let fixture = Fixture::new().enabled();
    let source = fixture.store.sources().unwrap().remove(0);
    // As if the user turned it off just after the scan had listed the sources.
    fixture
        .store
        .set_source_enabled(source.id, false, UtcMillis(2))
        .unwrap();
    let run = fixture.store.start_run("test", UtcMillis(2)).unwrap();
    let context = fixture.context(DEFAULT_CHUNK_BYTES);
    let report = scan_source(&context, &source, run).unwrap();
    assert_eq!((report.inserted, report.files_read), (0, 0));
    assert_eq!(fixture.totals().events, 0);
}

/// A connector whose parser has a defect.
struct Defective(Box<dyn SourceConnector>);

impl SourceConnector for Defective {
    fn descriptor(&self) -> &ConnectorDescriptor {
        self.0.descriptor()
    }

    fn default_roots(&self, env: &DiscoveryEnv) -> Vec<PathBuf> {
        self.0.default_roots(env)
    }

    fn is_source_file(&self, relative: &Path) -> bool {
        self.0.is_source_file(relative)
    }

    fn reading(&self, relative: &Path) -> Reading {
        self.0.reading(relative)
    }

    fn parse(&self, _: &FileContext<'_>, _: &[u8]) -> ParsedRecords {
        panic!("a defect in a parser")
    }
}

#[test]
fn a_panic_in_a_reader_fails_only_its_source() {
    let mut fixture = Fixture::new().enabled();
    let working = std::mem::take(&mut fixture.connectors);
    fixture.connectors = working
        .into_iter()
        .map(|connector| Box::new(Defective(connector)) as Box<dyn SourceConnector>)
        .collect();
    assert_eq!(fixture.scan().inserted, 0, "the scan itself ends normally");
    assert!(fixture.source().last_error.is_some());

    // Nothing was marked as read, so a repaired parser reads everything.
    fixture.connectors = veyra_connectors::all();
    fixture.scan();
    assert_fixture_totals(&fixture.totals(), 0);
    assert_eq!(fixture.source().last_error, None);
}

/// Throughput budget (ADR-023): at least 35,000 events per second end to end on one
/// large log, on a standard GitHub-hosted runner. Runners measure 39,000-49,000 per
/// attempt and differ by up to about 20% between runs (developer machines: about
/// 50,000-60,000). The budget sits about 15% below the slowest best-of-three result
/// measured (41,400), so it fails on real regressions rather than on slow hardware.
/// The best of three runs counts, so a transient stall does not fail it either.
/// Run with `cargo test -p veyra-ingest --release -- --ignored throughput --nocapture`.
#[test]
#[ignore = "performance budget; run in release mode"]
fn throughput() {
    let events: u64 = std::env::var("VEYRA_INGEST_EVENTS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100_000);
    let source = Fixture::new();
    let log = source.projects().join(SUBAGENT);
    let mut file =
        std::io::BufWriter::new(std::fs::OpenOptions::new().append(true).open(&log).unwrap());
    for i in 0..events {
        let (day, second) = (8 + i / 86_400, i % 86_400);
        let timestamp = format!(
            "2026-11-{day:02}T{:02}:{:02}:{:02}.000Z",
            second / 3_600,
            second / 60 % 60,
            second % 60
        );
        file.write_all(request_line(&format!("T{i}"), &timestamp).as_bytes())
            .unwrap();
    }
    drop(file);

    let mut best = 0.0_f64;
    for attempt in 1..=3 {
        let fixture = Fixture::new();
        std::fs::copy(&log, fixture.projects().join(SUBAGENT)).unwrap();
        let fixture = fixture.enabled();
        let started = Instant::now();
        let report = fixture.scan();
        let elapsed = started.elapsed();
        assert_eq!(report.inserted, events + 4);
        #[allow(clippy::cast_precision_loss, reason = "a rate for display")]
        let rate = report.inserted as f64 / elapsed.as_secs_f64();
        eprintln!(
            "attempt {attempt}: ingested {} events in {elapsed:?}: {rate:.0} events/s",
            report.inserted
        );
        best = best.max(rate);
    }
    assert!(
        best >= 35_000.0,
        "best ingest rate {best:.0} events/s is below 35,000"
    );
}

/// A registry that has never heard of `model`.
fn registry_without(model: &str) -> Registry {
    let (known, unknown) = (format!("\"{model}\""), "\"claude-other\"");
    let models = BUNDLED.models.replace(&known, unknown);
    let pricing: Vec<(&str, String)> = BUNDLED
        .pricing
        .iter()
        .map(|(file, text)| (*file, text.replace(&known, unknown)))
        .collect();
    let pricing: Vec<(&str, &str)> = pricing.iter().map(|(f, t)| (*f, t.as_str())).collect();
    Registry::parse(&Sources {
        models: &models,
        pricing: &pricing,
        ..BUNDLED
    })
    .unwrap()
}

/// Usage recorded before Veyra knew a model is attributed and priced once it does,
/// exactly as if it had been read with the new registry.
#[test]
fn a_registry_update_reprices_stored_usage() {
    let mut fixture = Fixture::new();
    fixture.registry = registry_without("claude-opus-5-5");
    let mut fixture = fixture.enabled();
    fixture.scan();
    let before = fixture.totals();
    assert!(before.events_unpriced > 0);

    fixture.registry = Registry::bundled().unwrap();
    let run = || reprice(&fixture.store, &fixture.registry, &fixture.cancel).unwrap();
    assert_eq!(run(), 4, "every event has a cost of the old catalogue");
    let expected = Fixture::new().enabled();
    expected.scan();
    assert_eq!(fixture.totals(), expected.totals());
    assert_eq!(fixture.totals().events_unpriced, 0);

    let version = fixture.store.data_version();
    assert_eq!(run(), 0, "done once per registry");
    assert_eq!(fixture.store.data_version(), version);
}
