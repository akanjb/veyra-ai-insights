//! Whether Veyra is opened for the first time since the computer was started, which the
//! dashboard greets with its opening screen.
//!
//! The uptime cannot tell: with Windows Fast Startup, shutting down does not reset it. What
//! the system clears when the user signs out can, because shutting down and restarting both
//! sign out. So Veyra leaves a mark there, and only the start that finds none is the first.

use std::io;

use tauri::{AppHandle, Runtime};

/// Leaves the mark; true when there was none yet. Nobody should miss Veyra over a greeting,
/// so an error counts as a later start.
pub fn claim<R: Runtime>(app: &AppHandle<R>) -> bool {
    let mut name = format!("{}.opened", app.config().identifier);
    if cfg!(debug_assertions) {
        // Development runs leave the installed app its own first start.
        name.push_str(".debug");
    }
    mark(app, &name).unwrap_or(false)
}

/// A volatile registry key: Windows keeps it in memory and drops it with the sign-out. It
/// lies directly under `Software`, so no lasting key is created around it.
#[cfg(windows)]
fn mark<R: Runtime>(_app: &AppHandle<R>, name: &str) -> io::Result<bool> {
    volatile_key(name)
}

#[cfg(windows)]
fn volatile_key(name: &str) -> io::Result<bool> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, REG_CREATED_NEW_KEY, REG_OPTION_VOLATILE};

    let (_, disposition) = RegKey::predef(HKEY_CURRENT_USER).create_subkey_with_options_flags(
        format!(r"Software\{name}"),
        REG_OPTION_VOLATILE,
        KEY_READ,
    )?;
    Ok(disposition == REG_CREATED_NEW_KEY)
}

/// An empty file in the user's runtime directory, which ends with the session.
#[cfg(target_os = "linux")]
fn mark<R: Runtime>(_app: &AppHandle<R>, name: &str) -> io::Result<bool> {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) => new_file(&std::path::Path::new(&dir).join(name)),
        None => Ok(false),
    }
}

#[cfg(target_os = "linux")]
fn new_file(path: &std::path::Path) -> io::Result<bool> {
    match std::fs::File::create_new(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

/// The time the system was started, next to the database: macOS clears nothing suitable, but
/// shutting down does reset its start time.
#[cfg(target_os = "macos")]
fn mark<R: Runtime>(app: &AppHandle<R>, name: &str) -> io::Result<bool> {
    use tauri::Manager;

    let dir = app.path().app_local_data_dir().map_err(io::Error::other)?;
    let started = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "kern.boottime"])
        .output()?
        .stdout;
    let path = dir.join(name);
    if std::fs::read(&path).is_ok_and(|last| last == started) {
        return Ok(false);
    }
    veyra_ingest::create_private_dir(&dir)?;
    std::fs::write(path, started)?;
    Ok(true)
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    #[cfg(windows)]
    #[test]
    fn only_the_first_start_finds_no_mark() {
        use winreg::{RegKey, enums::HKEY_CURRENT_USER};

        let name = format!("app.veyra.test-{}.opened", std::process::id());
        let first = super::volatile_key(&name).expect("created");
        let second = super::volatile_key(&name).expect("opened");
        RegKey::predef(HKEY_CURRENT_USER)
            .delete_subkey(format!(r"Software\{name}"))
            .expect("cleaned up");
        assert!(first);
        assert!(!second);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_the_first_start_finds_no_mark() {
        let path = std::env::temp_dir().join(format!("veyra-opened-{}", std::process::id()));
        let first = super::new_file(&path).expect("created");
        let second = super::new_file(&path).expect("found");
        std::fs::remove_file(&path).expect("cleaned up");
        assert!(first);
        assert!(!second);
    }
}
