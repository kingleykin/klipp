//! Where Klipp keeps its files.
//!
//! - macOS: `~/Library/Application Support/klipp/`
//! - Linux: config in `~/.config/klipp/`, data in `~/.local/share/klipp/`
//!
//! Setting `KLIPP_HOME` puts everything under that one directory instead
//! (handy for development and tests).

use std::path::PathBuf;

use directories::ProjectDirs;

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
