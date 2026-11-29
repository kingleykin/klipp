//! Where Klipp keeps its files.
//!
//! - macOS: `~/Library/Application Support/klipp/`
//! - Linux: config in `~/.config/klipp/`, data in `~/.local/share/klipp/`
//!
//! Setting `KLIPP_HOME` puts everything under that one directory instead
//! (handy for development and tests).

use std::path::PathBuf;

use directories::ProjectDirs;
use sha2::{Digest, Sha256};

use crate::{Error, Result};

const HOME_ENV: &str = "KLIPP_HOME";

fn override_dir() -> Option<PathBuf> {
    std::env::var_os(HOME_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn project_dirs() -> Result<ProjectDirs> {
    ProjectDirs::from("", "", "klipp").ok_or(Error::NoHome)
}

pub fn config_dir() -> Result<PathBuf> {
    match override_dir() {
        Some(dir) => Ok(dir),
        None => Ok(project_dirs()?.config_dir().to_path_buf()),
    }
}

pub fn data_dir() -> Result<PathBuf> {
    match override_dir() {
        Some(dir) => Ok(dir),
        None => Ok(project_dirs()?.data_dir().to_path_buf()),
    }
}

pub fn config_file() -> Result<PathBuf> {
    Ok(config_dir()?.join("config.toml"))
}

pub fn database_file() -> Result<PathBuf> {
    Ok(data_dir()?.join("history.sqlite3"))
}

/// Unix socket paths must fit in `sockaddr_un.sun_path` (104 bytes on macOS,
/// 108 on Linux, including the terminating NUL).
const MAX_SOCKET_PATH: usize = 100;

/// The socket the running app listens on for `klipp toggle` and friends.
///
/// - Linux with `$XDG_RUNTIME_DIR` (private, cleared at logout): `klipp.sock` there,
///   or `klipp-<hash>.sock` when `KLIPP_HOME` is set, so separate homes do not clash.
/// - Otherwise the data directory, unless that path is too long for a socket; then
///   a private directory (0700, owned by us) under the temporary directory.
pub fn socket_file() -> Result<PathBuf> {
    let data = data_dir()?;
    let digest = hex::encode(Sha256::digest(data.as_os_str().as_encoded_bytes()));
    let short = &digest[..12];

    if cfg!(target_os = "linux")
        && let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty())
    {
        let name = if override_dir().is_some() {
            format!("klipp-{short}.sock")
        } else {
            "klipp.sock".to_string()
        };
        return Ok(PathBuf::from(runtime).join(name));
    }
    let preferred = data.join("klipp.sock");
    if preferred.as_os_str().len() <= MAX_SOCKET_PATH {
        return Ok(preferred);
    }
    let dir = std::env::temp_dir().join(format!("klipp-{short}"));
    crate::fsutil::ensure_owned_private_dir(&dir)?;
    Ok(dir.join("s"))
}

/// The lock file that keeps Klipp to one running instance per data directory.
pub fn lock_file() -> Result<PathBuf> {
    Ok(data_dir()?.join("klipp.lock"))
}

/// Creates the data directory (private to the user) if it does not exist yet.
pub fn ensure_data_dir() -> Result<PathBuf> {
    let dir = data_dir()?;
    crate::fsutil::create_private_dir(&dir)?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_path_always_fits() {
        // Tests share the process environment, so only read it here.
        let path = socket_file().unwrap();
        assert!(path.as_os_str().len() <= MAX_SOCKET_PATH, "{}", path.display());
    }
}
