//! `klipp`: command-line access to the clipboard history.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use klipp_core::hotkey::Platform;
use klipp_core::store::InsertOutcome;
use klipp_core::{Config, Store, paths};
use klipp_platform::Captured;

#[derive(Parser)]
#[command(name = "klipp", version, about = "Clipboard history for macOS and Linux")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Record clipboard history in the foreground until Ctrl+C.
    Daemon,
    /// Show the history, newest first (pinned entries on top).
    List {
        /// How many entries to show.
        #[arg(short = 'n', long, default_value_t = 20)]
        limit: usize,
        /// Only show entries containing this text.
        #[arg(short, long)]
        search: Option<String>,
    },
    /// Print one entry's full content. In a terminal, control characters are
    /// shown as � so pasted escape sequences cannot act on your terminal.
    Show {
        id: i64,
        /// Print the content byte-for-byte even to a terminal.
        #[arg(long)]
        raw: bool,
    },
    /// Pin an entry so it is never pruned.
    Pin { id: i64 },
    /// Unpin an entry.
    Unpin { id: i64 },
    /// Delete one entry.
    Delete { id: i64 },
    /// Delete the history. Pinned entries are kept unless --all is given.
    Clear {
        /// Also delete pinned entries.
        #[arg(long)]
        all: bool,
        /// Do not ask for confirmation.
        #[arg(short, long)]
        yes: bool,
    },
    /// Inspect or create the config file.
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
}

#[derive(Subcommand)]
enum ConfigAction {
    /// Print where the config and database live.
    Path,
    /// Print the effective config and any problems with it.
    Show,
    /// Write the default config file if there is none yet.
    Init,
}

fn load_config() -> Result<Config> {
    let path = paths::config_file()?;
    let config = Config::load(&path)?;
    for problem in config.validate() {
        log::warn!("{}: {problem}", path.display());
    }
    Ok(config)
}

fn open_store() -> Result<Store> {
    let path = paths::database_file()?;
    Store::open(&path).with_context(|| format!("opening {}", path.display()))
}

/// One line per entry: newlines shown as ⏎, cut to `width` characters.
fn preview(text: &str, width: usize) -> String {
    let flat: String = text
        .trim()
        .chars()
        .map(|c| match c {
            '\n' => '⏎',
            '\r' | '\t' => ' ',
            c if c.is_control() => '�',
            c => c,
        })
        .collect();
    if flat.chars().count() <= width {
        flat
    } else {
        let cut: String = flat.chars().take(width.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

fn run_daemon() -> Result<()> {
    let config = load_config()?;
    // Hotkey problems do not matter for recording; history problems do, because a
    // wrong max_items would prune entries for good.
    if !config.history_problems().is_empty() {
        bail!("fix the [history] problems above first (`klipp config show`)");
    }
    let mut store = open_store()?;
    let source = klipp_platform::system_clipboard()?;
    let stop = Arc::new(AtomicBool::new(false));
    {
        let stop = stop.clone();
        ctrlc::set_handler(move || stop.store(true, Ordering::Relaxed))
            .context("installing the Ctrl+C handler")?;
    }

    let max_items = config.history.max_items;
    eprintln!(
        "klipp: recording clipboard history to {} (Ctrl+C to stop)",
        paths::database_file()?.display()
    );
    klipp_platform::watch(
        source,
        Duration::from_millis(config.history.poll_interval_ms),
        stop,
        |captured| match captured {
            Captured::Text(text) => match store.insert_text(&text, max_items) {
                // Never log the content itself: logs outlive deleted history.
                Ok(InsertOutcome::Added(id)) => {
                    log::info!("added #{id} ({} chars)", text.chars().count())
                }
                Ok(InsertOutcome::Bumped(id)) => log::info!("moved #{id} to top"),
                Ok(InsertOutcome::Skipped) => log::debug!("skipped empty or oversized text"),
                Err(e) => log::error!("could not save entry: {e}"),
            },
            Captured::Sensitive => log::info!("ignored concealed content"),
            Captured::Unsupported => log::debug!("clipboard holds non-text content"),
        },
    );
    eprintln!("klipp: stopped");
    Ok(())
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let cli = Cli::parse();
    let platform = Platform::current();

    match cli.command {
        Command::Daemon => run_daemon()?,
        Command::List { limit, search } => {
            let store = open_store()?;
            let entries = store.list(limit, search.as_deref(), 200)?;
            if entries.is_empty() {
                eprintln!("(no entries)");
            }
            for e in entries {
                let pin = if e.pinned { "📌" } else { "  " };
                println!("{pin} {:>5}  {}", e.id, preview(&e.preview, 70));
            }
        }
        Command::Show { id, raw } => {
            use std::io::{IsTerminal, Write};
            let store = open_store()?;
            let entry = store.get(id)?.with_context(|| format!("no entry #{id}"))?;
            let mut out = std::io::stdout().lock();
            if out.is_terminal() && !raw {
                writeln!(out, "{}", for_terminal(&entry.content))?;
            } else {
                // Exactly the stored bytes, so `klipp show 3 | pbcopy` round-trips.
                out.write_all(entry.content.as_bytes())?;
            }
        }
        Command::Pin { id } | Command::Unpin { id } => {
            let pinned = matches!(cli.command, Command::Pin { .. });
            if !open_store()?.set_pinned(id, pinned)? {
                bail!("no entry #{id}");
            }
        }
        Command::Delete { id } => {
            if !open_store()?.delete(id)? {
                bail!("no entry #{id}");
            }
        }
        Command::Clear { all, yes } => {
            let mut store = open_store()?;
            let what = if all {
                "ALL entries, including pinned ones"
            } else {
                "all unpinned entries"
            };
            if !yes && !confirm(&format!("Delete {what}?"))? {
                bail!("cancelled");
            }
            let n = store.clear(!all)?;
            eprintln!("deleted {n} entries");
        }
        Command::Config { action } => match action {
            ConfigAction::Path => {
                println!("config:   {}", paths::config_file()?.display());
                println!("database: {}", paths::database_file()?.display());
            }
            ConfigAction::Show => {
                let config = load_config()?;
                print!("{}", config.to_toml_string()?);
                println!();
                for (action, binding) in config.hotkeys.iter() {
                    let shown = binding
                        .0
                        .as_ref()
                        .map(|h| h.display(platform))
                        .unwrap_or_else(|| "(none)".into());
                    println!("# {action:<18} {shown}");
                }
                let problems = config.validate();
                if !problems.is_empty() {
                    bail!("config has {} problem(s), see warnings above", problems.len());
                }
            }
            ConfigAction::Init => {
                let path = paths::config_file()?;
                if path.exists() {
                    bail!("{} already exists", path.display());
                }
                Config::default().save(&path)?;
                println!("wrote {}", path.display());
            }
        },
    }
    Ok(())
}

/// Replaces control characters (except newline and tab) with �.
fn for_terminal(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() && c != '\n' && c != '\t' {
                '�'
            } else {
                c
            }
        })
        .collect()
}

/// Asks a yes/no question on the terminal. Without a terminal, the answer is no.
fn confirm(question: &str) -> Result<bool> {
    use std::io::{BufRead, IsTerminal, Write};
    let stdin = std::io::stdin();
    if !stdin.is_terminal() {
        eprintln!("{question} Refusing without a terminal; pass --yes to confirm.");
        return Ok(false);
    }
    eprint!("{question} [y/N] ");
    std::io::stderr().flush()?;
    let mut answer = String::new();
    stdin.lock().read_line(&mut answer)?;
    Ok(matches!(answer.trim(), "y" | "Y" | "yes" | "Yes"))
}

#[cfg(test)]
mod tests {
    use super::{for_terminal, preview};

    #[test]
    fn terminal_output_neutralises_escapes() {
        assert_eq!(
            for_terminal("a\x1b]52;c;ZXZpbA==\x07b\nc\td"),
            "a�]52;c;ZXZpbA==�b\nc\td"
        );
    }

    #[test]
    fn preview_flattens_and_truncates() {
        assert_eq!(preview("  a\nb\tc  ", 10), "a⏎b c");
        assert_eq!(preview("abcdefghij", 5), "abcd…");
        assert_eq!(preview("héllo", 5), "héllo");
    }
}
