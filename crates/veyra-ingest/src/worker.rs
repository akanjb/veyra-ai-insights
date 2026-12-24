//! The background ingest worker (FR-ING-07).
//!
//! One thread scans enabled sources at startup, shortly after their files change,
//! periodically and on request. File-system notifications are only a hint to scan
//! sooner: each scan compares files with their checkpoints, and the periodic scan
//! catches anything a watcher missed, so correctness never depends on notifications.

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
use crate::pipeline::{DEFAULT_CHUNK_BYTES, IngestContext, ScanReport, scan_all};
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
    FilesChanged,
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
            Self::FilesChanged => "FilesChanged",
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

/// Whether a changed path is a file one of the sources reads. SQLite writes the changes of
/// a live database to a log beside it, so that counts as the database.
fn is_source_change(
    path: &Path,
    sources: &[SourceRecord],
    connectors: &[Box<dyn SourceConnector>],
) -> bool {
    let mut under_a_root = false;
    for source in sources {
        let Ok(relative) = path.strip_prefix(&source.root) else {
            continue;
        };
        under_a_root = true;
        let name = relative.to_string_lossy();
        let file = Path::new(name.strip_suffix("-wal").unwrap_or(&name));
        if connectors
            .iter()
            .any(|c| c.descriptor().id.as_str() == source.connector_id && c.is_source_file(file))
        {
            return true;
        }
    }
    // Some systems report a path in another spelling than the root's. Better a scan too
    // many than a change missed.
    !under_a_root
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
        self.scan("startup", cancel);
        let mut next_periodic = Instant::now() + self.config.periodic;
        let mut pending_change: Option<Instant> = None;
        while !cancel.load(Ordering::Relaxed) {
            let wake = pending_change.map_or(next_periodic, |at| at.min(next_periodic));
            match commands.recv_timeout(wake.saturating_duration_since(Instant::now())) {
                Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(Command::FilesChanged) => {
                    pending_change.get_or_insert_with(|| Instant::now() + self.config.debounce);
                }
                Ok(Command::WatcherFailed) => {
                    watcher = self.watch(sender);
                    pending_change.get_or_insert_with(|| Instant::now() + self.config.debounce);
                }
                Ok(Command::Scan(trigger)) => self.scan(trigger, cancel),
                Ok(Command::SourcesChanged) => {
                    watcher = self.watch(sender);
                    self.scan("sources", cancel);
                }
                Err(RecvTimeoutError::Timeout) => {
                    let now = Instant::now();
                    if pending_change.is_some_and(|at| at <= now) {
                        pending_change = None;
                        self.scan("change", cancel);
                    }
                    if next_periodic <= now {
                        next_periodic = now + self.config.periodic;
                        self.discover();
                        // A watcher can stop without saying so.
                        watcher = self.watch(sender);
                        self.scan("periodic", cancel);
                        self.prune_runs();
                    }
                }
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
                let command = match result {
                    Ok(event) if event.need_rescan() => Command::FilesChanged,
                    Ok(event) => {
                        let relevant = event
                            .paths
                            .iter()
                            .any(|path| is_source_change(path, &sources, &connectors));
                        if !relevant {
                            return;
                        }
                        Command::FilesChanged
                    }
                    Err(_) => Command::WatcherFailed,
                };
                let _ = sender.send(command);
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

    fn scan(&self, trigger: &'static str, cancel: &AtomicBool) {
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
        let report = match scan_all(&context, trigger) {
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

    use veyra_domain::source::SourceRecord;
    use veyra_domain::time::UtcMillis;
    use veyra_store::Store;
    use veyra_testkit::TempDir;

    use super::is_source_change;

    #[test]
    fn only_changes_of_files_that_are_read_start_a_scan() {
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
        let starts = |path: &str| is_source_change(&root.join(path), &sources, &connectors);
        assert!(starts("opencode/opencode.db"));
        assert!(starts("opencode/opencode.db-wal"), "where changes go first");
        assert!(starts("codex/archived_sessions/rollout-x.jsonl"));
        assert!(!starts("opencode/opencode.db-shm"));
        assert!(!starts("opencode/log/today.log"));
        assert!(!starts("codex/history.jsonl"));
        // Reported in another spelling than the root's.
        assert!(is_source_change(
            Path::new("/elsewhere/x"),
            &sources,
            &connectors
        ));
    }
}
