//! Core of Klipp: configuration, hotkey parsing and the clipboard history store.
//!
//! Nothing in this crate talks to the OS clipboard; that lives in `klipp-platform`.

pub mod config;
pub mod error;
mod fsutil;
pub mod hotkey;
pub mod imaging;
pub mod ipc;
pub mod paths;
pub mod store;

pub use config::Config;
pub use error::{Error, Result};
pub use hotkey::Hotkey;
pub use store::{Clip, Entry, EntryKind, EntrySummary, Snapshot, Source, Store};
