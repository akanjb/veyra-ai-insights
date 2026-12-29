//! The background ingest worker (FR-ING-07).
//!
//! One thread scans enabled sources at startup, shortly after their files change,
//! periodically and on request. File-system notifications are only a hint to read the
//! named files sooner: each read compares a file with its checkpoint, and the periodic
//! scan looks through every source and catches anything a watcher missed, so correctness
//! never depends on notifications.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use veyra_domain::source::{DiscoveryEnv, IngestControl, SourceConnector};
use veyra_domain::time::UtcMillis;
use veyra_registry::Registry;
use veyra_store::{SourceRecord, Store};

use crate::IngestError;
use crate::discovery::discover;
use crate::pipeline::{
    Changes, DEFAULT_CHUNK_BYTES, IngestContext, ScanReport, scan_all, scan_changes,
};
use crate::reprice::reprice;
use crate::snapshot::remove_leftovers;

/// How long closing Veyra waits for the worker.
const STOP_TIMEOUT: Duration = Duration::from_secs(4);
/// The pause before a worker that panicked starts again.
const RESTART_DELAY: Duration = Duration::from_secs(5);
/// How long run records are kept: 30 days.
const RUN_RETENTION_MS: i64 = 30 * 86_400_000;

/// Worker timing and resource settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerConfig {
    /// Interval of the safety-net scan (also re-runs discovery).
    pub periodic: Duration,
    /// Delay between the first change notification and the scan it triggers. Later
    /// notifications within the window join the same scan.
    pub debounce: Duration,
    pub chunk_bytes: u64,
    pub throttle: Option<Duration>,
    /// Whether to watch enabled roots for changes.
    pub watch: bool,
}

impl Default for WorkerConfig {
    fn default() -> Self {
        Self {
            periodic: Duration::from_mins(15),
            debounce: Duration::from_secs(2),
            chunk_bytes: DEFAULT_CHUNK_BYTES,
            throttle: None,
            watch: true,
        }
    }
}

/// Callback run after a scan that changed stored data.
pub type ChangeListener = Box<dyn Fn(&ScanReport) + Send>;

/// Everything the worker thread owns.
pub struct IngestWorker {
    pub store: Arc<Store>,
    pub registry: Arc<Registry>,
    pub connectors: Arc<[Box<dyn SourceConnector>]>,
    pub env: DiscoveryEnv,
    /// Veyra's own folder for short-lived copies of live databases. Used by nothing else.
    pub scratch: PathBuf,
    pub config: WorkerConfig,
    pub on_change: ChangeListener,
}

enum Command {
    Scan(&'static str),
    /// These files of sources changed: source id and path below its root.
    FilesChanged(Vec<(i64, String)>),
    /// Files changed, but not known which.
    SomethingChanged,
    /// Notifications were lost, so the files must be watched anew.
    WatcherFailed,
    SourcesChanged,
    Shutdown,
}

/// Controls a running worker. Dropping the handle stops the worker.
#[derive(Debug)]
pub struct IngestHandle {
    sender: Sender<Command>,
    cancel: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Scan(_) => "Scan",
            Self::FilesChanged(_) => "FilesChanged",
            Self::SomethingChanged => "SomethingChanged",
            Self::WatcherFailed => "WatcherFailed",
            Self::SourcesChanged => "SourcesChanged",
            Self::Shutdown => "Shutdown",
        })
    }
}

impl IngestHandle {
    /// Asks for a scan of every enabled source now.
    pub fn request_scan(&self) {
        let _ = self.sender.send(Command::Scan("manual"));
    }

    /// Tells the worker that sources were enabled or disabled: it re-watches the enabled
    /// roots and scans, so a newly enabled source is read at once.
    pub fn sources_changed(&self) {
        let _ = self.sender.send(Command::SourcesChanged);
    }

    /// Stops the worker, interrupting a scan between chunks, and waits for it to exit.
    pub fn shutdown(self) {
        self.stop();
    }

    /// Asks the worker to stop and waits until it has, but not longer than
    /// [`STOP_TIMEOUT`]: what it has not committed by then is read again at the next start.
    fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        let _ = self.sender.send(Command::Shutdown);
        let deadline = Instant::now() + STOP_TIMEOUT;
        while !self.thread.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl IngestControl for IngestHandle {
    fn request_scan(&self) {
        Self::request_scan(self);
    }

    fn sources_changed(&self) {
        Self::sources_changed(self);
    }

    fn stop(&self) {
        Self::stop(self);
    }
}

impl Drop for IngestHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Starts the worker thread. It discovers sources and scans the enabled ones at once.
///
/// # Errors
/// Returns the operating-system error if the thread cannot be created.
pub fn spawn(worker: IngestWorker) -> std::io::Result<IngestHandle> {
    let (sender, receiver) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let thread = std::thread::Builder::new()
        .name("veyra-ingest".to_owned())
        .spawn({
            let sender = sender.clone();
            let cancel = Arc::clone(&cancel);
            move || worker.run_supervised(&receiver, &sender, &cancel)
        })?;
    Ok(IngestHandle {
        sender,
        cancel,
        thread,
    })
}

/// What a change of a path means for the sources.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Change {
    /// None of them reads it.
    Irrelevant,
    /// A file that these sources read, as source id and path below the root.
    Files(Vec<(i64, String)>),
    /// It cannot be told.
    Unknown,
}

/// Which source files a changed path is. SQLite writes the changes of a live database to a
/// log beside it, so that counts as the database.
fn change_of(
    path: &Path,
    sources: &[SourceRecord],
    connectors: &[Box<dyn SourceConnector>],
) -> Change {
    let mut files = Vec::new();
    let mut under_a_root = false;
    for source in sources {
        let Ok(relative) = path.strip_prefix(&source.root) else {
            continue;
        };
        under_a_root = true;
        let name = relative.to_string_lossy().replace('\\', "/");
        let file = name.strip_suffix("-wal").unwrap_or(&name);
        if connectors.iter().any(|c| {
            c.descriptor().id.as_str() == source.connector_id && c.is_source_file(Path::new(file))
        }) {
            files.push((source.id, file.to_owned()));
        }
    }
    if !files.is_empty() {
        Change::Files(files)
    } else if under_a_root {
        Change::Irrelevant
    } else {
        // Some systems report a path in another spelling than the root's. Better a scan too
        // many than a change missed.
        Change::Unknown
    }
}

/// What a notification asks of the worker, if anything.
fn command_for(
    result: notify::Result<notify::Event>,
    sources: &[SourceRecord],
    connectors: &[Box<dyn SourceConnector>],
) -> Option<Command> {
    let Ok(event) = result else {
        return Some(Command::WatcherFailed);
    };
    if event.need_rescan() {
        return Some(Command::SomethingChanged);
    }
    let mut changed = Vec::new();
    for path in &event.paths {
        match change_of(path, sources, connectors) {
            Change::Irrelevant => {}
            Change::Files(files) => changed.extend(files),
            Change::Unknown => return Some(Command::SomethingChanged),
        }
    }
    (!changed.is_empty()).then_some(Command::FilesChanged(changed))
}

/// What the worker was asked to do and has not done yet. Requests that arrive while it is
/// busy are done together, once.
#[derive(Debug, Default)]
struct Pending {
    stop: bool,
    /// Watch the files anew.
    watch: bool,
    /// Look through every source now, for this reason.
    scan: Option<&'static str>,
    /// When the first change that is not read yet was noticed.
    changed_at: Option<Instant>,
    changes: Changes,
    /// Some of the changes are not in `changes`.
    unknown_changes: bool,
}

impl Pending {
    fn add(&mut self, command: Command, now: Instant) {
        match command {
            Command::Shutdown => self.stop = true,
            Command::Scan(trigger) => self.scan = Some(trigger),
            Command::SourcesChanged => {
                self.watch = true;
                self.scan = Some("sources");
            }
            Command::FilesChanged(files) => {
                self.changed_at.get_or_insert(now);
                for (source, path) in files {
                    self.changes.entry(source).or_default().insert(path);
                }
            }
            Command::SomethingChanged => {
                self.changed_at.get_or_insert(now);
                self.unknown_changes = true;
            }
            Command::WatcherFailed => {
                self.watch = true;
                self.changed_at.get_or_insert(now);
                self.unknown_changes = true;
            }
        }
    }

    /// Forgets the changes, for a scan that finds them itself.
    fn clear_changes(&mut self) {
        self.changed_at = None;
        self.changes.clear();
        self.unknown_changes = false;
    }
}

impl IngestWorker {
    /// Runs the worker, and starts it again if it panics, so usage keeps being read.
    fn run_supervised(
        self,
        commands: &Receiver<Command>,
        sender: &Sender<Command>,
        cancel: &AtomicBool,
    ) {
        remove_leftovers(&self.scratch);
        let run = || catch_unwind(AssertUnwindSafe(|| self.run(commands, sender, cancel)));
        while run().is_err() && !cancel.load(Ordering::Relaxed) {
            log::error!("reading sources stopped unexpectedly and starts again");
            std::thread::sleep(RESTART_DELAY);
        }
    }

    fn run(&self, commands: &Receiver<Command>, sender: &Sender<Command>, cancel: &AtomicBool) {
        self.discover();
        let mut watcher = self.watch(sender);
        self.reprice(cancel);
        self.scan("startup", None, cancel);
        let mut next_periodic = Instant::now() + self.config.periodic;
        let mut pending = Pending::default();
        while !cancel.load(Ordering::Relaxed) {
            let changes_due = pending.changed_at.map(|at| at + self.config.debounce);
            let wake = changes_due.map_or(next_periodic, |at| at.min(next_periodic));
            match commands.recv_timeout(wake.saturating_duration_since(Instant::now())) {
                Ok(command) => pending.add(command, Instant::now()),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            for command in commands.try_iter() {
                pending.add(command, Instant::now());
            }
            if pending.stop {
                break;
            }
            if std::mem::take(&mut pending.watch) {
                watcher = self.watch(sender);
            }
            let now = Instant::now();
            if next_periodic <= now {
                next_periodic = now + self.config.periodic;
                self.discover();
                // A watcher can stop without saying so.
                watcher = self.watch(sender);
                self.prune_runs();
                pending.scan.get_or_insert("periodic");
            }
            if let Some(trigger) = pending.scan.take() {
                pending.clear_changes();
                self.scan(trigger, None, cancel);
            } else if changes_due.is_some_and(|at| at <= now) {
                let done = std::mem::take(&mut pending);
                let known = (!done.unknown_changes).then_some(&done.changes);
                self.scan("change", known, cancel);
            }
        }
        drop(watcher);
    }

    fn discover(&self) {
        if let Err(error) = discover(&self.store, &self.connectors, &self.env) {
            log::error!("looking for sources failed: {error}");
        }
    }

    /// Forgets the runs that the health of the sources no longer looks at.
    fn prune_runs(&self) {
        if let Err(error) = self
            .store
            .prune_runs(UtcMillis(UtcMillis::now().0 - RUN_RETENTION_MS))
        {
            log::error!("deleting old run records failed: {error}");
        }
    }

    /// Watches the enabled roots. A change of a file that a source's connector reads
    /// requests a scan.
    fn watch(&self, sender: &Sender<Command>) -> Option<RecommendedWatcher> {
        if !self.config.watch {
            return None;
        }
        let sources: Vec<SourceRecord> = self
            .store
            .sources()
            .ok()?
            .into_iter()
            .filter(|s| s.enabled)
            .collect();
        let roots: Vec<PathBuf> = sources.iter().map(|s| PathBuf::from(&s.root)).collect();
        let (sender, connectors) = (sender.clone(), Arc::clone(&self.connectors));
        let mut watcher =
            notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
                if let Some(command) = command_for(result, &sources, &connectors) {
                    let _ = sender.send(command);
                }
            })
            .ok()?;
        for root in &roots {
            // A root that cannot be watched is still covered by the periodic scan.
            let _ = watcher.watch(root, RecursiveMode::Recursive);
        }
        Some(watcher)
    }

    /// Prices stored usage again after an update brought new prices or models. A failure
    /// leaves the old costs, and the next start tries again.
    fn reprice(&self, cancel: &AtomicBool) {
        if let Ok(updated) = reprice(&self.store, &self.registry, cancel)
            && updated > 0
        {
            (self.on_change)(&ScanReport {
                updated,
                ..ScanReport::default()
            });
        }
    }

    /// Reads the changed files, or looks through every source when they are not known.
    fn scan(&self, trigger: &'static str, changes: Option<&Changes>, cancel: &AtomicBool) {
        let context = IngestContext {
            store: &self.store,
            registry: &self.registry,
            connectors: &self.connectors,
            cancel,
            chunk_bytes: self.config.chunk_bytes,
            throttle: self.config.throttle,
            scratch: &self.scratch,
        };
        // Failures of one source are recorded on the run and the source by the pipeline.
        let scanned = match changes {
            Some(changes) => scan_changes(&context, trigger, changes),
            None => scan_all(&context, trigger),
        };
        let report = match scanned {
            Ok(report) => report,
            Err(IngestError::Cancelled) => return,
            Err(error) => {
                log::error!("reading sources failed: {error}");
                return;
            }
        };
        if report.changed() {
            (self.on_change)(&report);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Instant;

    use veyra_domain::source::SourceRecord;
    use veyra_domain::time::UtcMillis;
    use veyra_store::Store;
    use veyra_testkit::TempDir;

    use super::{Change, Command, Pending, change_of};

    #[test]
    fn only_changes_of_files_that_are_read_count() {
        let dir = TempDir::new("worker-changes");
        let store = Store::open(&dir.path().join("veyra.db")).unwrap();
        let connectors = veyra_connectors::all();
        let root = dir.path().join("root");
        let sources: Vec<SourceRecord> = ["opencode", "codex"]
            .into_iter()
            .map(|id| {
                let root = root.join(id);
                store
                    .register_source(id, root.to_str().unwrap(), UtcMillis(1))
                    .unwrap()
            })
            .collect();
        let change = |path: &str| change_of(&root.join(path), &sources, &connectors);
        let file =
            |source: usize, path: &str| Change::Files(vec![(sources[source].id, path.to_owned())]);
        assert_eq!(change("opencode/opencode.db"), file(0, "opencode.db"));
        assert_eq!(
            change("opencode/opencode.db-wal"),
            file(0, "opencode.db"),
            "where changes go first"
        );
        assert_eq!(
            change("codex/archived_sessions/rollout-x.jsonl"),
            file(1, "archived_sessions/rollout-x.jsonl")
        );
        for unread in [
            "opencode/opencode.db-shm",
            "opencode/log/today.log",
            "codex/history.jsonl",
        ] {
            assert_eq!(change(unread), Change::Irrelevant, "{unread}");
        }
        // Reported in another spelling than the root's.
        assert_eq!(
            change_of(Path::new("/elsewhere/x"), &sources, &connectors),
            Change::Unknown
        );
    }

    #[test]
    fn requests_that_arrive_while_a_scan_runs_are_done_together() {
        let now = Instant::now();
        let changed = |path: &str| Command::FilesChanged(vec![(1, path.to_owned())]);
        let mut pending = Pending::default();
        for command in [changed("a"), changed("b"), changed("a")] {
            pending.add(command, now);
        }
        assert_eq!(pending.changes[&1].len(), 2);
        assert_eq!(pending.changed_at, Some(now));
        assert!(!pending.unknown_changes);

        pending.add(Command::Scan("manual"), now);
        pending.add(Command::Scan("manual"), now);
        assert_eq!(pending.scan, Some("manual"), "one scan for both");
        pending.clear_changes();
        assert!(pending.changes.is_empty() && pending.changed_at.is_none());

        pending.add(Command::WatcherFailed, now);
        assert!(pending.watch && pending.unknown_changes);
    }
}
