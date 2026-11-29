//! Clipboard history stored in SQLite.
//!
//! Entries are de-duplicated by content hash: copying something that is already in
//! the history moves it back to the top instead of adding a second copy.
//!
//! Clipboard history can hold secrets, so the database is created readable by its
//! owner only, and deleted rows are overwritten (`secure_delete`) and flushed out of
//! the write-ahead log.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};

use crate::{Error, Result, fsutil};

/// Text larger than this is not recorded (it is almost never something you want to
/// re-paste from history, and it would bloat the database).
pub const MAX_TEXT_BYTES: usize = 1024 * 1024;

const SCHEMA_VERSION: i64 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Text,
}

impl EntryKind {
    fn as_str(self) -> &'static str {
        match self {
            EntryKind::Text => "text",
        }
    }

    fn from_db(s: &str) -> rusqlite::Result<EntryKind> {
        match s {
            "text" => Ok(EntryKind::Text),
            other => Err(rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                format!("unknown entry kind `{other}`").into(),
            )),
        }
    }
}

/// A full history entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub kind: EntryKind,
    pub content: String,
    pub pinned: bool,
    /// Unix time in milliseconds.
    pub created_at: i64,
    /// Unix time in milliseconds, strictly increasing across the table so that
    /// ordering by it is always well-defined.
    pub last_used_at: i64,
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

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn content_hash(kind: EntryKind, content: &str) -> String {
    let mut h = Sha256::new();
    h.update(kind.as_str().as_bytes());
    h.update([0u8]);
    h.update(content.as_bytes());
    hex::encode(h.finalize())
}

fn row_to_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
    let kind: String = row.get("kind")?;
    Ok(Entry {
        id: row.get("id")?,
        kind: EntryKind::from_db(&kind)?,
        content: row.get("content")?,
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
        pinned: row.get("pinned")?,
        created_at: row.get("created_at")?,
        last_used_at: row.get("last_used_at")?,
    })
}

const ENTRY_COLUMNS: &str = "id, kind, content, pinned, created_at, last_used_at";
const SUMMARY_COLUMNS: &str = "id, kind, klipp_preview(content, :preview_chars) AS preview, \
     char_count, pinned, created_at, last_used_at";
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

impl Store {
    /// Opens (or creates) the database at `path`. New directories and the database
    /// files are made private to the current user.
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(dir) = path.parent() {
            fsutil::create_private_dir(dir)?;
        }
        fsutil::make_private_file(path)?;
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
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
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "secure_delete", "ON")?;
        register_functions(&conn)?;
        let mut store = Store { conn };
        store.migrate()?;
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

    /// Records copied text, then trims the history to `max_items` unpinned entries.
    pub fn insert_text(&mut self, text: &str, max_items: usize) -> Result<InsertOutcome> {
        if text.trim().is_empty() || text.len() > MAX_TEXT_BYTES {
            return Ok(InsertOutcome::Skipped);
        }
        let kind = EntryKind::Text;
        let hash = content_hash(kind, text);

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
                    "UPDATE entries SET last_used_at = ?1 WHERE id = ?2",
                    params![stamp, id],
                )?;
                InsertOutcome::Bumped(id)
            }
            None => {
                tx.execute(
                    "INSERT INTO entries (kind, content, hash, byte_size, char_count, created_at, last_used_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                    params![
                        kind.as_str(),
                        text,
                        hash,
                        text.len() as i64,
                        text.chars().count() as i64,
                        stamp
                    ],
                )?;
                InsertOutcome::Added(tx.last_insert_rowid())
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
                     WHERE klipp_contains(content, :needle) {ORDER} LIMIT :limit"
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
}
