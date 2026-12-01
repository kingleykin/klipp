//! Clipboard history stored in SQLite.
//!
//! Entries are de-duplicated by content hash: copying something that is already in
//! the history moves it back to the top instead of adding a second copy. Text keeps
//! the formatting it was copied with (HTML/RTF) for pasting it back as it was;
//! images are stored as PNG with a thumbnail.
//!
//! Clipboard history can hold secrets, so the database is created readable by its
//! owner only, and deleted rows are overwritten (`secure_delete`) and flushed out of
//! the write-ahead log.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};

use crate::imaging::PreparedImage;
use crate::{Error, Result, fsutil};

/// Text larger than this is not recorded (it is almost never something you want to
/// re-paste from history, and it would bloat the database).
pub const MAX_TEXT_BYTES: usize = 1024 * 1024;
/// Formatting (HTML or RTF) larger than this is dropped; the plain text is kept.
pub const MAX_FORMATTED_BYTES: usize = 2 * 1024 * 1024;

const SCHEMA_VERSION: i64 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Text,
    Image,
}

impl EntryKind {
    fn as_str(self) -> &'static str {
        match self {
            EntryKind::Text => "text",
            EntryKind::Image => "image",
        }
    }

    fn from_db(s: &str) -> rusqlite::Result<EntryKind> {
        match s {
            "text" => Ok(EntryKind::Text),
            "image" => Ok(EntryKind::Image),
            other => Err(rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                format!("unknown entry kind `{other}`").into(),
            )),
        }
    }
}

/// The app something was copied from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Source {
    /// Display name, e.g. "Safari".
    pub name: String,
    /// Bundle identifier (macOS) or similar, e.g. "com.apple.Safari".
    pub id: Option<String>,
}

/// Something copied, ready to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clip {
    Text {
        text: String,
        /// The same text as HTML, if the app offered it.
        html: Option<String>,
        /// The same text as RTF, if the app offered it.
        rtf: Option<Vec<u8>>,
    },
    Image(PreparedImage),
}

impl Clip {
    pub fn plain(text: impl Into<String>) -> Clip {
        Clip::Text {
            text: text.into(),
            html: None,
            rtf: None,
        }
    }
}

/// A full history entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub kind: EntryKind,
    /// The plain text (empty for images).
    pub content: String,
    pub html: Option<String>,
    pub rtf: Option<Vec<u8>>,
    /// Pixel size of an image entry.
    pub image_size: Option<(u32, u32)>,
    pub source: Option<Source>,
    pub pinned: bool,
    /// Unix time in milliseconds.
    pub created_at: i64,
    /// Unix time in milliseconds, strictly increasing across the table so that
    /// ordering by it is always well-defined.
    pub last_used_at: i64,
}

impl Entry {
    pub fn has_formatting(&self) -> bool {
        self.html.is_some() || self.rtf.is_some()
    }
}

/// What a list view needs: the start of the content, never the whole thing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntrySummary {
    pub id: i64,
    pub kind: EntryKind,
    /// The first `preview_chars` characters of the content.
    pub preview: String,
    /// Length of the full content in characters.
    pub char_count: usize,
    pub has_formatting: bool,
    pub image_size: Option<(u32, u32)>,
    pub source_name: Option<String>,
    pub pinned: bool,
    pub created_at: i64,
    pub last_used_at: i64,
}

impl EntrySummary {
    pub fn is_truncated(&self) -> bool {
        self.preview.chars().count() < self.char_count
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertOutcome {
    /// A new entry was created.
    Added(i64),
    /// The content was already in the history; it was moved to the top.
    Bumped(i64),
    /// Nothing was stored (empty or too large).
    Skipped,
}

pub struct Store {
    conn: Connection,
}

/// Everything needed to put a deleted entry back exactly as it was (same id, pin,
/// position, formatting and image). Kept in memory only, for "Undo".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub entry: Entry,
    hash: String,
    byte_size: i64,
    char_count: i64,
    png: Option<Vec<u8>>,
    thumbnail: Option<Vec<u8>>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn content_hash(kind: EntryKind, content: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(kind.as_str().as_bytes());
    h.update([0u8]);
    h.update(content);
    hex::encode(h.finalize())
}

fn image_size(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<(u32, u32)>> {
    let w: Option<i64> = row.get("width")?;
    let h: Option<i64> = row.get("height")?;
    Ok(w.zip(h).map(|(w, h)| (w.max(0) as u32, h.max(0) as u32)))
}

fn row_to_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
    let kind: String = row.get("kind")?;
    let source_name: Option<String> = row.get("source_name")?;
    Ok(Entry {
        id: row.get("id")?,
        kind: EntryKind::from_db(&kind)?,
        content: row.get("content")?,
        html: row.get("html")?,
        rtf: row.get("rtf")?,
        image_size: image_size(row)?,
        source: source_name.map(|name| Source {
            name,
            id: row.get("source_id").ok().flatten(),
        }),
        pinned: row.get("pinned")?,
        created_at: row.get("created_at")?,
        last_used_at: row.get("last_used_at")?,
    })
}

fn row_to_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<EntrySummary> {
    let kind: String = row.get("kind")?;
    let char_count: i64 = row.get("char_count")?;
    Ok(EntrySummary {
        id: row.get("id")?,
        kind: EntryKind::from_db(&kind)?,
        preview: row.get("preview")?,
        char_count: char_count.max(0) as usize,
        has_formatting: row.get("has_formatting")?,
        image_size: image_size(row)?,
        source_name: row.get("source_name")?,
        pinned: row.get("pinned")?,
        created_at: row.get("created_at")?,
        last_used_at: row.get("last_used_at")?,
    })
}

const ENTRY_COLUMNS: &str =
    "id, kind, content, html, rtf, width, height, source_name, source_id, pinned, created_at, last_used_at";
const SUMMARY_COLUMNS: &str = "id, kind, klipp_preview(content, :preview_chars) AS preview, \
     char_count, (html IS NOT NULL OR rtf IS NOT NULL) AS has_formatting, width, height, \
     source_name, pinned, created_at, last_used_at";
const ORDER: &str = "ORDER BY pinned DESC, last_used_at DESC, id DESC";

/// `klipp_preview(text, n)`: the first `n` characters of `text`. Unlike SQLite's
/// `substr`, it does not stop at an embedded NUL.
///
/// `klipp_contains(haystack, needle)`: Unicode case-insensitive substring test.
/// `needle` must already be lower-case. SQLite's own LIKE only folds ASCII, so
/// "VIỆT" would not match "việt".
fn register_functions(conn: &Connection) -> rusqlite::Result<()> {
    conn.create_scalar_function(
        "klipp_preview",
        2,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let text = ctx.get_raw(0).as_str().unwrap_or("");
            let n = ctx.get::<i64>(1)?.max(0) as usize;
            let end = text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
            Ok(text[..end].to_string())
        },
    )?;
    conn.create_scalar_function(
        "klipp_contains",
        2,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let haystack = ctx.get_raw(0).as_str().unwrap_or("");
            let needle = ctx.get_raw(1).as_str().unwrap_or("");
            Ok(haystack.to_lowercase().contains(needle))
        },
    )
}

/// How long a statement waits for another connection's lock before failing.
const BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

impl Store {
    /// Opens (or creates) the database at `path`. New directories and the database
    /// files are made private to the current user.
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(dir) = path.parent() {
            fsutil::create_private_dir(dir)?;
        }
        fsutil::make_private_file(path)?;
        let conn = Connection::open(path)?;
        // Before anything that takes a lock: another process (the app, the CLI)
        // may be writing, and without this the first statement fails at once.
        conn.busy_timeout(BUSY_TIMEOUT)?;
        // Switching the journal mode needs the database to itself, so only do it
        // the first time: with other connections writing, an unneeded switch can
        // wait out the busy timeout.
        let mode: String = conn.pragma_query_value(None, "journal_mode", |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            conn.pragma_update(None, "journal_mode", "WAL")?;
        }
        // SQLite gives -wal/-shm the main file's mode, but fix up old ones too.
        for suffix in ["-wal", "-shm"] {
            let mut side = path.as_os_str().to_owned();
            side.push(suffix);
            fsutil::restrict_if_exists(Path::new(&side))?;
        }
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Store> {
        // The desktop app and the CLI may use the database at the same time. Write
        // transactions start IMMEDIATE so that this timeout actually applies.
        conn.busy_timeout(BUSY_TIMEOUT)?;
        conn.pragma_update(None, "secure_delete", "ON")?;
        // Image data lives in its own table and goes with its entry.
        conn.pragma_update(None, "foreign_keys", "ON")?;
        register_functions(&conn)?;
        let mut store = Store { conn };
        store.migrate()?;
        // A connection without foreign keys on (an older Klipp, the sqlite3 shell)
        // can delete entries and leave their image data behind. Only write when
        // there is something to remove, and in an IMMEDIATE transaction, so that
        // opening never fails because another connection is writing.
        let orphans: bool = store.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM images WHERE entry_id NOT IN (SELECT id FROM entries))",
            [],
            |r| r.get(0),
        )?;
        if orphans {
            let tx = store
                .conn
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "DELETE FROM images WHERE entry_id NOT IN (SELECT id FROM entries)",
                [],
            )?;
            tx.commit()?;
        }
        Ok(store)
    }

    fn migrate(&mut self) -> Result<()> {
        let read_version =
            |conn: &Connection| conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0));
        let version = read_version(&self.conn)?;
        if version > SCHEMA_VERSION {
            return Err(Error::NewerSchema {
                found: version,
                supported: SCHEMA_VERSION,
            });
        }
        if version == SCHEMA_VERSION {
            return Ok(());
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Another process may have migrated while we waited for the lock.
        let version = read_version(&tx)?;
        if version < 1 {
            // AUTOINCREMENT: ids are never reused, so a stale id (an old CLI
            // command, a window that has not refreshed) cannot hit new content.
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS entries (
                    id           INTEGER PRIMARY KEY AUTOINCREMENT,
                    kind         TEXT    NOT NULL,
                    content      TEXT    NOT NULL,
                    hash         TEXT    NOT NULL UNIQUE,
                    byte_size    INTEGER NOT NULL,
                    char_count   INTEGER NOT NULL,
                    pinned       INTEGER NOT NULL DEFAULT 0,
                    created_at   INTEGER NOT NULL,
                    last_used_at INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS entries_order
                    ON entries (pinned DESC, last_used_at DESC, id DESC);
                CREATE INDEX IF NOT EXISTS entries_last_used ON entries (last_used_at);",
            )?;
        }
        if version < 2 {
            tx.execute_batch(
                "ALTER TABLE entries ADD COLUMN html TEXT;
                ALTER TABLE entries ADD COLUMN rtf BLOB;
                ALTER TABLE entries ADD COLUMN width INTEGER;
                ALTER TABLE entries ADD COLUMN height INTEGER;
                ALTER TABLE entries ADD COLUMN source_name TEXT;
                ALTER TABLE entries ADD COLUMN source_id TEXT;
                CREATE TABLE IF NOT EXISTS images (
                    entry_id  INTEGER PRIMARY KEY REFERENCES entries (id) ON DELETE CASCADE,
                    png       BLOB NOT NULL,
                    thumbnail BLOB NOT NULL
                );",
            )?;
        }
        if version < SCHEMA_VERSION {
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// A timestamp later than every `last_used_at` already stored.
    fn next_stamp(conn: &Connection) -> rusqlite::Result<i64> {
        let max: i64 = conn.query_row("SELECT COALESCE(MAX(last_used_at), 0) FROM entries", [], |r| {
            r.get(0)
        })?;
        Ok(now_ms().max(max + 1))
    }

    /// Records copied plain text. See [`Store::insert`].
    pub fn insert_text(&mut self, text: &str, max_items: usize) -> Result<InsertOutcome> {
        self.insert(&Clip::plain(text), None, max_items)
    }

    /// Records a copied clip, then trims the history to `max_items` unpinned entries.
    /// Copying something already in the history moves it to the top and updates
    /// its formatting and source to the latest copy.
    pub fn insert(
        &mut self,
        clip: &Clip,
        source: Option<&Source>,
        max_items: usize,
    ) -> Result<InsertOutcome> {
        let (kind, text, html, rtf, image) = match clip {
            Clip::Text { text, html, rtf } => {
                if text.trim().is_empty() || text.len() > MAX_TEXT_BYTES {
                    return Ok(InsertOutcome::Skipped);
                }
                let html = html.as_deref().filter(|h| h.len() <= MAX_FORMATTED_BYTES);
                let rtf = rtf.as_deref().filter(|r| r.len() <= MAX_FORMATTED_BYTES);
                (EntryKind::Text, text.as_str(), html, rtf, None)
            }
            Clip::Image(img) => (EntryKind::Image, "", None, None, Some(img)),
        };
        let hash = match image {
            Some(img) => content_hash(kind, &img.png),
            None => content_hash(kind, text.as_bytes()),
        };
        let (width, height) = image.map_or((None, None), |i| (Some(i.width), Some(i.height)));
        let byte_size = image.map_or(text.len(), |i| i.png.len());
        let source_name = source.map(|s| s.name.as_str());
        let source_id = source.and_then(|s| s.id.as_deref());

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let stamp = Self::next_stamp(&tx)?;
        let existing: Option<i64> = tx
            .query_row("SELECT id FROM entries WHERE hash = ?1", [&hash], |r| r.get(0))
            .optional()?;
        let outcome = match existing {
            Some(id) => {
                tx.execute(
                    "UPDATE entries SET last_used_at = ?1, html = ?2, rtf = ?3,
                         source_name = COALESCE(?4, source_name), source_id = COALESCE(?5, source_id)
                     WHERE id = ?6",
                    params![stamp, html, rtf, source_name, source_id, id],
                )?;
                InsertOutcome::Bumped(id)
            }
            None => {
                tx.execute(
                    "INSERT INTO entries (kind, content, hash, byte_size, char_count, html, rtf,
                         width, height, source_name, source_id, created_at, last_used_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
                    params![
                        kind.as_str(),
                        text,
                        hash,
                        byte_size as i64,
                        text.chars().count() as i64,
                        html,
                        rtf,
                        width,
                        height,
                        source_name,
                        source_id,
                        stamp
                    ],
                )?;
                let id = tx.last_insert_rowid();
                if let Some(img) = image {
                    tx.execute(
                        "INSERT INTO images (entry_id, png, thumbnail) VALUES (?1, ?2, ?3)",
                        params![id, img.png, img.thumbnail_png],
                    )?;
                }
                InsertOutcome::Added(id)
            }
        };
        let pruned = Self::prune_in(&tx, max_items)?;
        tx.commit()?;
        if pruned > 0 {
            self.flush_deleted();
        }
        Ok(outcome)
    }

    fn prune_in(conn: &Connection, max_items: usize) -> rusqlite::Result<usize> {
        conn.execute(
            "DELETE FROM entries WHERE pinned = 0 AND id NOT IN (
                SELECT id FROM entries WHERE pinned = 0
                ORDER BY last_used_at DESC, id DESC LIMIT ?1
            )",
            [max_items.min(i64::MAX as usize) as i64],
        )
    }

    /// Removes the oldest unpinned entries beyond `max_items`. Returns how many were removed.
    pub fn prune(&mut self, max_items: usize) -> Result<usize> {
        let pruned = Self::prune_in(&self.conn, max_items)?;
        if pruned > 0 {
            self.flush_deleted();
        }
        Ok(pruned)
    }

    /// Newest first, pinned entries before everything else. `query` keeps entries
    /// containing it, ignoring case (Unicode-aware). Only the first
    /// `preview_chars` characters of each entry are read.
    pub fn list(&self, limit: usize, query: Option<&str>, preview_chars: usize) -> Result<Vec<EntrySummary>> {
        let limit = limit.min(i64::MAX as usize) as i64;
        let preview_chars = preview_chars.clamp(1, i64::MAX as usize) as i64;
        let query = query.map(str::trim).filter(|q| !q.is_empty());
        let entries = match query {
            Some(q) => {
                let mut stmt = self.conn.prepare(&format!(
                    "SELECT {SUMMARY_COLUMNS} FROM entries
                     WHERE klipp_contains(content, :needle) OR klipp_contains(COALESCE(source_name, ''), :needle)
                     {ORDER} LIMIT :limit"
                ))?;
                stmt.query_map(
                    rusqlite::named_params! {
                        ":preview_chars": preview_chars,
                        ":needle": q.to_lowercase(),
                        ":limit": limit,
                    },
                    row_to_summary,
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?
            }
            None => {
                let mut stmt = self.conn.prepare(&format!(
                    "SELECT {SUMMARY_COLUMNS} FROM entries {ORDER} LIMIT :limit"
                ))?;
                stmt.query_map(
                    rusqlite::named_params! { ":preview_chars": preview_chars, ":limit": limit },
                    row_to_summary,
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?
            }
        };
        Ok(entries)
    }

    pub fn get(&self, id: i64) -> Result<Option<Entry>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {ENTRY_COLUMNS} FROM entries WHERE id = ?1"),
                [id],
                row_to_entry,
            )
            .optional()?)
    }

    /// The full PNG of an image entry.
    pub fn image_png(&self, id: i64) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn
            .query_row("SELECT png FROM images WHERE entry_id = ?1", [id], |r| r.get(0))
            .optional()?)
    }

    /// The thumbnail PNG of an image entry.
    pub fn image_thumbnail(&self, id: i64) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn
            .query_row("SELECT thumbnail FROM images WHERE entry_id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// The most recently copied or used entry, pinned or not.
    pub fn newest(&self) -> Result<Option<Entry>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {ENTRY_COLUMNS} FROM entries ORDER BY last_used_at DESC, id DESC LIMIT 1"),
                [],
                row_to_entry,
            )
            .optional()?)
    }

    /// Marks an entry as just used (e.g. pasted from the popup), moving it to the top.
    pub fn touch(&mut self, id: i64) -> Result<bool> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let stamp = Self::next_stamp(&tx)?;
        let n = tx.execute(
            "UPDATE entries SET last_used_at = ?1 WHERE id = ?2",
            params![stamp, id],
        )?;
        tx.commit()?;
        Ok(n > 0)
    }

    pub fn set_pinned(&mut self, id: i64, pinned: bool) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE entries SET pinned = ?1 WHERE id = ?2",
            params![pinned, id],
        )?;
        Ok(n > 0)
    }

    pub fn delete(&mut self, id: i64) -> Result<bool> {
        let deleted = self.conn.execute("DELETE FROM entries WHERE id = ?1", [id])? > 0;
        if deleted {
            self.flush_deleted();
        }
        Ok(deleted)
    }

    /// Deletes all entries (or only unpinned ones). Returns how many were removed.
    pub fn clear(&mut self, keep_pinned: bool) -> Result<usize> {
        let sql = if keep_pinned {
            "DELETE FROM entries WHERE pinned = 0"
        } else {
            "DELETE FROM entries"
        };
        let n = self.conn.execute(sql, [])?;
        if n > 0 {
            self.flush_deleted();
        }
        Ok(n)
    }

    /// Copies the WAL into the main file and truncates it, so deleted content does
    /// not linger in the log. Best effort: if another connection is reading, the
    /// next checkpoint finishes the job.
    fn flush_deleted(&self) {
        let _ = self
            .conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    }

    /// Captures entry `id` so that [`Store::restore`] can bring it back after a delete.
    pub fn snapshot(&self, id: i64) -> Result<Option<Snapshot>> {
        let Some(entry) = self.get(id)? else {
            return Ok(None);
        };
        let (hash, byte_size, char_count): (String, i64, i64) = self.conn.query_row(
            "SELECT hash, byte_size, char_count FROM entries WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let images: Option<(Vec<u8>, Vec<u8>)> = self
            .conn
            .query_row(
                "SELECT png, thumbnail FROM images WHERE entry_id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (png, thumbnail) = images.map_or((None, None), |(p, t)| (Some(p), Some(t)));
        Ok(Some(Snapshot {
            entry,
            hash,
            byte_size,
            char_count,
            png,
            thumbnail,
        }))
    }

    /// Puts a snapshotted entry back with its original id. Returns `false` (and
    /// changes nothing) if the same content was copied again in the meantime.
    pub fn restore(&mut self, snap: &Snapshot) -> Result<bool> {
        let e = &snap.entry;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let taken: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM entries WHERE hash = ?1 OR id = ?2)",
            params![snap.hash, e.id],
            |r| r.get(0),
        )?;
        if taken {
            return Ok(false);
        }
        let (width, height) = e.image_size.map_or((None, None), |(w, h)| (Some(w), Some(h)));
        tx.execute(
            "INSERT INTO entries (id, kind, content, hash, byte_size, char_count, html, rtf, width, height,
                 source_name, source_id, pinned, created_at, last_used_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                e.id,
                e.kind.as_str(),
                e.content,
                snap.hash,
                snap.byte_size,
                snap.char_count,
                e.html,
                e.rtf,
                width,
                height,
                e.source.as_ref().map(|s| s.name.as_str()),
                e.source.as_ref().and_then(|s| s.id.as_deref()),
                e.pinned,
                e.created_at,
                e.last_used_at
            ],
        )?;
        if let (Some(png), Some(thumbnail)) = (&snap.png, &snap.thumbnail) {
            tx.execute(
                "INSERT INTO images (entry_id, png, thumbnail) VALUES (?1, ?2, ?3)",
                params![e.id, png, thumbnail],
            )?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// How many unpinned entries a limit of `max_items` would remove.
    pub fn count_over_limit(&self, max_items: usize) -> Result<usize> {
        Ok(self.count_unpinned()?.saturating_sub(max_items))
    }

    pub fn count_unpinned(&self) -> Result<usize> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM entries WHERE pinned = 0", [], |r| r.get(0))?;
        Ok(n as usize)
    }

    pub fn count(&self) -> Result<usize> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM entries", [], |r| r.get(0))?;
        Ok(n as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contents(store: &Store) -> Vec<String> {
        store
            .list(100, None, 1000)
            .unwrap()
            .into_iter()
            .map(|e| e.preview)
            .collect()
    }

    #[test]
    fn newest_first_and_dedupes() {
        let mut s = Store::open_in_memory().unwrap();
        assert!(matches!(s.insert_text("a", 10).unwrap(), InsertOutcome::Added(_)));
        s.insert_text("b", 10).unwrap();
        assert!(matches!(
            s.insert_text("a", 10).unwrap(),
            InsertOutcome::Bumped(_)
        ));
        assert_eq!(contents(&s), ["a", "b"]);
        assert_eq!(s.count().unwrap(), 2);
    }

    #[test]
    fn skips_empty_and_huge() {
        let mut s = Store::open_in_memory().unwrap();
        assert_eq!(s.insert_text("", 10).unwrap(), InsertOutcome::Skipped);
        assert_eq!(s.insert_text("  \n\t", 10).unwrap(), InsertOutcome::Skipped);
        let huge = "x".repeat(MAX_TEXT_BYTES + 1);
        assert_eq!(s.insert_text(&huge, 10).unwrap(), InsertOutcome::Skipped);
        assert_eq!(s.count().unwrap(), 0);
    }

    #[test]
    fn prunes_oldest_unpinned_only() {
        let mut s = Store::open_in_memory().unwrap();
        let InsertOutcome::Added(first) = s.insert_text("first", 3).unwrap() else {
            panic!()
        };
        s.set_pinned(first, true).unwrap();
        for t in ["b", "c", "d", "e"] {
            s.insert_text(t, 3).unwrap();
        }
        // "first" is pinned, so it survives and does not count towards the limit.
        assert_eq!(contents(&s), ["first", "e", "d", "c"]);
    }

    #[test]
    fn touch_moves_to_top() {
        let mut s = Store::open_in_memory().unwrap();
        let InsertOutcome::Added(a) = s.insert_text("a", 10).unwrap() else {
            panic!()
        };
        s.insert_text("b", 10).unwrap();
        assert!(s.touch(a).unwrap());
        assert_eq!(contents(&s), ["a", "b"]);
        assert!(!s.touch(9999).unwrap());
    }

    #[test]
    fn search_escapes_wildcards() {
        let mut s = Store::open_in_memory().unwrap();
        for t in [
            "100% done",
            "100 percent",
            "snake_case",
            "snakeXcase",
            "Hello World",
        ] {
            s.insert_text(t, 10).unwrap();
        }
        let find = |q: &str| -> Vec<String> {
            s.list(10, Some(q), 1000)
                .unwrap()
                .into_iter()
                .map(|e| e.preview)
                .collect()
        };
        assert_eq!(find("100%"), ["100% done"]);
        assert_eq!(find("e_c"), ["snake_case"]);
        assert_eq!(find("hello"), ["Hello World"]);
        assert_eq!(find("   ").len(), 5);
    }

    #[test]
    fn search_folds_unicode_case() {
        let mut s = Store::open_in_memory().unwrap();
        s.insert_text("Tiếng VIỆT", 10).unwrap();
        s.insert_text("other", 10).unwrap();
        let hits = s.list(10, Some("việt"), 100).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].preview, "Tiếng VIỆT");
    }

    #[test]
    fn clear_and_delete() {
        let mut s = Store::open_in_memory().unwrap();
        let InsertOutcome::Added(a) = s.insert_text("a", 10).unwrap() else {
            panic!()
        };
        s.insert_text("b", 10).unwrap();
        s.insert_text("c", 10).unwrap();
        s.set_pinned(a, true).unwrap();
        assert_eq!(s.clear(true).unwrap(), 2);
        assert_eq!(contents(&s), ["a"]);
        assert!(s.delete(a).unwrap());
        assert!(!s.delete(a).unwrap());
        assert_eq!(s.count().unwrap(), 0);
    }

    #[test]
    fn persists_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/history.sqlite3");
        {
            let mut s = Store::open(&path).unwrap();
            s.insert_text("kept", 10).unwrap();
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(contents(&s), ["kept"]);
        assert!(s.get(1).unwrap().is_some());
    }

    #[test]
    fn list_reads_only_a_preview() {
        let mut s = Store::open_in_memory().unwrap();
        s.insert_text("héllo wörld", 10).unwrap();
        let e = &s.list(10, None, 5).unwrap()[0];
        assert_eq!(e.preview, "héllo");
        assert_eq!(e.char_count, 11);
        assert!(e.is_truncated());
        let full = &s.list(10, None, 50).unwrap()[0];
        assert!(!full.is_truncated());
    }

    #[test]
    fn rejects_newer_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.sqlite3");
        Store::open(&path).unwrap();
        Connection::open(&path)
            .unwrap()
            .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        assert!(matches!(Store::open(&path), Err(Error::NewerSchema { .. })));
    }

    #[test]
    fn concurrent_writers_do_not_lose_entries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.sqlite3");
        Store::open(&path).unwrap();
        let threads: Vec<_> = (0..4)
            .map(|t| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let mut s = Store::open(&path).unwrap();
                    for i in 0..50 {
                        s.insert_text(&format!("{t}-{i}"), 10_000).unwrap();
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert_eq!(Store::open(&path).unwrap().count().unwrap(), 200);
    }

    #[cfg(unix)]
    #[test]
    fn database_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new/h.sqlite3");
        Store::open(&path).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
    }

    #[test]
    fn ids_are_not_reused() {
        let mut s = Store::open_in_memory().unwrap();
        let InsertOutcome::Added(a) = s.insert_text("a", 10).unwrap() else {
            panic!()
        };
        s.delete(a).unwrap();
        let InsertOutcome::Added(b) = s.insert_text("b", 10).unwrap() else {
            panic!()
        };
        assert_ne!(a, b);
    }

    #[test]
    fn embedded_nul_does_not_hide_content() {
        let mut s = Store::open_in_memory().unwrap();
        s.insert_text("visible\0hidden secret", 10).unwrap();
        let e = &s.list(10, None, 400).unwrap()[0];
        assert_eq!(e.preview, "visible\0hidden secret");
        assert_eq!(e.char_count, 21);
        assert!(!e.is_truncated());
        assert_eq!(s.list(10, Some("SECRET"), 400).unwrap().len(), 1);
    }

    #[test]
    fn counts_unpinned() {
        let mut s = Store::open_in_memory().unwrap();
        let InsertOutcome::Added(a) = s.insert_text("a", 10).unwrap() else {
            panic!()
        };
        s.insert_text("b", 10).unwrap();
        s.set_pinned(a, true).unwrap();
        assert_eq!(s.count_unpinned().unwrap(), 1);
    }

    #[test]
    fn newest_ignores_pinning() {
        let mut s = Store::open_in_memory().unwrap();
        let InsertOutcome::Added(a) = s.insert_text("old pinned", 10).unwrap() else {
            panic!()
        };
        s.set_pinned(a, true).unwrap();
        s.insert_text("fresh", 10).unwrap();
        assert_eq!(s.newest().unwrap().unwrap().content, "fresh");
        assert!(Store::open_in_memory().unwrap().newest().unwrap().is_none());
    }

    #[test]
    fn keeps_formatting_and_source_and_updates_them_on_bump() {
        let mut s = Store::open_in_memory().unwrap();
        let safari = Source {
            name: "Safari".into(),
            id: Some("com.apple.Safari".into()),
        };
        let clip = Clip::Text {
            text: "hello".into(),
            html: Some("<b>hello</b>".into()),
            rtf: None,
        };
        let InsertOutcome::Added(id) = s.insert(&clip, Some(&safari), 10).unwrap() else {
            panic!()
        };
        let e = s.get(id).unwrap().unwrap();
        assert!(e.has_formatting());
        assert_eq!(e.source.as_ref().unwrap().name, "Safari");
        let summary = &s.list(10, None, 100).unwrap()[0];
        assert!(summary.has_formatting);
        assert_eq!(summary.source_name.as_deref(), Some("Safari"));

        // Same text copied again as plain text, from an unknown app.
        assert!(matches!(
            s.insert_text("hello", 10).unwrap(),
            InsertOutcome::Bumped(_)
        ));
        let e = s.get(id).unwrap().unwrap();
        assert!(!e.has_formatting(), "formatting follows the latest copy");
        assert_eq!(e.source.unwrap().name, "Safari", "source is kept when unknown");
    }

    #[test]
    fn search_matches_source_app() {
        let mut s = Store::open_in_memory().unwrap();
        let notes = Source {
            name: "Notes".into(),
            id: None,
        };
        s.insert(&Clip::plain("shopping list"), Some(&notes), 10).unwrap();
        s.insert_text("other", 10).unwrap();
        let hits = s.list(10, Some("notes"), 100).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].preview, "shopping list");
    }

    #[test]
    fn stores_images_and_deletes_their_data() {
        let mut s = Store::open_in_memory().unwrap();
        let img = crate::imaging::prepare(&crate::imaging::test_png(64, 32)).unwrap();
        let InsertOutcome::Added(id) = s.insert(&Clip::Image(img.clone()), None, 10).unwrap() else {
            panic!()
        };
        // The same image again is a bump, not a second entry.
        assert!(
            matches!(s.insert(&Clip::Image(img.clone()), None, 10).unwrap(), InsertOutcome::Bumped(i) if i == id)
        );
        let summary = &s.list(10, None, 100).unwrap()[0];
        assert_eq!(summary.kind, EntryKind::Image);
        assert_eq!(summary.image_size, Some((64, 32)));
        assert_eq!(s.image_png(id).unwrap().unwrap(), img.png);
        assert!(s.image_thumbnail(id).unwrap().is_some());

        // Pruning (and deleting) takes the image data with it.
        for i in 0..3 {
            s.insert_text(&format!("t{i}"), 2).unwrap();
        }
        assert!(s.get(id).unwrap().is_none());
        assert!(s.image_png(id).unwrap().is_none());
    }

    #[test]
    fn migrates_a_version_1_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.sqlite3");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE entries (
                    id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, content TEXT NOT NULL,
                    hash TEXT NOT NULL UNIQUE, byte_size INTEGER NOT NULL, char_count INTEGER NOT NULL,
                    pinned INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, last_used_at INTEGER NOT NULL);
                 INSERT INTO entries (kind, content, hash, byte_size, char_count, created_at, last_used_at)
                     VALUES ('text', 'old entry', 'h1', 9, 9, 1, 1);
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        }
        let s = Store::open(&path).unwrap();
        let e = &s.list(10, None, 100).unwrap()[0];
        assert_eq!(e.preview, "old entry");
        assert!(!e.has_formatting);
        assert_eq!(e.source_name, None);
    }

    #[test]
    fn snapshot_and_restore_brings_an_entry_back_exactly() {
        let mut s = Store::open_in_memory().unwrap();
        let notes = Source {
            name: "Notes".into(),
            id: Some("com.apple.Notes".into()),
        };
        let clip = Clip::Text {
            text: "keep me".into(),
            html: Some("<i>keep me</i>".into()),
            rtf: None,
        };
        let InsertOutcome::Added(id) = s.insert(&clip, Some(&notes), 10).unwrap() else {
            panic!()
        };
        s.set_pinned(id, true).unwrap();
        s.insert_text("newer", 10).unwrap();
        let before = s.get(id).unwrap().unwrap();

        let snap = s.snapshot(id).unwrap().unwrap();
        assert!(s.delete(id).unwrap());
        assert!(s.restore(&snap).unwrap());
        assert_eq!(s.get(id).unwrap().unwrap(), before);
        // Restoring twice does nothing.
        assert!(!s.restore(&snap).unwrap());
    }

    #[test]
    fn restore_gives_way_to_a_recopy_and_keeps_images() {
        let mut s = Store::open_in_memory().unwrap();
        let img = crate::imaging::prepare(&crate::imaging::test_png(8, 8)).unwrap();
        let InsertOutcome::Added(id) = s.insert(&Clip::Image(img.clone()), None, 10).unwrap() else {
            panic!()
        };
        let snap = s.snapshot(id).unwrap().unwrap();
        s.delete(id).unwrap();
        assert!(s.restore(&snap).unwrap());
        assert_eq!(s.image_png(id).unwrap().unwrap(), img.png);

        let InsertOutcome::Added(t) = s.insert_text("x", 10).unwrap() else {
            panic!()
        };
        let snap = s.snapshot(t).unwrap().unwrap();
        s.delete(t).unwrap();
        s.insert_text("x", 10).unwrap(); // copied again before Undo
        assert!(!s.restore(&snap).unwrap());
        assert_eq!(s.count_over_limit(1).unwrap(), 1);
    }
}
