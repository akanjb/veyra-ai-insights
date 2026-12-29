//! The ingest pipeline (ADR-023): scoped read → parse → normalise → price → commit.
//!
//! Each chunk of complete lines is committed in one transaction together with the file's
//! new checkpoint, so a crash or cancellation never loses or double-counts data: the next
//! run resumes from the last committed checkpoint and re-applies nothing twice.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::time::Duration;

use veyra_domain::connector::{Compression, DatabaseQuery, Reading, SIDE_FILE_MAX_BYTES, SideFile};
use veyra_domain::pricing::price_event;
use veyra_domain::source::{FileContext, ParseIssue, SourceConnector};
use veyra_domain::time::UtcMillis;
use veyra_registry::Registry;
use veyra_store::{
    FileCheckpoint, IngestBatch, PricedEvent, RunStats, SourceRecord, Store, StoredCheckpoint,
    WriteSummary,
};

use crate::IngestError;
use crate::fs::{FoundFile, ScopedFs};
use crate::normalize::normalize;
use crate::snapshot::database_rows;
use crate::tail::{self, HEAD_LEN, ReadPlan, Restart};
use crate::whole::read_whole;

/// Deepest directory level searched below a source root.
const MAX_DEPTH: usize = 4;

/// Default number of bytes read and committed per step.
pub const DEFAULT_CHUNK_BYTES: u64 = 8 * 1024 * 1024;

/// What the pipeline needs to run.
pub struct IngestContext<'a> {
    pub store: &'a Store,
    pub registry: &'a Registry,
    pub connectors: &'a [Box<dyn SourceConnector>],
    /// Checked between chunks; set to stop promptly (committed chunks are kept).
    pub cancel: &'a AtomicBool,
    pub chunk_bytes: u64,
    /// Optional pause after each committed chunk, to stay light on busy machines.
    pub throttle: Option<Duration>,
    /// Veyra's own folder for short-lived copies of live databases.
    pub scratch: &'a Path,
}

impl IngestContext<'_> {
    /// Refuses to read or store any more of a source once the scan is cancelled or the user
    /// turned the source off, also in the middle of a scan.
    fn check(&self, source_id: i64) -> Result<(), IngestError> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(IngestError::Cancelled);
        }
        if !self.store.is_source_enabled(source_id)? {
            return Err(IngestError::SourceDisabled);
        }
        Ok(())
    }
}

/// The files known to have changed: paths relative to the root, per source id.
pub type Changes = BTreeMap<i64, BTreeSet<String>>;

/// Totals of scanning one or more sources.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub sources: u64,
    pub files_seen: u64,
    pub files_read: u64,
    pub files_missing: u64,
    /// Files re-read from the start (truncated, replaced or parser changed).
    pub restarts: u64,
    pub lines: u64,
    pub inserted: u64,
    pub updated: u64,
    pub unchanged: u64,
    pub superseded: u64,
    /// Tool calls and outcomes added to stored events.
    pub tools: u64,
    pub issues: u64,
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

impl ScanReport {
    /// Whether stored data changed.
    #[must_use]
    pub const fn changed(&self) -> bool {
        self.inserted + self.updated + self.tools > 0
    }

    fn absorb(&mut self, other: &Self) {
        self.sources += other.sources;
        self.files_seen += other.files_seen;
        self.files_read += other.files_read;
        self.files_missing += other.files_missing;
        self.restarts += other.restarts;
        self.lines += other.lines;
        self.inserted += other.inserted;
        self.updated += other.updated;
        self.unchanged += other.unchanged;
        self.superseded += other.superseded;
        self.tools += other.tools;
        self.issues += other.issues;
    }

    fn record_write(&mut self, summary: WriteSummary) {
        self.inserted += count(summary.inserted);
        self.updated += count(summary.updated);
        self.unchanged += count(summary.unchanged);
        self.superseded += count(summary.superseded);
        self.tools += count(summary.tools);
    }

    const fn stats(&self) -> RunStats {
        RunStats {
            files_read: self.files_read,
            lines_read: self.lines,
            events_inserted: self.inserted,
            events_updated: self.updated,
            events_unchanged: self.unchanged + self.superseded,
            issues: self.issues,
        }
    }
}

/// Scans every enabled source once, recording the run and each source's outcome.
///
/// # Errors
/// Returns [`IngestError::Store`] when the database fails, or [`IngestError::Cancelled`].
/// Problems confined to one source are recorded on that source instead.
pub fn scan_all(context: &IngestContext<'_>, trigger: &str) -> Result<ScanReport, IngestError> {
    scan(context, trigger, None)
}

/// Reads only the files known to have changed, instead of looking through every source.
///
/// # Errors
/// As [`scan_all`].
pub fn scan_changes(
    context: &IngestContext<'_>,
    trigger: &str,
    changes: &Changes,
) -> Result<ScanReport, IngestError> {
    scan(context, trigger, Some(changes))
}

fn scan(
    context: &IngestContext<'_>,
    trigger: &str,
    changes: Option<&Changes>,
) -> Result<ScanReport, IngestError> {
    let mut total = ScanReport::default();
    let enabled: Vec<SourceRecord> = context
        .store
        .sources()?
        .into_iter()
        .filter(|s| s.enabled && changes.is_none_or(|c| c.contains_key(&s.id)))
        .collect();
    if enabled.is_empty() {
        return Ok(total);
    }
    let run_id = context.store.start_run(trigger, UtcMillis::now())?;
    let mut outcome = "ok";
    for source in &enabled {
        // A reader that panics on one source must not end the reading of all of them.
        let scanned = catch_unwind(AssertUnwindSafe(|| {
            let paths = changes.and_then(|c| c.get(&source.id));
            scan_files(context, source, run_id, paths)
        }));
        match scanned.unwrap_or(Err(IngestError::Panicked)) {
            Ok(report) => {
                total.absorb(&report);
                context
                    .store
                    .record_scan(source.id, UtcMillis::now(), None)?;
            }
            Err(IngestError::Cancelled) => {
                outcome = "cancelled";
                break;
            }
            Err(IngestError::Store(error)) if !error.is_about_data() => {
                let _ = context
                    .store
                    .finish_run(run_id, total.stats(), "failed", UtcMillis::now());
                return Err(IngestError::Store(error));
            }
            Err(error) => {
                outcome = "partial";
                context
                    .store
                    .record_scan(source.id, UtcMillis::now(), Some(&error.to_string()))?;
            }
        }
    }
    context
        .store
        .finish_run(run_id, total.stats(), outcome, UtcMillis::now())?;
    if outcome == "cancelled" {
        return Err(IngestError::Cancelled);
    }
    Ok(total)
}

/// Reads one source's new data. Disabled sources are never touched.
///
/// # Errors
/// Returns [`IngestError`] when the root is missing, the connector is unknown, the
/// database fails or the scan is cancelled. Unreadable files are counted as issues.
pub fn scan_source(
    context: &IngestContext<'_>,
    source: &SourceRecord,
    run_id: i64,
) -> Result<ScanReport, IngestError> {
    scan_files(context, source, run_id, None)
}

/// [`scan_source`], for the `changed` files only when they are given.
fn scan_files(
    context: &IngestContext<'_>,
    source: &SourceRecord,
    run_id: i64,
    changed: Option<&BTreeSet<String>>,
) -> Result<ScanReport, IngestError> {
    let mut report = ScanReport::default();
    if !source.enabled {
        return Ok(report);
    }
    let connector = context
        .connectors
        .iter()
        .find(|c| c.descriptor().id.as_str() == source.connector_id)
        .ok_or_else(|| IngestError::UnknownConnector(source.connector_id.clone()))?;
    let fs = ScopedFs::new(Path::new(&source.root))?;
    let accept = |relative: &Path| connector.is_source_file(relative);
    let known = match changed {
        Some(paths) => changed_files(context.store, &fs, &accept, source.id, paths)?,
        None => None,
    };
    let (files, checkpoints) = if let Some(known) = known {
        known
    } else {
        let files = fs.find_files(MAX_DEPTH, &accept);
        let present: HashSet<String> = files.iter().map(|f| f.relative.clone()).collect();
        report.files_missing = count(context.store.mark_missing_files(source.id, &present)?);
        (files, context.store.checkpoints(source.id)?)
    };
    report.sources = 1;
    report.files_seen = count(files.len());
    for file in &files {
        let reader = FileReader {
            context,
            fs: &fs,
            connector: connector.as_ref(),
            source_id: source.id,
            run_id,
            file,
            side_files: OnceLock::new(),
        };
        let read = context
            .check(source.id)
            .and_then(|()| reader.read(checkpoints.get(&file.relative), &mut report));
        if let Err(error) = read {
            if matches!(error, IngestError::SourceDisabled) {
                break; // What was stored before stays.
            }
            let Some(kind) = error.file_issue() else {
                return Err(error);
            };
            report.issues += 1;
            let issue = ParseIssue { kind, offset: 0 };
            context
                .store
                .record_issues(run_id, source.id, &file.relative, &[issue])?;
        }
    }
    Ok(report)
}

/// Files to read, and the checkpoints of those read before.
type FilesToRead = (Vec<FoundFile>, HashMap<String, StoredCheckpoint>);

/// The changed files with their checkpoints. `None` when one of them has gone or come
/// back: then the whole source is looked through, which also notes missing files.
fn changed_files(
    store: &Store,
    fs: &ScopedFs,
    accept: &dyn Fn(&Path) -> bool,
    source_id: i64,
    paths: &BTreeSet<String>,
) -> Result<Option<FilesToRead>, IngestError> {
    let mut files = Vec::with_capacity(paths.len());
    let mut checkpoints = HashMap::new();
    for path in paths {
        let Some(file) = fs.find_file(path, MAX_DEPTH, accept) else {
            return Ok(None);
        };
        if let Some(checkpoint) = store.checkpoint(source_id, path)? {
            if checkpoint.missing {
                return Ok(None);
            }
            checkpoints.insert(path.clone(), checkpoint);
        }
        files.push(file);
    }
    Ok(Some((files, checkpoints)))
}

/// The side files a connector asked for that exist and can be read (at most
/// [`SIDE_FILE_MAX_BYTES`] each).
fn side_files(fs: &ScopedFs, connector: &dyn SourceConnector, relative: &str) -> Vec<SideFile> {
    connector
        .side_files(Path::new(relative))
        .into_iter()
        .filter_map(|path| {
            let bytes = fs.read_at(path.to_str()?, 0, SIDE_FILE_MAX_BYTES).ok()?;
            Some(SideFile {
                relative: path,
                bytes,
            })
        })
        .collect()
}

/// The longest line read, as a multiple of the chunk size. A longer one is skipped.
const LONGEST_LINE_CHUNKS: u64 = 8;

/// How far an append-only file has been read.
struct Position {
    /// The end of the last complete line.
    offset: u64,
    /// Fingerprint of the first bytes, and how many it covers.
    head: (i64, u32),
    /// What the parser remembers of the lines before `offset`.
    state: Option<String>,
}

/// Reads one file, as its connector declares, from its checkpoint.
struct FileReader<'r, 'c> {
    context: &'r IngestContext<'c>,
    fs: &'r ScopedFs,
    connector: &'r dyn SourceConnector,
    source_id: i64,
    run_id: i64,
    file: &'r FoundFile,
    /// Read with the first data that is parsed: most files a scan looks at are unchanged.
    side_files: OnceLock<Vec<SideFile>>,
}

/// What one run of complete lines produces, committed as one transaction.
struct Step {
    batch: IngestBatch,
    issues: Vec<ParseIssue>,
    lines: u64,
}

impl FileReader<'_, '_> {
    fn read(
        &self,
        checkpoint: Option<&StoredCheckpoint>,
        report: &mut ScanReport,
    ) -> Result<(), IngestError> {
        match self.connector.reading(Path::new(&self.file.relative)) {
            Reading::AppendLines => self.read_lines(checkpoint, report),
            Reading::WholeFile(compression) => self.read_whole(compression, checkpoint, report),
            Reading::Database(queries) => self.read_database(queries, checkpoint, report),
        }
    }

    /// Re-reads the whole file when it changed since the last read.
    fn read_whole(
        &self,
        compression: Compression,
        checkpoint: Option<&StoredCheckpoint>,
        report: &mut ScanReport,
    ) -> Result<(), IngestError> {
        let version = (self.file.len, self.file.modified);
        if tail::unchanged(version, checkpoint, self.parser_version()) {
            return Ok(());
        }
        let data = match read_whole(self.fs, &self.file.relative, compression) {
            Ok(data) => data,
            // Recorded like a read, so it is not tried again until the file changes.
            Err(IngestError::Oversize(_)) => {
                let issue = ParseIssue {
                    kind: "oversize-file",
                    offset: 0,
                };
                return self.commit_all(vec![issue], None, version, checkpoint, report);
            }
            Err(error) => return Err(error),
        };
        // The last line of a log that is being written may be incomplete. It is read with the
        // change that completes it.
        let data = if is_json_lines(&self.file.relative) {
            tail::complete_lines(&data).0
        } else {
            &data
        };
        self.commit_all(Vec::new(), Some(data), version, checkpoint, report)
    }

    /// Re-reads the database through a snapshot when it or its write-ahead log changed.
    fn read_database(
        &self,
        queries: &[DatabaseQuery],
        checkpoint: Option<&StoredCheckpoint>,
        report: &mut ScanReport,
    ) -> Result<(), IngestError> {
        // An empty log holds no changes (opening the database may leave one behind);
        // emptying a log means writing its changes into the database file, which shows.
        let wal = self
            .fs
            .stat(&format!("{}-wal", self.file.relative))?
            .filter(|(len, _)| *len > 0);
        let version = match wal {
            Some((len, modified)) => (self.file.len + len, self.file.modified.max(modified)),
            None => (self.file.len, self.file.modified),
        };
        if tail::unchanged(version, checkpoint, self.parser_version()) {
            return Ok(());
        }
        let path = self.fs.verified_path(&self.file.relative)?;
        let rows = database_rows(&path, queries, self.context.scratch)?;
        self.commit_all(Vec::new(), Some(&rows), version, checkpoint, report)
    }

    /// Parses complete content, if it could be read, in one step, committed with `issues` and
    /// a checkpoint recording the content's `(size, modified)` version.
    fn commit_all(
        &self,
        issues: Vec<ParseIssue>,
        data: Option<&[u8]>,
        (size, modified): (u64, Option<UtcMillis>),
        checkpoint: Option<&StoredCheckpoint>,
        report: &mut ScanReport,
    ) -> Result<(), IngestError> {
        if checkpoint.is_some() {
            report.restarts += 1;
        }
        report.files_read += 1;
        let mut step = Step {
            batch: IngestBatch::default(),
            issues,
            lines: 0,
        };
        if let Some(data) = data {
            self.parse(data, 0, None, &mut step);
        }
        step.batch.checkpoint = Some(FileCheckpoint {
            source_id: self.source_id,
            path: self.file.relative.clone(),
            size,
            modified_at: modified,
            offset: size,
            head_hash: tail::fingerprint(&[]),
            head_len: 0,
            parser_version: self.parser_version(),
            parser_state: None,
        });
        self.commit(&step, report)
    }

    fn parser_version(&self) -> u32 {
        self.connector.descriptor().parser_version
    }

    /// Reads an append-only file from the checkpoint to the last complete line. A helper thread reads,
    /// parses, normalises and prices the next chunk while this thread commits the
    /// previous one; steps are committed strictly in file order.
    fn read_lines(
        &self,
        checkpoint: Option<&StoredCheckpoint>,
        report: &mut ScanReport,
    ) -> Result<(), IngestError> {
        let parser_version = self.parser_version();
        let mut failure = None;
        let (plan, restart) = tail::plan(self.file, checkpoint, parser_version, |len| {
            match self.head(len) {
                Ok((hash, read)) => (read == len).then_some(hash),
                Err(error) => {
                    failure = Some(error);
                    None
                }
            }
        });
        if let Some(error) = failure {
            return Err(error); // Tried again with the next scan.
        }
        let offset = match (plan, checkpoint) {
            (ReadPlan::From(offset), _) => offset,
            (ReadPlan::Refresh, Some(stored)) => return self.refresh(stored),
            _ => return Ok(()),
        };
        if !matches!(restart, None | Some(Restart::New)) {
            report.restarts += 1;
        }
        let (head, state) = match (restart, checkpoint) {
            (None, Some(stored)) => (
                (stored.head_hash, stored.head_len),
                stored.parser_state.clone(),
            ),
            _ => ((tail::fingerprint(&[]), 0), None),
        };
        let position = Position {
            offset,
            head,
            state,
        };
        report.files_read += 1;
        std::thread::scope(|scope| {
            let (sender, receiver) = mpsc::sync_channel(1);
            scope.spawn(move || self.produce(position, &sender));
            let mut outcome = Ok(());
            let mut steps = 0;
            for step in &receiver {
                steps += 1;
                if let Err(error) = step.and_then(|step| self.commit(&step, report)) {
                    outcome = Err(error);
                    break;
                }
            }
            // A producer still running stops at its next send.
            drop(receiver);
            match (steps, restart, checkpoint) {
                // Only a line that is still being written: read when the file changes.
                (0, None, Some(stored)) => self.refresh(stored),
                _ => outcome,
            }
        })
    }

    /// Notes the file's present size and modification time beside what was read before.
    fn refresh(&self, stored: &StoredCheckpoint) -> Result<(), IngestError> {
        self.context.check(self.source_id)?;
        let batch = IngestBatch {
            checkpoint: Some(FileCheckpoint {
                source_id: self.source_id,
                path: self.file.relative.clone(),
                size: self.file.len,
                modified_at: self.file.modified,
                offset: stored.offset,
                head_hash: stored.head_hash,
                head_len: stored.head_len,
                parser_version: stored.parser_version,
                parser_state: stored.parser_state.clone(),
            }),
            ..IngestBatch::default()
        };
        self.context.store.commit(&batch, UtcMillis::now())?;
        Ok(())
    }

    /// Produces steps until the last complete line, an error or cancellation.
    fn produce(&self, mut position: Position, steps: &SyncSender<Result<Step, IngestError>>) {
        let chunk = self.context.chunk_bytes.max(1);
        loop {
            match self.next_step(&mut position, chunk) {
                Ok(Some((step, at_end))) => {
                    if steps.send(Ok(step)).is_err() || at_end {
                        return;
                    }
                }
                Ok(None) => return,
                Err(error) => {
                    let _ = steps.send(Err(error));
                    return;
                }
            }
        }
    }

    /// Reads and prepares the next step; `None` when no complete line remains. Also
    /// returns whether the end of the file was reached.
    fn next_step(
        &self,
        position: &mut Position,
        chunk: u64,
    ) -> Result<Option<(Step, bool)>, IngestError> {
        self.context.check(self.source_id)?;
        let start = position.offset;
        let (buffer, at_end) = self.read_lines_at(start, chunk)?;
        let (lines, consumed) = tail::complete_lines(&buffer);
        let mut step = Step {
            batch: IngestBatch::default(),
            issues: Vec::new(),
            lines: 0,
        };
        let next = if consumed > 0 {
            position.state = self.parse(lines, start, position.state.as_deref(), &mut step);
            start + count(consumed)
        } else if at_end {
            return Ok(None); // Only a partial line remains; it is read once complete.
        } else {
            step.issues.push(ParseIssue {
                kind: "oversize-line",
                offset: start,
            });
            match self.next_line_start(start + count(buffer.len()), chunk)? {
                Some(next) => next,
                None => return Ok(None),
            }
        };
        if position.head.1 != head_len_at(next) {
            position.head = self.head(head_len_at(next))?;
        }
        step.batch.checkpoint = Some(FileCheckpoint {
            source_id: self.source_id,
            path: self.file.relative.clone(),
            size: self.file.len.max(next),
            modified_at: self.file.modified,
            offset: next,
            head_hash: position.head.0,
            head_len: position.head.1,
            parser_version: self.parser_version(),
            parser_state: position.state.clone(),
        });
        position.offset = next;
        Ok(Some((step, at_end)))
    }

    /// The bytes from `start` that hold at least one complete line, if a line that is not
    /// too long starts there, and whether they reach the end of the file.
    fn read_lines_at(&self, start: u64, chunk: u64) -> Result<(Vec<u8>, bool), IngestError> {
        let longest = chunk.saturating_mul(LONGEST_LINE_CHUNKS);
        let mut size = chunk;
        loop {
            let buffer = self.fs.read_at(&self.file.relative, start, size)?;
            let at_end = count(buffer.len()) < size;
            if at_end || size >= longest || buffer.contains(&b'\n') {
                return Ok((buffer, at_end));
            }
            size = size.saturating_mul(2).min(longest);
        }
    }

    /// Commits a step: its events, tool outcomes and checkpoint in one transaction.
    fn commit(&self, step: &Step, report: &mut ScanReport) -> Result<(), IngestError> {
        self.context.check(self.source_id)?;
        report.lines += step.lines;
        report.record_write(self.context.store.commit(&step.batch, UtcMillis::now())?);
        report.issues += count(step.issues.len());
        self.context.store.record_issues(
            self.run_id,
            self.source_id,
            &self.file.relative,
            &step.issues,
        )?;
        if let Some(pause) = self.context.throttle {
            std::thread::sleep(pause);
        }
        Ok(())
    }

    /// Parses complete lines, normalising and pricing every usage record. Returns what the
    /// parser needs to read the lines that follow.
    fn parse(
        &self,
        lines: &[u8],
        base_offset: u64,
        state: Option<&str>,
        step: &mut Step,
    ) -> Option<String> {
        let descriptor = self.connector.descriptor();
        let file_context = FileContext {
            root: self.fs.root(),
            relative: Path::new(&self.file.relative),
            base_offset,
            side_files: self
                .side_files
                .get_or_init(|| side_files(self.fs, self.connector, &self.file.relative)),
            state,
        };
        let parsed = self.connector.parse(&file_context, lines);
        step.lines = parsed.lines;
        step.issues.extend(parsed.issues);
        step.batch.tool_outcomes = parsed.tool_outcomes;
        let registry = self.context.registry;
        for raw in parsed.usage {
            match normalize(&raw, descriptor, registry) {
                Ok(event) => {
                    let cost = price_event(&event, registry.catalog());
                    step.batch.events.push(PricedEvent {
                        event,
                        cost,
                        precedence: raw.precedence,
                        tool_calls: raw.tool_calls,
                    });
                }
                Err(_) => step.issues.push(ParseIssue {
                    kind: "invalid-record",
                    offset: base_offset,
                }),
            }
        }
        parsed.state
    }

    /// Fingerprint of the file's first `len` bytes, and how many bytes were hashed.
    fn head(&self, len: u32) -> Result<(i64, u32), IngestError> {
        let bytes = self.fs.read_at(&self.file.relative, 0, u64::from(len))?;
        let read = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        Ok((tail::fingerprint(&bytes), read))
    }

    /// The offset just past the next newline at or after `from`, if there is one.
    fn next_line_start(&self, mut from: u64, chunk: u64) -> Result<Option<u64>, IngestError> {
        loop {
            let buffer = self.fs.read_at(&self.file.relative, from, chunk)?;
            if let Some(index) = buffer.iter().position(|byte| *byte == b'\n') {
                return Ok(Some(from + count(index) + 1));
            }
            if count(buffer.len()) < chunk {
                return Ok(None);
            }
            from += count(buffer.len());
        }
    }
}

/// Whether a file holds one JSON object per line, rather than one document.
fn is_json_lines(relative: &str) -> bool {
    let name = Path::new(relative);
    let inner = match name.extension() {
        Some(extension) if extension.eq_ignore_ascii_case("zst") => {
            Path::new(name.file_stem().unwrap_or_default())
        }
        _ => name,
    };
    inner
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("jsonl"))
}

/// How many leading bytes are fingerprinted once `offset` bytes have been read.
fn head_len_at(offset: u64) -> u32 {
    u32::try_from(offset.min(HEAD_LEN)).unwrap_or(u32::MAX)
}
