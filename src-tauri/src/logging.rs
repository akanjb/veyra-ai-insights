//! The problem log: `logs/veyra.log` in the app-data directory, with one older file kept.
//!
//! Only Veyra's own messages are written. They name no file, project or usage; other
//! libraries' messages might, so they are left out. A release build has no console, so
//! this file is where the reference of an error shown in the dashboard leads.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use jiff::Timestamp;
use log::{LevelFilter, Log, Metadata, Record};

const FILE: &str = "veyra.log";
const OLDER_FILE: &str = "veyra.old.log";
/// The size at which the file is set aside and a new one started.
const MAX_BYTES: u64 = 1024 * 1024;

struct Output {
    file: File,
    bytes: u64,
}

struct FileLog {
    dir: PathBuf,
    /// The home folder, whose name is often the user's.
    home: Option<String>,
    output: Mutex<Option<Output>>,
}

/// Opens the log in `dir`, setting a full one aside first.
fn open(dir: &Path) -> std::io::Result<Output> {
    let path = dir.join(FILE);
    if fs::metadata(&path).is_ok_and(|m| m.len() >= MAX_BYTES) {
        fs::rename(&path, dir.join(OLDER_FILE))?;
    }
    let file = File::options().create(true).append(true).open(&path)?;
    let bytes = file.metadata()?.len();
    Ok(Output { file, bytes })
}

impl FileLog {
    fn write(&self, line: &str) {
        let mut output = self.output.lock().unwrap_or_else(PoisonError::into_inner);
        if output.as_ref().is_none_or(|o| o.bytes >= MAX_BYTES) {
            // Closed first: an open file cannot be renamed everywhere.
            *output = None;
            *output = open(&self.dir).ok();
        }
        if let Some(output) = output.as_mut()
            && output.file.write_all(line.as_bytes()).is_ok()
        {
            output.bytes += line.len() as u64;
        }
    }
}

impl Log for FileLog {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.target().starts_with("veyra")
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!(
            "{} {} {}: {}\n",
            Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ"),
            record.level(),
            record.target(),
            record.args()
        );
        // Messages of the system and of SQLite can quote the path of a file.
        let line = match &self.home {
            Some(home) => line.replace(home, "~"),
            None => line,
        };
        if cfg!(debug_assertions) {
            eprint!("{line}");
        }
        self.write(&line);
    }

    fn flush(&self) {}
}

/// Starts logging to a file in `dir` and returns its path. Paths below `home` are
/// shortened. Panics are logged with where they happened, without their message, which
/// could quote data.
///
/// # Errors
/// Returns a message when the folder cannot be created or logging already started.
pub fn start(dir: PathBuf, home: Option<PathBuf>) -> Result<PathBuf, String> {
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create the log folder: {e}"))?;
    let path = dir.join(FILE);
    let log = FileLog {
        output: Mutex::new(open(&dir).ok()),
        dir,
        home: home.map(|home| home.to_string_lossy().into_owned()),
    };
    log::set_boxed_logger(Box::new(log)).map_err(|e| e.to_string())?;
    log::set_max_level(LevelFilter::Info);
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed");
        match panic.location() {
            Some(at) => log::error!("panic on thread {name} at {}:{}", at.file(), at.line()),
            None => log::error!("panic on thread {name}"),
        }
        report(panic);
    }));
    Ok(path)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use log::{Level, Log, Record};

    use super::{FILE, FileLog, MAX_BYTES, OLDER_FILE};

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("veyra-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        dir
    }

    fn file_log(dir: &Path) -> FileLog {
        FileLog {
            dir: dir.to_owned(),
            home: Some("/home/canary".to_owned()),
            output: Mutex::new(None),
        }
    }

    #[test]
    fn neither_the_home_folder_nor_other_libraries_are_logged() {
        let dir = folder("log-privacy");
        let log = file_log(&dir);
        for target in ["veyra_store", "notify"] {
            log.log(
                &Record::builder()
                    .level(Level::Error)
                    .target(target)
                    .args(format_args!("cannot open /home/canary/veyra.db"))
                    .build(),
            );
        }
        let text = std::fs::read_to_string(dir.join(FILE)).expect("a log file");
        assert!(text.ends_with("ERROR veyra_store: cannot open ~/veyra.db\n"));
        assert_eq!(text.lines().count(), 1);
        std::fs::remove_dir_all(&dir).expect("cleaned up");
    }

    #[test]
    fn a_full_log_is_set_aside_and_a_new_one_started() {
        let dir = folder("log-full");
        let log = file_log(&dir);
        let line = "x".repeat(usize::try_from(MAX_BYTES).expect("small"));
        for _ in 0..3 {
            log.write(&line);
        }
        log.write("latest\n");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).expect("a log file");
        assert_eq!(read(FILE), "latest\n");
        assert_eq!(read(OLDER_FILE), line);
        assert_eq!(std::fs::read_dir(&dir).expect("folder").count(), 2);
        std::fs::remove_dir_all(&dir).expect("cleaned up");
    }
}
