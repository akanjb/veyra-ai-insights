//! Starts the data services: the database in the local app-data directory and the
//! background ingest worker. Failures are attached to the API, which then reports them
//! through every data command instead of preventing the window from opening.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, Runtime};
use veyra_app::dto::{DataChanged, StartProblem};
use veyra_app::events::DATA_CHANGED;
use veyra_app::{Api, AppControl, DataServices, DisplayNames, Question, Recovery, StartFailure};
use veyra_domain::time::UtcMillis;
use veyra_ingest::{
    ChangeListener, DEFAULT_PORT, ImportParts, Importer, IngestWorker, PROXY_PORT, Proxy,
    ProxyParts, Receiver, ReceiverParts, WorkerConfig, discovery_env,
};
use veyra_registry::Registry;
use veyra_store::{BackupFolder, Storage, Store, StoreError};

use crate::files::{self, Dialogs};
use crate::instance::{self, LockError};
use crate::logging;

/// File name of the database inside the local app-data directory.
const DATABASE: &str = "veyra.db";
/// The backup folder inside the local app-data directory (ADR-033).
const BACKUPS: &str = "backups";
/// Where problems are logged.
const LOGS: &str = "logs";
/// Short-lived copies of the databases of other applications (ADR-015).
const SNAPSHOTS: &str = "snapshots";
/// The first daily backup lets the window open first, but also happens when Veyra is only
/// used for a few minutes at a time; then it is checked hourly.
const FIRST_BACKUP_DELAY: Duration = Duration::from_mins(1);
const BACKUP_CHECK: Duration = Duration::from_hours(1);

/// Restarts the application (to apply a restored backup) and asks the user natively.
struct Shell<R: Runtime>(AppHandle<R>);

impl<R: Runtime> AppControl for Shell<R> {
    fn restart(&self) {
        self.0.request_restart();
    }

    fn confirm(&self, question: &Question) -> bool {
        files::confirm(&self.0, question)
    }
}

/// Tells the dashboard that stored usage changed. Nothing is listening before the
/// dashboard loads; the next change re-emits.
fn notify_changes<R: Runtime>(app: &AppHandle<R>) -> ChangeListener {
    let emitter = app.clone();
    Box::new(move |report| {
        let payload = DataChanged {
            inserted: report.inserted,
            updated: report.updated,
        };
        let _ = emitter.emit(DATA_CHANGED, payload);
    })
}

/// Takes a backup once a day, in the background.
fn back_up_daily(storage: Arc<Storage>) -> Result<(), String> {
    std::thread::Builder::new()
        .name("veyra-backups".to_owned())
        .spawn(move || {
            std::thread::sleep(FIRST_BACKUP_DELAY);
            loop {
                if let Err(error) = storage.back_up_daily(UtcMillis::now()) {
                    log::error!("the daily backup failed: {error}");
                }
                std::thread::sleep(BACKUP_CHECK);
            }
        })
        .map(drop)
        .map_err(|e| format!("cannot start daily backups: {e}"))
}

/// Opens the database, starts ingestion and attaches both to the API, on a thread of its
/// own: a restore or an update of a large database takes a while, and the window must stay
/// usable meanwhile.
pub fn start<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    let started = std::thread::Builder::new()
        .name("veyra-start".to_owned())
        .spawn(move || {
            let opened = catch_unwind(AssertUnwindSafe(|| open(&handle)));
            let services = opened.unwrap_or_else(|_| Err(failure("starting panicked")));
            handle.state::<Api>().attach(services);
        });
    if let Err(error) = started {
        let reason = format!("cannot start a thread: {error}");
        app.state::<Api>().attach(Err(failure(&reason)));
    }
}

/// A failure that nothing in Veyra can recover from.
fn failure(details: &str) -> StartFailure {
    StartFailure {
        problem: StartProblem::Other,
        details: details.to_owned(),
        recovery: None,
    }
}

/// The app-data directory: local, not roaming, because the database is per device and can
/// be large. Only the user can read it, as it holds project folders and backups.
fn data_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("no app-data directory: {e}"))?;
    // The error leaves out the path, which can name the user.
    veyra_ingest::create_private_dir(&dir)
        .map_err(|e| format!("cannot create the app-data directory: {e}"))?;
    Ok(dir)
}

/// Takes the database for this process and opens it. A failure comes with what can still be
/// done about it.
fn open_store<R: Runtime>(app: &AppHandle<R>, dir: &Path) -> Result<Arc<Store>, StartFailure> {
    match instance::lock(dir) {
        // Kept until the process ends.
        Ok(lock) => {
            app.manage(lock);
        }
        Err(LockError::Held) => {
            return Err(StartFailure {
                problem: StartProblem::AlreadyRunning,
                ..failure("another copy of Veyra is running")
            });
        }
        // Some file systems have no locks; one copy still works there.
        Err(LockError::Io(error)) => log::warn!("cannot lock the database: {error}"),
    }
    let database = dir.join(DATABASE);
    Store::open_installed(&database)
        .map(Arc::new)
        .map_err(|error| StartFailure {
            problem: match &error {
                StoreError::SchemaTooNew { .. } => StartProblem::NewerVersion,
                error if error.is_damage() => StartProblem::Damaged,
                _ => StartProblem::Other,
            },
            details: format!("cannot open the database: {error}"),
            recovery: Some(Recovery {
                backups: Arc::new(BackupFolder::new(database, dir.join(BACKUPS))),
                control: Box::new(Shell(app.clone())),
            }),
        })
}

fn open<R: Runtime>(app: &AppHandle<R>) -> Result<DataServices, StartFailure> {
    let dir = data_dir(app).map_err(|e| failure(&e))?;
    match logging::start(dir.join(LOGS), app.path().home_dir().ok()) {
        Ok(path) => app.state::<Api>().set_log_file(path),
        Err(error) => eprintln!("veyra: no log: {error}"),
    }
    let store = open_store(app, &dir)?;
    services(app, store, &dir).map_err(|e| failure(&e))
}

/// Everything that works on the opened database.
fn services<R: Runtime>(
    app: &AppHandle<R>,
    store: Arc<Store>,
    dir: &Path,
) -> Result<DataServices, String> {
    let database = dir.join(DATABASE);
    let storage = Arc::new(Storage::new(
        Arc::clone(&store),
        database,
        dir.join(BACKUPS),
    ));
    back_up_daily(Arc::clone(&storage))?;
    let registry = Arc::new(Registry::bundled().map_err(|e| e.to_string())?);
    let env = discovery_env();
    let connectors = veyra_connectors::for_env(&env);
    let descriptors: Vec<_> = connectors.iter().map(|c| c.descriptor().clone()).collect();
    let applications: Vec<_> = descriptors
        .iter()
        .cloned()
        .chain(veyra_connectors::capture::descriptors())
        .chain(veyra_connectors::exports::descriptors())
        .collect();
    let names = DisplayNames::new(
        registry.provider_names(),
        registry.model_names(),
        &applications,
    );
    let catalog = Arc::new(registry.catalog().clone());
    // Off until the user turns it on; the API applies the kept choice when attached.
    let telemetry = Receiver::new(
        ReceiverParts {
            store: Arc::clone(&store),
            registry: Arc::clone(&registry),
            connectors: veyra_connectors::all(),
            on_change: notify_changes(app),
        },
        DEFAULT_PORT,
    );
    let proxy = Proxy::new(
        ProxyParts {
            store: Arc::clone(&store),
            registry: Arc::clone(&registry),
            routes: veyra_connectors::capture::all(),
            on_change: notify_changes(app),
        },
        PROXY_PORT,
    );
    let importer = Importer::new(ImportParts {
        store: Arc::clone(&store),
        registry: Arc::clone(&registry),
        importers: veyra_connectors::exports::all(),
        on_change: notify_changes(app),
    });
    let worker = IngestWorker {
        store: Arc::clone(&store),
        registry,
        connectors: connectors.into(),
        env,
        scratch: dir.join(SNAPSHOTS),
        config: WorkerConfig::default(),
        on_change: notify_changes(app),
    };
    let ingest = veyra_ingest::spawn(worker).map_err(|e| format!("cannot start ingestion: {e}"))?;
    Ok(DataServices {
        sources: Arc::clone(&store) as _,
        projects: Arc::clone(&store) as _,
        billing: Arc::clone(&store) as _,
        settings: Arc::clone(&store) as _,
        audit: Arc::clone(&store) as _,
        storage,
        analytics: store,
        catalog,
        connectors: descriptors,
        names,
        ingest: Box::new(ingest),
        telemetry: Box::new(telemetry),
        proxy: Box::new(proxy),
        capture_routes: veyra_connectors::capture::all(),
        importer: Box::new(importer),
        files: Box::new(Dialogs { app: app.clone() }),
        picker: Box::new(Dialogs { app: app.clone() }),
        control: Box::new(Shell(app.clone())),
    })
}
