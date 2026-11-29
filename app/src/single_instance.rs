//! Keeps Klipp to one running instance per data directory with an exclusive lock
//! on `klipp.lock`. The OS releases the lock when the process exits, even after a
//! crash, so a stale lock can never block the next start.

use std::fs::{File, OpenOptions, TryLockError};

use klipp_core::paths;

/// `Ok(Some(file))`: this process is the instance; keep `file` alive.
/// `Ok(None)`: another instance holds the lock.
pub fn acquire() -> Result<Option<File>, String> {
    paths::ensure_data_dir().map_err(|e| e.to_string())?;
    let path = paths::lock_file().map_err(|e| e.to_string())?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(format!("{}: {e}", path.display())),
    }
}
