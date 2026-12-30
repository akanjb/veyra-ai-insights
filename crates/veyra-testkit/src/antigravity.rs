//! Made-up Antigravity conversations. Their messages are binary, so they are written here,
//! by field number, instead of being kept as unreadable files.

use std::path::Path;

use rusqlite::{Connection, params};

/// Writes a protobuf message field by field.
#[derive(Debug, Clone, Default)]
pub struct Proto(Vec<u8>);

impl Proto {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn int(mut self, field: u64, value: u64) -> Self {
        self.varint(field << 3);
        self.varint(value);
        self
    }

    #[must_use]
    pub fn text(self, field: u64, value: &str) -> Self {
        self.with_bytes(field, value.as_bytes())
    }

    #[must_use]
    pub fn message(self, field: u64, value: &Self) -> Self {
        self.with_bytes(field, &value.0)
    }

    #[must_use]
    pub fn bytes(self) -> Vec<u8> {
        self.0
    }

    fn with_bytes(mut self, field: u64, value: &[u8]) -> Self {
        self.varint(field << 3 | 2);
        self.varint(value.len() as u64);
        self.0.extend_from_slice(value);
        self
    }

    fn varint(&mut self, mut value: u64) {
        while value > 0x7f {
            self.0.push(value.to_le_bytes()[0] | 0x80);
            value >>= 7;
        }
        self.0.push(value.to_le_bytes()[0]);
    }
}

/// 2026-11-09T09:00:00Z, when the made-up conversations begin.
const START: u64 = 1_794_214_800;

fn time(seconds: u64) -> Proto {
    Proto::new().int(1, seconds).int(2, 500_000_000)
}

/// The counts of one request, as Antigravity stores them: zeros are left out.
struct Request {
    response: &'static str,
    input: u64,
    cache_write: u64,
    cache_read: u64,
    thinking: u64,
    reply: u64,
    model: Option<&'static str>,
    label: Option<&'static str>,
    /// Seconds after [`START`], when the request itself holds its time.
    at: Option<u64>,
}

impl Request {
    fn message(&self) -> Vec<u8> {
        let counts = [
            (2, self.input),
            (3, self.thinking + self.reply),
            (4, self.cache_write),
            (5, self.cache_read),
            (9, self.thinking),
            (10, self.reply),
        ];
        // Field 1 is the number of the model, not a count.
        let usage = counts
            .into_iter()
            .filter(|(_, count)| *count > 0)
            .fold(Proto::new().int(1, 1016), |usage, (field, count)| {
                usage.int(field, count)
            })
            .text(11, self.response);
        let mut call = Proto::new()
            .text(2, "VEYRA-CANARY prompt")
            .message(4, &usage);
        if let Some(at) = self.at {
            call = call.message(9, &Proto::new().message(4, &time(START + at)));
        }
        if let Some(model) = self.model {
            call = call.text(19, model);
        }
        if let Some(label) = self.label {
            call = call.text(21, label);
        }
        Proto::new().message(1, &call).bytes()
    }
}

/// Creates one conversation database in WAL mode, as Antigravity keeps it.
fn conversation(path: &Path, folder: &str, parent: Option<&str>, requests: &[Request]) {
    let created = write_conversation(path, folder, parent, requests);
    created.unwrap_or_else(|e| panic!("cannot create {}: {e}", path.display()));
}

fn write_conversation(
    path: &Path,
    folder: &str,
    parent: Option<&str>,
    requests: &[Request],
) -> rusqlite::Result<()> {
    let mut about = Proto::new()
        .message(1, &Proto::new().text(1, folder))
        .message(2, &time(START));
    if let Some(parent) = parent {
        about = about.text(5, parent);
    }
    let db = Connection::open(path)?;
    db.execute_batch(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE trajectory_metadata_blob (id TEXT PRIMARY KEY, data BLOB);
         CREATE TABLE gen_metadata (idx INTEGER PRIMARY KEY, data BLOB, size INTEGER);
         CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER, status INTEGER,
             metadata BLOB, step_payload BLOB);
         INSERT INTO steps VALUES (0, 14, 3, NULL, CAST('VEYRA-CANARY question' AS BLOB));",
    )?;
    db.execute(
        "INSERT INTO trajectory_metadata_blob VALUES ('main', ?1)",
        [about.bytes()],
    )?;
    for (index, request) in (0_u64..).zip(requests) {
        let step = Proto::new()
            .message(1, &time(START + 60 * (index + 1)))
            .message(4, &Proto::new().text(3, "VEYRA-CANARY arguments"))
            .message(9, &Proto::new().text(11, request.response))
            .message(20, &Proto::new().int(3, index));
        db.execute(
            "INSERT INTO gen_metadata VALUES (?1, ?2, 0)",
            params![index.cast_signed(), request.message()],
        )?;
        db.execute(
            "INSERT INTO steps VALUES (?1, 15, 3, ?2, CAST('VEYRA-CANARY reply' AS BLOB))",
            params![index.cast_signed() + 1, step.bytes()],
        )?;
    }
    Ok(())
}

/// Fills `<gemini>/antigravity` (desktop app) and `<gemini>/antigravity-cli` (terminal) with
/// made-up conversations:
/// - `terminal.db`: a request dated by its step, one dated by itself with cached input, and
///   one that failed;
/// - `app.db`: two requests without a display name of the model;
/// - `copy.db`: a copy of `app.db` that went on with one request of its own.
///
/// # Panics
/// When a file cannot be written.
pub fn antigravity_conversations(gemini: &Path) {
    let folder = |app: &str| {
        let folder = gemini.join(app).join("conversations");
        std::fs::create_dir_all(&folder)
            .unwrap_or_else(|e| panic!("cannot create {}: {e}", folder.display()));
        folder
    };
    let request = |response, input, cache_read, thinking, reply| Request {
        response,
        input,
        cache_write: 0,
        cache_read,
        thinking,
        reply,
        model: Some("gemini-pro-default"),
        label: None,
        at: None,
    };

    let terminal = folder("antigravity-cli");
    let labelled = |label, request| Request {
        label: Some(label),
        ..request
    };
    conversation(
        &terminal.join("terminal.db"),
        "file:///home/dev/my%20shop",
        None,
        &[
            labelled(
                "Gemini 3.1 Pro (High)",
                request("resp-t1", 1_000, 0, 200, 100),
            ),
            Request {
                cache_write: 10,
                at: Some(90),
                model: None,
                ..labelled(
                    "Claude Sonnet 4.6 (Thinking)",
                    request("resp-t2", 200, 5_000, 30, 50),
                )
            },
            request("resp-t3", 0, 0, 0, 0),
        ],
    );
    let app = folder("antigravity");
    let first = || request("resp-a1", 400, 0, 0, 40);
    let second = || request("resp-a2", 50, 300, 5, 15);
    conversation(
        &app.join("app.db"),
        "file:///home/dev/api",
        None,
        &[first(), second()],
    );
    conversation(
        &app.join("copy.db"),
        "file:///home/dev/api",
        Some("app"),
        &[first(), second(), request("resp-c1", 70, 350, 0, 25)],
    );
    // Beside the databases, and never read.
    std::fs::write(app.join("older.pb"), b"VEYRA-CANARY older format")
        .unwrap_or_else(|e| panic!("cannot write older.pb: {e}"));
}
