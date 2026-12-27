//! SQLite storage of the clipboard history. One writer connection owned by
//! the storage worker; every retention rule takes the time as a parameter so
//! tests can use a fake clock.
use rusqlite::{params, params_from_iter, types::Value, Connection, OptionalExtension};
use std::path::Path;

const SCHEMA_VERSION: i64 = 2;
pub const DAY_MS: i64 = 86_400_000;
/// Sort group of an item: pinned (2), with a comment (1), the rest (0).
const RANK: &str = "(CASE WHEN i.pinned<>0 THEN 2 WHEN trim(i.comment)<>'' THEN 1 ELSE 0 END)";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Policy {
    pub max_items: usize,
    /// 0: keep without a time limit.
    pub retention_days: u32,
    pub max_total_bytes: u64,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            max_items: 100,
            retention_days: 30,
            max_total_bytes: 256 << 20,
        }
    }
}

/// A capture with the newest item's text this soon after it is the same
/// copy, written in two steps.
const REPEAT_MS: i64 = 2000;

pub struct FormatRow {
    pub key: String,
    pub derived: bool,
    pub data: Vec<u8>,
}

pub struct NewItem {
    pub captured_ms: i64,
    pub kind: &'static str,
    pub summary: String,
    pub search_text: String,
    pub meta: String,
    pub reduced: bool,
    pub formats: Vec<FormatRow>,
    /// (`table` | `thumb`, bytes)
    pub previews: Vec<(&'static str, Vec<u8>)>,
}

#[derive(Clone, Debug)]
pub struct ItemMeta {
    pub id: i64,
    pub captured_ms: i64,
    pub kind: String,
    pub summary: String,
    pub meta: String,
    pub bytes: i64,
    pub reduced: bool,
    pub has_thumb: bool,
    /// The user's own note on the item.
    pub comment: String,
    /// Pinned: listed first and never removed by the retention rules.
    pub pinned: bool,
}

impl ItemMeta {
    /// Where the item sorts: pinned (2), with a comment (1), the rest (0).
    pub fn rank(&self) -> i64 {
        if self.pinned {
            2
        } else if !self.comment.trim().is_empty() {
            1
        } else {
            0
        }
    }
    /// The paging cursor after this item.
    pub fn cursor(&self) -> (i64, i64, i64) {
        (self.rank(), self.captured_ms, self.id)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    /// "" for every kind, else text | link | table | image.
    pub kind: String,
    pub search: String,
    /// Continue after this (rank, captured_ms, id): see [`ItemMeta::cursor`].
    pub after: Option<(i64, i64, i64)>,
    pub limit: usize,
}

#[derive(Debug)]
pub enum InsertError {
    TooLarge,
    Db(rusqlite::Error),
}

impl From<rusqlite::Error> for InsertError {
    fn from(e: rusqlite::Error) -> Self {
        InsertError::Db(e)
    }
}

pub struct Store {
    conn: Connection,
}

/// Why the history file could not be opened.
enum Trouble {
    /// The file itself is broken: it is put aside and a new one begins.
    Damaged(String),
    /// Everything else (a full disk, another program holding the file, a file
    /// of a newer version): the file is good and stays where it is.
    Other(String),
}

impl From<rusqlite::Error> for Trouble {
    fn from(e: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
        match e.sqlite_error_code() {
            Some(DatabaseCorrupt | NotADatabase) => Trouble::Damaged(e.to_string()),
            _ => Trouble::Other(e.to_string()),
        }
    }
}

fn init(conn: &Connection) -> rusqlite::Result<()> {
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(std::time::Duration::from_secs(3))?;
    // What is deleted (a copied password) must not stay readable in the file.
    conn.pragma_update(None, "secure_delete", "ON")?;
    // WAL is only meaningful for a file database; ignore the answer.
    let _ = conn.pragma_update(None, "journal_mode", "WAL");
    conn.pragma_update(None, "synchronous", "FULL")?;
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(rusqlite::Error::InvalidParameterName(
            "newer clipboard database".into(),
        ));
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS items(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            captured_at INTEGER NOT NULL,
            kind TEXT NOT NULL,
            summary TEXT NOT NULL,
            search_text TEXT NOT NULL,
            meta TEXT NOT NULL DEFAULT '',
            total_bytes INTEGER NOT NULL,
            reduced INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS items_order ON items(captured_at DESC, id DESC);
        CREATE TABLE IF NOT EXISTS item_formats(
            item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
            format_key TEXT NOT NULL,
            derived INTEGER NOT NULL DEFAULT 0,
            post_order INTEGER NOT NULL,
            data BLOB NOT NULL,
            PRIMARY KEY(item_id, format_key)
        );
        CREATE TABLE IF NOT EXISTS item_previews(
            item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
            kind TEXT NOT NULL,
            data BLOB NOT NULL,
            PRIMARY KEY(item_id, kind)
        );",
    )?;
    // Version 2: the user's comment and pin on an item.
    let has = |col: &str| -> rusqlite::Result<bool> {
        let n: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('items') WHERE name=?1",
            [col],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    };
    if !has("comment")? {
        conn.execute_batch("ALTER TABLE items ADD COLUMN comment TEXT NOT NULL DEFAULT ''")?;
    }
    if !has("pinned")? {
        conn.execute_batch("ALTER TABLE items ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0")?;
    }
    if version != SCHEMA_VERSION {
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    }
    Ok(())
}

impl Store {
    /// Opens the database. A damaged file is kept next to the new one under
    /// another name and the history starts empty; the note says so. A good
    /// file that cannot be opened right now is left alone.
    pub fn open(path: &Path) -> Result<(Self, Option<String>), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let try_open = || -> Result<Connection, Trouble> {
            let conn = Connection::open(path)?;
            init(&conn)?;
            let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
            if check != "ok" {
                return Err(Trouble::Damaged(check));
            }
            Ok(conn)
        };
        let why = match try_open() {
            Ok(conn) => return Ok((Self { conn }, None)),
            Err(Trouble::Other(why)) => return Err(why),
            Err(Trouble::Damaged(why)) => why,
        };
        let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
        let kept = path.with_extension(format!("corrupt-{stamp}.db"));
        for ext in ["", "-wal", "-shm"] {
            let mut from = path.as_os_str().to_owned();
            from.push(ext);
            let mut to = kept.as_os_str().to_owned();
            to.push(ext);
            let _ = std::fs::rename(from, to);
        }
        let conn = Connection::open(path).map_err(|e| format!("{why}; {e}"))?;
        init(&conn).map_err(|e| e.to_string())?;
        Ok((
            Self { conn },
            Some(format!(
                "기록 파일이 손상되어 {} 로 보관하고 빈 기록으로 시작했어요",
                kept.display()
            )),
        ))
    }

    #[cfg(test)]
    pub fn memory() -> Self {
        let conn = Connection::open_in_memory().unwrap();
        init(&conn).unwrap();
        Self { conn }
    }

    /// Stores one item and applies the retention rules in the same
    /// transaction. An item larger than the whole budget is skipped without
    /// deleting anything.
    pub fn insert(
        &mut self,
        item: &NewItem,
        policy: &Policy,
        now_ms: i64,
    ) -> Result<i64, InsertError> {
        let total: u64 = item.formats.iter().map(|f| f.data.len() as u64).sum();
        if total > policy.max_total_bytes {
            return Err(InsertError::TooLarge);
        }
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO items(captured_at,kind,summary,search_text,meta,total_bytes,reduced)
             VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                item.captured_ms,
                item.kind,
                item.summary,
                item.search_text,
                item.meta,
                total as i64,
                item.reduced
            ],
        )?;
        let id = tx.last_insert_rowid();
        for (order, f) in item.formats.iter().enumerate() {
            tx.execute(
                "INSERT INTO item_formats(item_id,format_key,derived,post_order,data) VALUES(?1,?2,?3,?4,?5)",
                params![id, f.key, f.derived, order as i64, f.data],
            )?;
        }
        for (kind, data) in &item.previews {
            tx.execute(
                "INSERT INTO item_previews(item_id,kind,data) VALUES(?1,?2,?3)",
                params![id, kind, data],
            )?;
        }
        retention(&tx, policy, now_ms, Some(id))?;
        tx.commit()?;
        Ok(id)
    }

    /// Stores a capture unless it repeats an item already stored.
    ///
    /// Many programs announce one copy twice (two clipboard updates), and a
    /// user may copy the same thing again. The same content as a stored
    /// item only moves that item to the top. The same text with other
    /// formats right after the newest item (a program finishing its write)
    /// replaces it.
    pub fn insert_unless_repeat(
        &mut self,
        item: &NewItem,
        policy: &Policy,
        now_ms: i64,
    ) -> Result<i64, InsertError> {
        let total: i64 = item.formats.iter().map(|f| f.data.len() as i64).sum();
        let same: Vec<(i64, i64)> = {
            let mut st = self.conn.prepare(
                "SELECT id,captured_at FROM items
                 WHERE kind=?1 AND total_bytes=?2 AND search_text=?3
                 ORDER BY captured_at DESC, id DESC LIMIT 8",
            )?;
            let rows = st.query_map(params![item.kind, total, item.search_text], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for (id, at) in same {
            if self.same_formats(id, &item.formats)? {
                self.conn.execute(
                    "UPDATE items SET captured_at=?2 WHERE id=?1",
                    params![id, at.max(item.captured_ms)],
                )?;
                return Ok(id);
            }
        }
        type Newest = (i64, i64, String, String, String, bool);
        let newest: Option<Newest> = self
            .conn
            .query_row(
                "SELECT id,captured_at,kind,search_text,comment,pinned FROM items
                 ORDER BY captured_at DESC, id DESC LIMIT 1",
                [],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get::<_, i64>(5)? != 0,
                    ))
                },
            )
            .optional()?;
        let first_half = newest.filter(|(_, at, kind, text, ..)| {
            kind == item.kind
                && !text.is_empty()
                && *text == item.search_text
                && (0..=REPEAT_MS).contains(&(item.captured_ms - at))
        });
        let id = self.insert(item, policy, now_ms)?;
        if let Some((old, _, _, _, comment, pinned)) = first_half {
            // The item may be an older one that was pinned or has a comment
            // and only came to the top again: what the user put on it stays.
            if pinned || !comment.is_empty() {
                self.conn.execute(
                    "UPDATE items SET comment=?2, pinned=?3 WHERE id=?1",
                    params![id, comment, pinned as i64],
                )?;
            }
            self.delete(old)?;
        }
        Ok(id)
    }

    fn same_formats(&self, id: i64, formats: &[FormatRow]) -> rusqlite::Result<bool> {
        let stored = self.formats(id)?;
        Ok(stored.len() == formats.len()
            && stored
                .iter()
                .zip(formats)
                .all(|((k, d), f)| *k == f.key && *d == f.data))
    }

    /// Time, count, then capacity. Returns the number of deleted items.
    pub fn apply_retention(&mut self, policy: &Policy, now_ms: i64) -> rusqlite::Result<usize> {
        let tx = self.conn.transaction()?;
        let n = retention(&tx, policy, now_ms, None)?;
        tx.commit()?;
        Ok(n)
    }

    /// How many items the time and count rules of `policy` would delete now.
    pub fn would_delete(&self, policy: &Policy, now_ms: i64) -> rusqlite::Result<i64> {
        let cutoff = match policy.retention_days {
            0 => i64::MIN,
            days => now_ms - days as i64 * DAY_MS,
        };
        self.conn.query_row(
            "SELECT COUNT(*) FROM items WHERE pinned=0 AND (captured_at<?1 OR id NOT IN
             (SELECT id FROM items WHERE pinned=0
              ORDER BY captured_at DESC, id DESC LIMIT ?2))",
            params![cutoff, policy.max_items as i64],
            |r| r.get(0),
        )
    }

    pub fn list(&self, q: &Query) -> rusqlite::Result<Vec<ItemMeta>> {
        let mut sql = String::from(
            "SELECT i.id,i.captured_at,i.kind,i.summary,i.meta,i.total_bytes,i.reduced,
                EXISTS(SELECT 1 FROM item_previews p WHERE p.item_id=i.id AND p.kind='thumb'),
                i.comment,i.pinned
             FROM items i WHERE 1=1",
        );
        let mut args: Vec<Value> = vec![];
        if !q.kind.is_empty() {
            sql.push_str(" AND i.kind=?");
            args.push(Value::Text(q.kind.clone()));
        }
        if !q.search.trim().is_empty() {
            sql.push_str(" AND (i.search_text LIKE ? ESCAPE '\\' OR i.comment LIKE ? ESCAPE '\\')");
            let esc = q
                .search
                .trim()
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            args.push(Value::Text(format!("%{esc}%")));
            args.push(Value::Text(format!("%{esc}%")));
        }
        if let Some((rank, ms, id)) = q.after {
            sql.push_str(&format!(
                " AND ({RANK}<? OR ({RANK}=? AND (i.captured_at<? OR (i.captured_at=? AND i.id<?))))"
            ));
            args.push(Value::Integer(rank));
            args.push(Value::Integer(rank));
            args.push(Value::Integer(ms));
            args.push(Value::Integer(ms));
            args.push(Value::Integer(id));
        }
        // Pinned first, then those with a comment, then newest first.
        sql.push_str(&format!(
            " ORDER BY {RANK} DESC, i.captured_at DESC, i.id DESC LIMIT ?"
        ));
        args.push(Value::Integer(q.limit.max(1) as i64));
        let mut st = self.conn.prepare(&sql)?;
        let rows = st.query_map(params_from_iter(args), |r| {
            Ok(ItemMeta {
                id: r.get(0)?,
                captured_ms: r.get(1)?,
                kind: r.get(2)?,
                summary: r.get(3)?,
                meta: r.get(4)?,
                bytes: r.get(5)?,
                reduced: r.get(6)?,
                has_thumb: r.get(7)?,
                comment: r.get(8)?,
                pinned: r.get::<_, i64>(9)? != 0,
            })
        })?;
        rows.collect()
    }

    /// Restore bytes in posting order.
    pub fn formats(&self, id: i64) -> rusqlite::Result<Vec<(String, Vec<u8>)>> {
        let mut st = self.conn.prepare(
            "SELECT format_key,data FROM item_formats WHERE item_id=?1 ORDER BY post_order",
        )?;
        let rows = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect()
    }

    pub fn format(&self, id: i64, key: &str) -> rusqlite::Result<Option<Vec<u8>>> {
        self.conn
            .query_row(
                "SELECT data FROM item_formats WHERE item_id=?1 AND format_key=?2",
                params![id, key],
                |r| r.get(0),
            )
            .optional()
    }

    pub fn preview(&self, id: i64, kind: &str) -> rusqlite::Result<Option<Vec<u8>>> {
        self.conn
            .query_row(
                "SELECT data FROM item_previews WHERE item_id=?1 AND kind=?2",
                params![id, kind],
                |r| r.get(0),
            )
            .optional()
    }

    pub fn set_comment(&mut self, id: i64, comment: &str) -> rusqlite::Result<usize> {
        self.conn.execute(
            "UPDATE items SET comment=?2 WHERE id=?1",
            params![id, comment.trim()],
        )
    }
    pub fn set_pinned(&mut self, id: i64, pinned: bool) -> rusqlite::Result<usize> {
        self.conn.execute(
            "UPDATE items SET pinned=?2 WHERE id=?1",
            params![id, pinned as i64],
        )
    }
    pub fn delete(&mut self, id: i64) -> rusqlite::Result<usize> {
        self.conn.execute("DELETE FROM items WHERE id=?1", [id])
    }
    /// Clears what was copied before `ms`, except pinned items and items
    /// with a comment: those are promised to stay.
    pub fn delete_before(&mut self, ms: i64) -> rusqlite::Result<usize> {
        self.conn.execute(
            "DELETE FROM items WHERE captured_at<?1 AND pinned=0 AND trim(comment)=''",
            [ms],
        )
    }
    /// Clears the history except pinned items and items with a comment.
    pub fn delete_unprotected(&mut self) -> rusqlite::Result<usize> {
        let n = self
            .conn
            .execute("DELETE FROM items WHERE pinned=0 AND trim(comment)=''", [])?;
        self.shrink();
        Ok(n)
    }
    pub fn delete_all(&mut self) -> rusqlite::Result<usize> {
        let n = self.conn.execute("DELETE FROM items", [])?;
        self.shrink();
        Ok(n)
    }
    /// Gives the space of deleted items back to the disk.
    fn shrink(&mut self) {
        let _ = self.conn.execute_batch("VACUUM;");
        self.empty_log();
    }
    /// The log still holds what was deleted until it is written over.
    pub fn empty_log(&mut self) {
        let _ = self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }
    pub fn count(&self) -> rusqlite::Result<i64> {
        self.conn
            .query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0))
    }
    pub fn total_bytes(&self) -> rusqlite::Result<i64> {
        self.conn
            .query_row("SELECT COALESCE(SUM(total_bytes),0) FROM items", [], |r| {
                r.get(0)
            })
    }
}

/// Applies the rules; `new` is an item that was just stored and stays.
/// Pinned items stay too, and count toward neither the number kept nor the
/// room: enough of them would otherwise push out every new copy at once.
fn retention(
    tx: &Connection,
    p: &Policy,
    now_ms: i64,
    new: Option<i64>,
) -> rusqlite::Result<usize> {
    let mut deleted = 0;
    if p.retention_days > 0 {
        let cutoff = now_ms - p.retention_days as i64 * DAY_MS;
        deleted += tx.execute(
            "DELETE FROM items WHERE pinned=0 AND captured_at<?1",
            [cutoff],
        )?;
    }
    deleted += tx.execute(
        "DELETE FROM items WHERE id IN
         (SELECT id FROM items WHERE pinned=0
          ORDER BY captured_at DESC, id DESC LIMIT -1 OFFSET ?1)",
        [p.max_items as i64],
    )?;
    let mut total: i64 = tx.query_row(
        "SELECT COALESCE(SUM(total_bytes),0) FROM items WHERE pinned=0",
        [],
        |r| r.get(0),
    )?;
    if total as u64 > p.max_total_bytes {
        // Pictures first: a few of them take the room of thousands of texts.
        let mut st = tx.prepare(
            "SELECT id,total_bytes FROM items WHERE pinned=0
             ORDER BY kind<>'image', captured_at ASC, id ASC",
        )?;
        let rows: Vec<(i64, i64)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        for (id, bytes) in rows {
            if total as u64 <= p.max_total_bytes {
                break;
            }
            if Some(id) == new {
                continue;
            }
            deleted += tx.execute("DELETE FROM items WHERE id=?1", [id])?;
            total -= bytes;
        }
    }
    Ok(deleted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(ms: i64, text: &str, bytes: usize) -> NewItem {
        NewItem {
            captured_ms: ms,
            kind: "text",
            summary: text.into(),
            search_text: text.into(),
            meta: String::new(),
            reduced: false,
            formats: vec![FormatRow {
                key: "text".into(),
                derived: false,
                data: vec![1; bytes],
            }],
            previews: vec![],
        }
    }

    fn ids(s: &Store) -> Vec<i64> {
        s.list(&Query {
            limit: 1000,
            ..Default::default()
        })
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect()
    }

    #[test]
    fn a_copy_announced_twice_is_kept_once() {
        let mut s = Store::memory();
        let p = Policy::default();
        let first = s
            .insert_unless_repeat(&item(1000, "hello", 5), &p, 1000)
            .unwrap();
        let again = s
            .insert_unless_repeat(&item(1003, "hello", 5), &p, 1003)
            .unwrap();
        assert_eq!(first, again);
        assert_eq!(ids(&s), vec![first]);
        // Copied again much later: still one item, moved to now.
        s.insert(&item(2000, "other", 3), &p, 2000).unwrap();
        let later = s
            .insert_unless_repeat(&item(90_000, "hello", 5), &p, 90_000)
            .unwrap();
        assert_eq!(later, first);
        assert_eq!(ids(&s)[0], first, "on top again");
        assert_eq!(ids(&s).len(), 2);
    }

    #[test]
    fn a_copy_finished_in_a_second_write_replaces_the_first() {
        let mut s = Store::memory();
        let p = Policy::default();
        s.insert_unless_repeat(&item(1000, "cell", 4), &p, 1000)
            .unwrap();
        let mut richer = item(1500, "cell", 4);
        richer.formats.push(FormatRow {
            key: "html".into(),
            derived: false,
            data: b"<table>".to_vec(),
        });
        let id = s.insert_unless_repeat(&richer, &p, 1500).unwrap();
        assert_eq!(ids(&s), vec![id]);
        assert_eq!(s.formats(id).unwrap().len(), 2);
        // The same text copied again later (other formats) is a new item.
        s.insert_unless_repeat(&item(60_000, "cell", 4), &p, 60_000)
            .unwrap();
        assert_eq!(ids(&s).len(), 2);
    }

    #[test]
    fn different_pictures_copied_quickly_are_both_kept() {
        let mut s = Store::memory();
        let p = Policy::default();
        let pic = |ms, byte| NewItem {
            kind: "image",
            summary: String::new(),
            search_text: String::new(),
            formats: vec![FormatRow {
                key: "png".into(),
                derived: false,
                data: vec![byte; 8],
            }],
            ..item(ms, "", 0)
        };
        s.insert_unless_repeat(&pic(1000, 1), &p, 1000).unwrap();
        s.insert_unless_repeat(&pic(1100, 2), &p, 1100).unwrap();
        assert_eq!(ids(&s).len(), 2);
    }

    #[test]
    fn keeps_latest_n_on_insert() {
        let mut s = Store::memory();
        let p = Policy {
            max_items: 100,
            retention_days: 0,
            ..Default::default()
        };
        for i in 0..101 {
            s.insert(&item(1000 + i, "x", 1), &p, 2000).unwrap();
        }
        let got = ids(&s);
        assert_eq!(got.len(), 100);
        assert_eq!(got[0], 101);
        assert!(!got.contains(&1));
    }

    #[test]
    fn expiry_boundary_is_exact_and_ties_use_id() {
        let mut s = Store::memory();
        let p = Policy {
            max_items: 100,
            retention_days: 7,
            ..Default::default()
        };
        let now = 100 * DAY_MS;
        let cutoff = now - 7 * DAY_MS;
        s.insert(
            &item(cutoff - 1, "old", 1),
            &Policy {
                retention_days: 0,
                ..p
            },
            now,
        )
        .unwrap();
        s.insert(
            &item(cutoff, "edge", 1),
            &Policy {
                retention_days: 0,
                ..p
            },
            now,
        )
        .unwrap();
        assert_eq!(s.apply_retention(&p, now).unwrap(), 1);
        assert_eq!(ids(&s), vec![2]);
        // same instant: the smaller id goes first when the count is exceeded
        let tight = Policy {
            max_items: 1,
            retention_days: 0,
            ..p
        };
        s.insert(&item(cutoff, "tie", 1), &tight, now).unwrap();
        assert_eq!(ids(&s), vec![3]);
    }

    #[test]
    fn capacity_deletes_oldest_and_skips_oversized() {
        let mut s = Store::memory();
        let p = Policy {
            max_items: 100,
            retention_days: 0,
            max_total_bytes: 100,
        };
        s.insert(&item(1, "a", 60), &p, 10).unwrap();
        s.insert(&item(2, "b", 60), &p, 10).unwrap();
        assert_eq!(ids(&s), vec![2]);
        assert!(matches!(
            s.insert(&item(3, "c", 101), &p, 10),
            Err(InsertError::TooLarge)
        ));
        assert_eq!(ids(&s), vec![2]);
    }

    #[test]
    fn pictures_make_room_before_texts_and_pins_take_none() {
        let mut s = Store::memory();
        let p = Policy {
            max_items: 100,
            retention_days: 0,
            max_total_bytes: 100,
        };
        let picture = |ms, bytes| NewItem {
            kind: "image",
            ..item(ms, "", bytes)
        };
        s.insert(&item(1, "old text", 5), &p, 10).unwrap();
        s.insert(&picture(2, 60), &p, 10).unwrap();
        s.insert(&picture(3, 60), &p, 10).unwrap();
        assert_eq!(
            ids(&s),
            vec![3, 1],
            "the older picture went, the text stayed"
        );
        // Pinned pictures never push out what is copied after them.
        s.set_pinned(3, true).unwrap();
        s.insert(&picture(4, 90), &p, 10).unwrap();
        s.set_pinned(4, true).unwrap();
        let new = s.insert(&item(5, "new text", 90), &p, 10).unwrap();
        assert!(ids(&s).contains(&new) && ids(&s).contains(&1));
        // The newest item stays even when only texts are left to delete.
        let newer = s.insert(&picture(6, 100), &p, 10).unwrap();
        assert!(ids(&s).contains(&newer));
        assert_eq!(ids(&s).len(), 3, "both pins and the newest");
    }

    #[test]
    fn a_limit_tells_first_what_it_would_delete() {
        let mut s = Store::memory();
        let keep = Policy {
            max_items: 1000,
            retention_days: 0,
            ..Default::default()
        };
        let now = 100 * DAY_MS;
        for k in 0..10 {
            s.insert(&item(now - k * DAY_MS, &format!("t{k}"), 1), &keep, now)
                .unwrap();
        }
        assert_eq!(s.would_delete(&keep, now).unwrap(), 0);
        let five = Policy {
            max_items: 5,
            ..keep
        };
        assert_eq!(s.would_delete(&five, now).unwrap(), 5);
        let both = Policy {
            retention_days: 7,
            ..five
        };
        assert_eq!(s.would_delete(&both, now).unwrap(), 5);
        assert_eq!(ids(&s).len(), 10, "asking deletes nothing");
        assert_eq!(s.apply_retention(&both, now).unwrap(), 5);
    }

    #[test]
    fn the_second_half_of_a_copy_keeps_the_pin_and_the_comment() {
        let mut s = Store::memory();
        let p = Policy {
            retention_days: 0,
            ..Default::default()
        };
        let old = s.insert(&item(1, "주소", 4), &p, 1).unwrap();
        s.set_pinned(old, true).unwrap();
        s.set_comment(old, "본사").unwrap();
        s.insert(&item(2, "other", 4), &p, 2).unwrap();
        // The same text is copied again: first as text, then with HTML.
        s.insert_unless_repeat(&item(50_000, "주소", 4), &p, 50_000)
            .unwrap();
        let mut richer = item(50_300, "주소", 4);
        richer.formats.push(FormatRow {
            key: "html".into(),
            derived: false,
            data: b"<b>".to_vec(),
        });
        let id = s.insert_unless_repeat(&richer, &p, 50_300).unwrap();
        let all = s
            .list(&Query {
                limit: 9,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, id);
        assert!(all[0].pinned && all[0].comment == "본사");
        assert_eq!(s.formats(id).unwrap().len(), 2);
    }

    #[test]
    fn only_a_broken_file_is_put_aside() {
        let dir = std::env::temp_dir().join(format!("omj-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("clipboard.db");
        {
            let (mut s, note) = Store::open(&path).unwrap();
            assert!(note.is_none());
            s.insert(&item(1, "비밀번호1234", 4), &Policy::default(), 1)
                .unwrap();
            // Written by a newer version of the program.
            s.conn.pragma_update(None, "user_version", 99).unwrap();
        }
        assert!(Store::open(&path).is_err(), "not opened, not replaced");
        let files = || {
            std::fs::read_dir(&dir)
                .unwrap()
                .filter(|f| {
                    let name = f.as_ref().unwrap().file_name();
                    name.to_string_lossy().contains("corrupt")
                })
                .count()
        };
        assert_eq!(files(), 0);
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)
            .unwrap();
        drop(conn);
        {
            let (mut s, note) = Store::open(&path).unwrap();
            assert!(note.is_none());
            assert_eq!(s.count().unwrap(), 1, "the history is still there");
            s.delete_all().unwrap();
        }
        let left = std::fs::read(&path).unwrap();
        let text = "비밀번호1234".as_bytes();
        assert!(
            !left.windows(text.len()).any(|w| w == text),
            "nothing of a deleted item is left in the file"
        );
        std::fs::write(&path, vec![7u8; 9000]).unwrap();
        let (s, note) = Store::open(&path).unwrap();
        assert!(note.is_some() && files() == 1);
        assert_eq!(s.count().unwrap(), 0);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_filter_paging_and_escaping() {
        let mut s = Store::memory();
        let p = Policy {
            retention_days: 0,
            ..Default::default()
        };
        s.insert(&item(1, "100% 한글", 1), &p, 10).unwrap();
        s.insert(&item(2, "abc", 1), &p, 10).unwrap();
        let mut link = item(3, "https://a.com", 1);
        link.kind = "link";
        s.insert(&link, &p, 10).unwrap();
        let q = |search: &str, kind: &str| Query {
            search: search.into(),
            kind: kind.into(),
            limit: 10,
            after: None,
        };
        assert_eq!(s.list(&q("%", "")).unwrap().len(), 1);
        assert_eq!(s.list(&q("한글", "")).unwrap().len(), 1);
        assert_eq!(s.list(&q("", "link")).unwrap().len(), 1);
        let first = s
            .list(&Query {
                limit: 2,
                ..Default::default()
            })
            .unwrap();
        let last = first.last().unwrap();
        let rest = s
            .list(&Query {
                limit: 2,
                after: Some(last.cursor()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(rest.len(), 1);
    }

    #[test]
    fn pinned_then_commented_then_newest_and_pins_survive_retention() {
        let mut s = Store::memory();
        let p = Policy {
            max_items: 100,
            retention_days: 0,
            ..Default::default()
        };
        for k in 1..=5 {
            s.insert(&item(k, &format!("t{k}"), 1), &p, 10).unwrap();
        }
        s.set_comment(2, "  회의 메모 ").unwrap();
        s.set_pinned(1, true).unwrap();
        assert_eq!(ids(&s), vec![1, 2, 5, 4, 3]);
        // The comment is stored trimmed and found by search.
        let got = s
            .list(&Query {
                search: "회의".into(),
                limit: 10,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].comment, "회의 메모");
        // Paging across the groups keeps the same order.
        let mut seen = vec![];
        let mut after = None;
        loop {
            let page = s
                .list(&Query {
                    limit: 2,
                    after,
                    ..Default::default()
                })
                .unwrap();
            let Some(last) = page.last() else { break };
            after = Some(last.cursor());
            seen.extend(page.iter().map(|m| m.id));
        }
        assert_eq!(seen, vec![1, 2, 5, 4, 3]);
        // Retention: a pin stays however old; the rest follow the rules.
        let tight = Policy {
            max_items: 1,
            retention_days: 0,
            ..p
        };
        s.apply_retention(&tight, 10).unwrap();
        assert_eq!(ids(&s), vec![1, 5]);
        let week = Policy {
            retention_days: 7,
            ..p
        };
        s.apply_retention(&week, 100 * DAY_MS).unwrap();
        assert_eq!(ids(&s), vec![1]);
        // Unpinning puts it back among the rest.
        s.set_pinned(1, false).unwrap();
        assert!(
            !s.list(&Query {
                limit: 9,
                ..Default::default()
            })
            .unwrap()[0]
                .pinned
        );
    }

    #[test]
    fn a_version_1_database_gains_the_new_columns() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE items(id INTEGER PRIMARY KEY AUTOINCREMENT, captured_at INTEGER NOT NULL,
             kind TEXT NOT NULL, summary TEXT NOT NULL, search_text TEXT NOT NULL,
             meta TEXT NOT NULL DEFAULT '', total_bytes INTEGER NOT NULL,
             reduced INTEGER NOT NULL DEFAULT 0);
             INSERT INTO items(captured_at,kind,summary,search_text,total_bytes) VALUES(1,'text','a','a',1);
             PRAGMA user_version=1;",
        )
        .unwrap();
        init(&conn).unwrap();
        let s = Store { conn };
        let got = s
            .list(&Query {
                limit: 9,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(got.len(), 1);
        assert!(got[0].comment.is_empty() && !got[0].pinned);
    }

    #[test]
    fn clearing_keeps_pinned_and_commented_items() {
        let mut s = Store::memory();
        let p = Policy {
            retention_days: 0,
            ..Default::default()
        };
        for k in 1..=4 {
            s.insert(&item(k, &format!("t{k}"), 1), &p, 10).unwrap();
        }
        s.set_pinned(1, true).unwrap();
        s.set_comment(2, "보관").unwrap();
        s.set_comment(3, "   ").unwrap();
        assert_eq!(s.delete_before(4).unwrap(), 1);
        assert_eq!(ids(&s), vec![1, 2, 4]);
        assert_eq!(s.delete_unprotected().unwrap(), 1);
        assert_eq!(ids(&s), vec![1, 2]);
    }

    #[test]
    fn delete_cascades_to_children() {
        let mut s = Store::memory();
        let p = Policy::default();
        let mut it = item(1, "a", 3);
        it.previews.push(("thumb", vec![1]));
        let id = s.insert(&it, &p, 1).unwrap();
        assert!(s.formats(id).unwrap().len() == 1 && s.preview(id, "thumb").unwrap().is_some());
        s.delete(id).unwrap();
        assert!(s.formats(id).unwrap().is_empty() && s.preview(id, "thumb").unwrap().is_none());
        s.insert(&it, &p, 1).unwrap();
        assert_eq!(s.delete_all().unwrap(), 1);
        assert_eq!(s.count().unwrap(), 0);
    }
}
