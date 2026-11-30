//! X11 clipboard watcher: the XFixes extension tells us when the CLIPBOARD
//! selection changes owner, so nothing is read until something new is copied.
//!
//! On each change the offered formats (`TARGETS`) are read first; content marked
//! secret is reported as [`Captured::Sensitive`] without converting the text.
//! Transfers are capped at [`MAX_TEXT_BYTES`], including incremental (`INCR`) ones.

use std::fmt::Display;
use std::time::{Duration, Instant};

use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event;
use x11rb::protocol::xfixes::{self, ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, Property, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE};

use super::{MAX_TEXT_BYTES, Plan, SENSITIVE_TYPES, TEXT_TYPES, decode_text, is_latin1, plan};
use crate::{Captured, ClipboardSource, Error, Result};

/// How long the clipboard owner gets to answer one conversion request.
const ANSWER_TIMEOUT: Duration = Duration::from_millis(500);
/// How long an incremental transfer may take in total.
const INCR_TIMEOUT: Duration = Duration::from_secs(2);

x11rb::atom_manager! {
    pub(crate) Atoms: AtomsCookie {
        CLIPBOARD,
        TARGETS,
        INCR,
        KLIPP_TRANSFER: b"_KLIPP_TRANSFER",
    }
}

pub(crate) fn backend(e: impl Display) -> Error {
    Error::Backend(e.to_string())
}

/// The result of asking the clipboard owner for one format.
#[derive(Debug, PartialEq, Eq)]
enum Transfer {
    Data {
        format: u8,
        bytes: Vec<u8>,
    },
    /// The owner cannot provide this format.
    Refused,
    /// More than [`MAX_TEXT_BYTES`].
    TooLarge,
}

/// Decodes a `TARGETS` reply (a list of 32-bit atoms, in the client's byte order).
fn atoms_from_property(format: u8, bytes: &[u8]) -> Option<Vec<Atom>> {
    if format != 32 {
        return None;
    }
    Some(
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| u32::from_ne_bytes(c))
            .collect(),
    )
}

/// The names Klipp cares about among `targets`, given the atoms it interned for them.
fn known_names(targets: &[Atom], known: &[(Atom, &'static str)]) -> Vec<&'static str> {
    targets
        .iter()
        .filter_map(|t| known.iter().find(|(a, _)| a == t).map(|&(_, name)| name))
        .collect()
}

pub struct XFixesSource {
    conn: RustConnection,
    root: Window,
    window: Window,
    atoms: Atoms,
    /// Interned atoms for [`SENSITIVE_TYPES`] and [`TEXT_TYPES`].
    known: Vec<(Atom, &'static str)>,
    /// The clipboard changed since it was last read.
    changed: bool,
}

impl XFixesSource {
    pub fn new() -> Result<XFixesSource> {
        let (conn, screen) = RustConnection::connect(None).map_err(|e| Error::Unavailable(e.to_string()))?;
        if conn
            .extension_information(xfixes::X11_EXTENSION_NAME)
            .map_err(backend)?
            .is_none()
        {
            return Err(Error::Unavailable("the X server has no XFixes extension".into()));
        }
        // Required before any other XFixes request.
        conn.xfixes_query_version(5, 0)
            .map_err(backend)?
            .reply()
            .map_err(backend)?;
        let atoms = Atoms::new(&conn).map_err(backend)?.reply().map_err(backend)?;
        let names = SENSITIVE_TYPES.iter().chain(TEXT_TYPES);
        let cookies = names
            .clone()
            .map(|name| conn.intern_atom(false, name.as_bytes()))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(backend)?;
        let mut known = Vec::new();
        for (cookie, &name) in cookies.into_iter().zip(names) {
            known.push((cookie.reply().map_err(backend)?.atom, name));
        }
        let root = conn.setup().roots[screen].root;
        let window = create_window(&conn, root, &atoms)?;
        Ok(XFixesSource {
            conn,
            root,
            window,
            atoms,
            known,
            // The first poll reports what is on the clipboard already.
            changed: true,
        })
    }

    /// Notes clipboard changes in `event`. Only a new owner counts: the clipboard
    /// emptying (its owner quit or cleared it) is not something the user copied.
    fn note(&mut self, event: &Event) {
        if let Event::XfixesSelectionNotify(n) = event
            && n.selection == self.atoms.CLIPBOARD
            && n.owner != NONE
        {
            self.changed = true;
        }
    }

    /// Processes events until `pick` accepts one (returning its value) or `deadline`
    /// passes (returning `None`).
    fn wait_for<T>(
        &mut self,
        deadline: Instant,
        mut pick: impl FnMut(&Event) -> Option<T>,
    ) -> Result<Option<T>> {
        loop {
            while let Some(event) = self.conn.poll_for_event().map_err(backend)? {
                self.note(&event);
                if let Some(value) = pick(&event) {
                    return Ok(Some(value));
                }
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Replaces the transfer window, so that late answers to a conversion we gave
    /// up on (or an incremental transfer we abandoned) cannot mix into the next one.
    fn reset_window(&mut self) -> Result<()> {
        let _ = self.conn.destroy_window(self.window);
        self.window = create_window(&self.conn, self.root, &self.atoms)?;
        Ok(())
    }

    fn read(&mut self) -> Result<Captured> {
        let clipboard = self.atoms.CLIPBOARD;
        let owner = self
            .conn
            .get_selection_owner(clipboard)
            .map_err(backend)?
            .reply()
            .map_err(backend)?
            .owner;
        if owner == NONE {
            return Ok(Captured::Unsupported);
        }
        let plan = match self.convert(self.atoms.TARGETS)? {
            Transfer::Data { format, bytes } => match atoms_from_property(format, &bytes) {
                Some(targets) => plan(&known_names(&targets, &self.known)),
                None => return Ok(Captured::Unsupported),
            },
            // Very old apps cannot list their formats (and cannot mark secrets either).
            Transfer::Refused => Plan::Text(vec!["UTF8_STRING", "STRING"]),
            Transfer::TooLarge => return Ok(Captured::Unsupported),
        };
        let formats = match plan {
            Plan::Sensitive => return Ok(Captured::Sensitive),
            Plan::NoText => return Ok(Captured::Unsupported),
            Plan::Text(formats) => formats,
        };
        for format in formats {
            match self.convert(self.atom_for(format))? {
                Transfer::Data { bytes, .. } => {
                    return Ok(Captured::Text(decode_text(bytes, is_latin1(format))));
                }
                Transfer::TooLarge => return Ok(Captured::Unsupported),
                Transfer::Refused => {}
            }
        }
        Ok(Captured::Unsupported)
    }

    fn atom_for(&self, name: &str) -> Atom {
        self.known
            .iter()
            .find(|(_, n)| *n == name)
            .map(|&(a, _)| a)
            .expect("every text type is interned in new()")
    }

    /// Asks the clipboard owner for `target` and reads the answer.
    fn convert(&mut self, target: Atom) -> Result<Transfer> {
        let (window, clipboard, prop) = (self.window, self.atoms.CLIPBOARD, self.atoms.KLIPP_TRANSFER);
        self.conn.delete_property(window, prop).map_err(backend)?;
        self.conn
            .convert_selection(window, clipboard, target, prop, CURRENT_TIME)
            .map_err(backend)?;
        self.conn.flush().map_err(backend)?;

        let answer = self.wait_for(Instant::now() + ANSWER_TIMEOUT, |e| match e {
            Event::SelectionNotify(n)
                if n.requestor == window && n.selection == clipboard && n.target == target =>
            {
                Some(n.property)
            }
            _ => None,
        })?;
        let Some(property) = answer else {
            self.reset_window()?;
            return Err(Error::Backend(
                "the app that owns the clipboard did not answer".into(),
            ));
        };
        if property == NONE {
            return Ok(Transfer::Refused);
        }

        let reply = self.get(property)?;
        if reply.type_ == self.atoms.INCR {
            return self.read_incr(property);
        }
        if reply.bytes_after > 0 || reply.value.len() > MAX_TEXT_BYTES {
            self.conn.delete_property(window, property).map_err(backend)?;
            return Ok(Transfer::TooLarge);
        }
        Ok(Transfer::Data {
            format: reply.format,
            bytes: reply.value,
        })
    }

    /// Reads and deletes `property` on our window, up to just over the size cap.
    fn get(&self, property: Atom) -> Result<x11rb::protocol::xproto::GetPropertyReply> {
        let longs = (MAX_TEXT_BYTES / 4 + 1) as u32;
        self.conn
            .get_property(true, self.window, property, AtomEnum::ANY, 0, longs)
            .map_err(backend)?
            .reply()
            .map_err(backend)
    }

    /// Incremental transfer (ICCCM 2.7.2): reading the `INCR` property deleted it,
    /// which tells the owner to start; it then writes one chunk at a time, waiting for
    /// us to delete each, and ends with an empty chunk.
    fn read_incr(&mut self, property: Atom) -> Result<Transfer> {
        let window = self.window;
        let deadline = Instant::now() + INCR_TIMEOUT;
        let mut bytes = Vec::new();
        let mut format = 8;
        loop {
            let chunk_ready = self.wait_for(deadline, |e| match e {
                Event::PropertyNotify(p)
                    if p.window == window && p.atom == property && p.state == Property::NEW_VALUE =>
                {
                    Some(())
                }
                _ => None,
            })?;
            if chunk_ready.is_none() {
                self.reset_window()?;
                return Err(Error::Backend("the clipboard transfer timed out".into()));
            }
            let reply = self.get(property)?;
            if reply.value.is_empty() {
                return Ok(Transfer::Data { format, bytes });
            }
            if reply.bytes_after > 0 || bytes.len() + reply.value.len() > MAX_TEXT_BYTES {
                // Abandon it: the owner gives up once our window is gone.
                self.reset_window()?;
                return Ok(Transfer::TooLarge);
            }
            format = reply.format;
            bytes.extend_from_slice(&reply.value);
        }
    }
}

fn create_window(conn: &RustConnection, root: Window, atoms: &Atoms) -> Result<Window> {
    let window = conn.generate_id().map_err(backend)?;
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        window,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_OUTPUT,
        COPY_FROM_PARENT,
        // Property changes drive incremental transfers.
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )
    .map_err(backend)?
    .check()
    .map_err(backend)?;
    conn.xfixes_select_selection_input(window, atoms.CLIPBOARD, SelectionEventMask::SET_SELECTION_OWNER)
        .map_err(backend)?
        .check()
        .map_err(backend)?;
    Ok(window)
}

impl ClipboardSource for XFixesSource {
    /// Does not wait for changes: handles the events already queued and returns.
    /// Only reading new content waits, for at most [`ANSWER_TIMEOUT`] per request
    /// (or [`INCR_TIMEOUT`] for a large transfer).
    fn poll(&mut self) -> Result<Option<Captured>> {
        while let Some(event) = self.conn.poll_for_event().map_err(backend)? {
            self.note(&event);
        }
        if !self.changed {
            return Ok(None);
        }
        // Not retried on error: an owner that does not answer would be asked again
        // every poll. The next copy is a new change.
        self.changed = false;
        let captured = self.read()?;
        if self.changed {
            // Someone copied again while we were reading, so the formats we checked
            // may not belong to the text we read. The next poll reads the new content.
            return Ok(None);
        }
        Ok(Some(captured))
    }

    fn backend_name(&self) -> &'static str {
        "X11 (XFixes)"
    }
}

impl Drop for XFixesSource {
    fn drop(&mut self) {
        let _ = self.conn.destroy_window(self.window);
        let _ = self.conn.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_parsing() {
        let bytes: Vec<u8> = [4u32, 300, 7].iter().flat_map(|a| a.to_ne_bytes()).collect();
        assert_eq!(atoms_from_property(32, &bytes), Some(vec![4, 300, 7]));
        assert_eq!(atoms_from_property(32, &[]), Some(vec![]));
        assert_eq!(atoms_from_property(8, b"abcd"), None);
    }

    #[test]
    fn target_names() {
        let known = [
            (500, "UTF8_STRING"),
            (501, "x-kde-passwordManagerHint"),
            (31, "STRING"),
        ];
        assert_eq!(known_names(&[1, 31, 999, 500], &known), ["STRING", "UTF8_STRING"]);
        assert_eq!(
            plan(&known_names(&[500, 501], &known)),
            Plan::Sensitive,
            "the hint must win over the text"
        );
        assert_eq!(known_names(&[], &known), Vec::<&str>::new());
    }
}
