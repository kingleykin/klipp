//! The line protocol between the `klipp` CLI and the running app.
//!
//! The app listens on a Unix socket (`paths::socket_file`, mode 0600 in a private
//! directory). Each connection sends one request line and reads one reply line:
//! `ok`, `ok <detail>` or `error <message>`.
//!
//! On Wayland, where apps cannot register global shortcuts themselves, desktop
//! shortcuts run `klipp toggle` to open the popup.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Open the history popup, or close it if it is open.
    Toggle,
    Show,
    Hide,
    /// Put entry `id` (or, without an id, the newest entry) on the clipboard.
    /// With `press`, also press the paste shortcut: in the app that was in front
    /// before the popup opened, or, with the popup closed, in the frontmost app.
    Paste {
        id: Option<i64>,
        press: bool,
    },
    /// One-line summary of the app's state.
    Status,
    /// Open the Settings window.
    Settings,
}

impl Request {
    pub fn parse(line: &str) -> Result<Request, String> {
        let mut words = line.split_whitespace();
        let command = words.next().ok_or("empty request")?;
        let request = match command {
            "toggle" => Request::Toggle,
            "show" => Request::Show,
            "hide" => Request::Hide,
            "status" => Request::Status,
            "settings" => Request::Settings,
            "paste" => {
                let mut id = None;
                let mut press = false;
                for word in words.by_ref() {
                    match word {
                        "press" if !press => press = true,
                        _ if id.is_none() && !press => {
                            id = Some(word.parse().map_err(|_| format!("`{word}` is not an entry id"))?);
                        }
                        other => return Err(format!("unexpected `{other}` after `paste`")),
                    }
                }
                Request::Paste { id, press }
            }
            other => return Err(format!("unknown request `{other}`")),
        };
        match words.next() {
            Some(extra) => Err(format!("unexpected `{extra}` after `{command}`")),
            None => Ok(request),
        }
    }
}

impl fmt::Display for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Request::Toggle => f.write_str("toggle"),
            Request::Show => f.write_str("show"),
            Request::Hide => f.write_str("hide"),
            Request::Status => f.write_str("status"),
            Request::Settings => f.write_str("settings"),
            Request::Paste { id, press } => {
                f.write_str("paste")?;
                if let Some(id) = id {
                    write!(f, " {id}")?;
                }
                if *press {
                    f.write_str(" press")?;
                }
                Ok(())
            }
        }
    }
}

/// Requests longer than this (including the newline) are rejected.
pub const MAX_REQUEST_BYTES: usize = 256;

/// Sends one request to the running app over `socket` and returns its reply
/// (`ok …` / `error …`).
#[cfg(unix)]
pub fn send(socket: &std::path::Path, request: Request) -> std::io::Result<String> {
    use std::io::{BufRead, BufReader, Write};
    let mut stream = std::os::unix::net::UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
    writeln!(stream, "{request}")?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply)?;
    Ok(reply.trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for r in [
            Request::Toggle,
            Request::Show,
            Request::Hide,
            Request::Status,
            Request::Settings,
            Request::Paste {
                id: Some(42),
                press: false,
            },
            Request::Paste {
                id: Some(7),
                press: true,
            },
            Request::Paste {
                id: None,
                press: false,
            },
            Request::Paste {
                id: None,
                press: true,
            },
        ] {
            assert_eq!(Request::parse(&r.to_string()), Ok(r));
        }
        assert_eq!(
            Request::parse("  paste   7 \n"),
            Ok(Request::Paste {
                id: Some(7),
                press: false
            })
        );
    }

    #[test]
    fn rejects_bad_requests() {
        for bad in [
            "",
            "   ",
            "paste x",
            "paste 1 2",
            "paste press 1",
            "paste 1 press press",
            "toggle now",
            "rm -rf",
        ] {
            assert!(Request::parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }
}
