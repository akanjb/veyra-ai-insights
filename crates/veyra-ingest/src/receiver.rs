//! The local OpenTelemetry receiver (ADR-038).
//!
//! - Off until the user turns it on; it then listens on 127.0.0.1 only.
//! - Accepts OTLP/HTTP JSON log exports at `/v1/logs`. Requests from web pages (with an
//!   `Origin` header) and requests naming another host (DNS rebinding) are refused.
//! - Each record goes to the connector whose tool reports that `service.name`; the
//!   connector reads the tool's documented usage attributes only. Records are never
//!   stored or logged, so prompt or tool content a tool may be set to send is dropped.
//! - Usage is normalised, priced and written exactly like usage read from files, with
//!   the same natural keys, so a request seen both ways is stored once.

use std::io::BufReader;
use std::net::TcpStream;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use veyra_domain::source::SourceConnector;
use veyra_domain::telemetry::{ReceiverStatus, TelemetryReceiver, TelemetryRecord};
use veyra_domain::time::UtcMillis;
use veyra_registry::Registry;
use veyra_store::{Store, StoreError};

use crate::ChangeListener;
use crate::http::{MAX_BODY, Request, Status, read_body, read_head, write_response};
use crate::listener::{LocalListener, Timed, accept, lock};
use crate::otlp::decode_logs;
use crate::push::{local_only, store_usage};

/// The standard OTLP/HTTP port.
pub const DEFAULT_PORT: u16 = 4318;
/// The OTLP/HTTP path of log exports.
const LOGS_PATH: &str = "/v1/logs";
/// What the paths of all OTLP/HTTP exports start with.
const OTLP_PATHS: &str = "/v1/";
/// How long a connection may take to send its whole request, and then to read the response.
const IO_TIMEOUT: Duration = Duration::from_secs(10);

/// Everything the receiver needs to turn records into stored usage.
pub struct ReceiverParts {
    pub store: Arc<Store>,
    pub registry: Arc<Registry>,
    pub connectors: Vec<Box<dyn SourceConnector>>,
    pub on_change: ChangeListener,
}

/// The receiver; dropping it stops listening.
pub struct Receiver {
    shared: Arc<Shared>,
    listener: LocalListener,
}

struct Shared {
    store: Arc<Store>,
    registry: Arc<Registry>,
    connectors: Vec<Box<dyn SourceConnector>>,
    on_change: Mutex<ChangeListener>,
    stats: Mutex<Stats>,
}

#[derive(Default)]
struct Stats {
    error: Option<String>,
    exports: u64,
    records: u64,
    last_received_at: Option<UtcMillis>,
    refusal: Option<String>,
}

impl Receiver {
    /// A stopped receiver for `port`; 0 lets the system choose one (tests).
    #[must_use]
    pub fn new(parts: ReceiverParts, port: u16) -> Self {
        Self {
            shared: Arc::new(Shared {
                store: parts.store,
                registry: parts.registry,
                connectors: parts.connectors,
                on_change: Mutex::new(parts.on_change),
                stats: Mutex::new(Stats::default()),
            }),
            listener: LocalListener::new(port),
        }
    }
}

impl TelemetryReceiver for Receiver {
    fn set_enabled(&self, enabled: bool) {
        let error = if enabled {
            let shared = Arc::clone(&self.shared);
            self.listener
                .start("veyra-otlp", move |listener, port, stop| {
                    // Connections are answered one at a time.
                    accept(listener, stop, |stream| {
                        // A request that makes it panic must not end the listening.
                        let handled =
                            catch_unwind(AssertUnwindSafe(|| handle(stream, &shared, port)));
                        if handled.is_err() {
                            log::error!("a telemetry export could not be handled");
                        }
                    });
                })
                .err()
        } else {
            self.listener.stop();
            None
        };
        lock(&self.shared.stats).error = error;
    }

    fn status(&self) -> ReceiverStatus {
        let stats = lock(&self.shared.stats);
        ReceiverStatus {
            listening: self.listener.is_listening(),
            endpoint: self.listener.endpoint(),
            error: stats.error.clone(),
            exports: stats.exports,
            records: stats.records,
            last_received_at: stats.last_received_at,
            refusal: stats.refusal.clone(),
        }
    }
}

fn handle(mut stream: TcpStream, shared: &Shared, port: u16) {
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let mut reader = BufReader::new(Timed::new(&stream, IO_TIMEOUT));
    let status = match read_head(&mut reader) {
        Ok(mut request) => {
            let status = match read_body(&mut reader, &request, MAX_BODY) {
                Ok(body) => {
                    request.body = body;
                    respond(&request, shared, port)
                }
                Err(status) => status,
            };
            // Anything on this computer can knock on the port. Only what a tool that
            // exports telemetry sent says something about that tool's settings.
            if request.path.starts_with(OTLP_PATHS) {
                shared.note(status);
            }
            status
        }
        Err(status) => status,
    };
    let _ = write_response(&mut stream, status);
}

/// Checks the request, then stores the usage it carries.
fn respond(request: &Request, shared: &Shared, port: u16) -> Status {
    if let Err(status) = check(request, port) {
        return status;
    }
    let Ok(records) = decode_logs(&request.body) else {
        return Status::new(400, "the body is not an OTLP JSON log export");
    };
    match shared.ingest(&records) {
        Ok(()) => Status::OK,
        // The exporter retries later.
        Err(_) => Status::new(503, "usage could not be stored; try again"),
    }
}

fn check(request: &Request, port: u16) -> Result<(), Status> {
    local_only(request, port)?;
    if request.path != LOGS_PATH {
        return Err(Status::new(
            404,
            "only OTLP log exports to /v1/logs are accepted",
        ));
    }
    if request.method != "POST" {
        return Err(Status::new(405, "use POST"));
    }
    if request
        .header("content-encoding")
        .is_some_and(|e| !e.eq_ignore_ascii_case("identity"))
    {
        return Err(Status::new(415, "turn off OTLP compression"));
    }
    let json = request.header("content-type").is_some_and(|t| {
        t.split(';')
            .next()
            .is_some_and(|t| t.trim().eq_ignore_ascii_case("application/json"))
    });
    if !json {
        return Err(Status::new(415, "send OTLP as http/json"));
    }
    Ok(())
}

impl Shared {
    /// Counts an accepted export, or keeps why one was refused so the user can fix
    /// the tool's settings.
    fn note(&self, answer: Status) {
        let mut stats = lock(&self.stats);
        if answer == Status::OK {
            stats.exports += 1;
            stats.refusal = None;
        } else {
            stats.refusal = Some(format!("{} (HTTP {})", answer.message, answer.code));
        }
    }

    /// Normalises, prices and stores the usage in `records`.
    fn ingest(&self, records: &[TelemetryRecord]) -> Result<(), StoreError> {
        let usage = records.iter().filter_map(|record| {
            let connector = self
                .connectors
                .iter()
                .find(|c| c.telemetry_service() == Some(record.service.as_str()))?;
            Some((connector.telemetry_usage(record)?, connector.descriptor()))
        });
        let (stored, report) =
            store_usage(&self.store, &self.registry, usage, Store::write_events)?;
        if stored == 0 {
            return Ok(());
        }
        {
            let mut stats = lock(&self.stats);
            stats.records += stored;
            stats.last_received_at = Some(UtcMillis::now());
        }
        if report.changed() {
            (lock(&self.on_change))(&report);
        }
        Ok(())
    }
}
