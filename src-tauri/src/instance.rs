//! One running Veyra per database: a second copy would read the same sources, write to
//! the same database and could not open the same ports.

use std::fs::{File, TryLockError};
use std::path::Path;
use std::time::Duration;

const LOCK_FILE: &str = "veyra.lock";
/// A Veyra that restarts itself may start before the previous process has ended.
const ATTEMPTS: u32 = 50;
const PAUSE: Duration = Duration::from_millis(100);

/// Holds the database for this process until it ends.
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
}

/// Why the lock was not taken.
#[derive(Debug)]
pub enum LockError {
    /// Another copy of Veyra holds it.
    Held,
    Io(std::io::Error),
}

/// Takes the lock in the app-data directory, waiting a few seconds for a copy that is
/// just closing.
pub fn lock(dir: &Path) -> Result<InstanceLock, LockError> {
    lock_within(dir, ATTEMPTS)
}

fn lock_within(dir: &Path, attempts: u32) -> Result<InstanceLock, LockError> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(LOCK_FILE))
        .map_err(LockError::Io)?;
    for attempt in 1..=attempts {
        match file.try_lock() {
            Ok(()) => return Ok(InstanceLock { _file: file }),
            Err(TryLockError::Error(error)) => return Err(LockError::Io(error)),
            Err(TryLockError::WouldBlock) if attempt < attempts => std::thread::sleep(PAUSE),
            Err(TryLockError::WouldBlock) => {}
        }
    }
    Err(LockError::Held)
}

#[cfg(test)]
mod tests {
    use super::{LockError, lock_within};

    #[test]
    fn a_second_copy_is_refused_until_the_first_ends() {
        let dir = std::env::temp_dir().join(format!("veyra-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let first = lock_within(&dir, 1).expect("free");
        assert!(matches!(lock_within(&dir, 2), Err(LockError::Held)));
        drop(first);
        assert!(lock_within(&dir, 1).is_ok());
        std::fs::remove_dir_all(&dir).expect("cleaned up");
    }
}
