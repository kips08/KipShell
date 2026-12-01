//! The notes and to-do database: `data.db` (SQLite, WAL) in the data dir, the `Edit` rules, hourly and
//! daily backups, and recovery from a corrupt file. One thread owns a `Store`; nothing here logs text.

use island_core::todo::{self, Board, Edit, Group, Kind, Note, Priority, Reminder, Repeat, Task, BODY_MAX, PURGE_SECS, TITLE_MAX};
use island_core::tray_pins::guid_string;
use rusqlite::types::Value;
use rusqlite::{params, Connection, DatabaseName, OptionalExtension, Params, Row, Transaction};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Pengaturan > To-do values the windows read while drawing; `set_prefs` at start and on every save.
static DUE_MIN: AtomicU32 = AtomicU32::new(todo::DEFAULT_DUE_MIN);
static SHOW_DONE: AtomicBool = AtomicBool::new(false);

pub fn set_prefs(s: &island_core::settings::Settings) {
    DUE_MIN.store(s.todo_due_min(), Ordering::Relaxed);
    SHOW_DONE.store(s.todo_show_done, Ordering::Relaxed);
}

/// The time a deadline without one gets, minutes after midnight.
pub fn due_min() -> u32 {
    DUE_MIN.load(Ordering::Relaxed)
}

/// Whether finished to-dos show opened in the Notes window.
pub fn show_done() -> bool {
    SHOW_DONE.load(Ordering::Relaxed)
}

/// The builtin groups, the same in every database so rows copied during recovery line up.
pub const TUGAS: &str = "{00000000-0000-0000-0000-000000000001}";
pub const CATATAN: &str = "{00000000-0000-0000-0000-000000000002}";
const KEEP_HOURLY: usize = 24;
const KEEP_DAILY: usize = 7;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS schema_version(version INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS groups(id TEXT PRIMARY KEY, kind TEXT NOT NULL, parent_id TEXT, name TEXT NOT NULL, color TEXT,
    sort INTEGER NOT NULL DEFAULT 0, builtin INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, deleted_at INTEGER);
CREATE TABLE IF NOT EXISTS notes(id TEXT PRIMARY KEY, group_id TEXT NOT NULL, title TEXT NOT NULL, body_md TEXT NOT NULL,
    pinned INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, deleted_at INTEGER);
CREATE TABLE IF NOT EXISTS tasks(id TEXT PRIMARY KEY, group_id TEXT NOT NULL, parent_task_id TEXT, title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '', due_at INTEGER, priority INTEGER NOT NULL DEFAULT 0, done_at INTEGER,
    sort INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, deleted_at INTEGER, repeat INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS reminders(id TEXT PRIMARY KEY, task_id TEXT NOT NULL, offset_min INTEGER NOT NULL, fired_at INTEGER, snoozed_until INTEGER);
CREATE INDEX IF NOT EXISTS reminders_task ON reminders(task_id);
INSERT INTO schema_version(version) SELECT 2 WHERE NOT EXISTS (SELECT 1 FROM schema_version);
";

/// Every table's columns, for copying rows out of a damaged file or a backup.
const TABLES: [(&str, &str); 4] = [
    ("groups", "id, kind, parent_id, name, color, sort, builtin, created_at, updated_at, deleted_at"),
    ("notes", "id, group_id, title, body_md, pinned, created_at, updated_at, deleted_at"),
    ("tasks", "id, group_id, parent_task_id, title, description, due_at, priority, done_at, sort, created_at, updated_at, deleted_at, repeat"),
    ("reminders", "id, task_id, offset_min, fired_at, snoozed_until"),
];

/// A group and every group under it.
const SUBGROUPS: &str = "WITH RECURSIVE sub(id) AS (SELECT ?1 UNION SELECT g.id FROM groups g JOIN sub ON g.parent_id = sub.id)";
const REMINDERS: &str = "SELECT id, task_id, offset_min, fired_at, snoozed_until FROM reminders";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Opened {
    Fresh,
    Existing,
    /// `data.db` was damaged: it was kept as `data.corrupt-<unix>.db` and its rows (plus the newest backup's) copied over.
    Recovered,
}

pub struct Store {
    conn: Connection,
    dir: PathBuf,
}

impl Store {
    pub fn open(dir: &Path, now: i64) -> rusqlite::Result<(Store, Opened)> {
        let _ = std::fs::create_dir_all(dir);
        let path = dir.join("data.db");
        // A 0-byte file opens as an empty database; treat it as missing so the backup comes back.
        let had = path.metadata().is_ok_and(|m| m.len() > 0);
        let mut opened = Opened::Existing;
        let store = match Store::connect(dir, &path) {
            Ok(s) if had => s,
            Ok(s) => {
                // No data.db, but a damaged copy or a backup may still hold the rows.
                let damaged = backups(dir).into_iter().find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("data.corrupt-")));
                opened = if s.recover(damaged.as_deref()) { Opened::Recovered } else { Opened::Fresh };
                s
            }
            // Only a damaged file is set aside; disk full, locked or read-only is returned as is.
            Err(rusqlite::Error::SqliteFailure(e, _)) if had && matches!(e.code, rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase) => {
                let bad = dir.join(format!("data.corrupt-{now}.db"));
                std::fs::rename(&path, &bad).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
                // The WAL belongs to the damaged file; it goes with it so its pages can still be read.
                let _ = std::fs::rename(dir.join("data.db-wal"), dir.join(format!("data.corrupt-{now}.db-wal")));
                let _ = std::fs::remove_file(dir.join("data.db-shm"));
                let s = Store::connect(dir, &path)?;
                s.recover(Some(&bad));
                opened = Opened::Recovered;
                s
            }
            Err(e) => return Err(e),
        };
        // After recovery, so a renamed builtin group keeps its name.
        let sql = "INSERT OR IGNORE INTO groups(id, kind, name, sort, builtin, created_at, updated_at) VALUES (?1, ?2, ?3, 0, 1, ?4, ?4)";
        store.conn.execute(sql, params![TUGAS, "task", "Tugas", now])?;
        store.conn.execute(sql, params![CATATAN, "note", "Catatan", now])?;
        Ok((store, opened))
    }

    /// Opens the file, refuses it unless `integrity_check` says ok, and creates the tables.
    fn connect(dir: &Path, path: &Path) -> rusqlite::Result<Store> {
        let conn = Connection::open(path)?;
        let check: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if check != "ok" {
            return Err(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT), None));
        }
        conn.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
        conn.execute_batch("PRAGMA synchronous=NORMAL;")?;
        conn.execute_batch(SCHEMA)?;
        // Version 2 added tasks.repeat; CREATE TABLE IF NOT EXISTS leaves an older table as it was.
        let cols = all(&conn, "PRAGMA table_info(tasks)", [], |r| r.get::<_, String>(1))?;
        if !cols.iter().any(|c| c == "repeat") {
            conn.execute_batch("ALTER TABLE tasks ADD COLUMN repeat INTEGER NOT NULL DEFAULT 0; UPDATE schema_version SET version = 2;")?;
        }
        Ok(Store { conn, dir: dir.to_path_buf() })
    }

    /// Copies the rows of `damaged`, then of the newest backup that reads whole. True when there was
    /// anything to copy from.
    fn recover(&self, damaged: Option<&Path>) -> bool {
        if let Some(d) = damaged {
            self.copy_from(d);
        }
        let saved = backups(&self.dir.join("backup"));
        for b in &saved {
            if self.copy_from(b) {
                break;
            }
        }
        damaged.is_some() || !saved.is_empty()
    }

    /// Adds the rows of `src` whose id is missing here. A table that cannot be read is skipped,
    /// a row that will not insert is skipped. True when every table was read to the end.
    fn copy_from(&self, src: &Path) -> bool {
        if self.conn.execute("ATTACH DATABASE ?1 AS src", [src.to_string_lossy()]).is_err() {
            return false;
        }
        let mut whole = true;
        if let Ok(tx) = self.conn.unchecked_transaction() {
            for (table, cols) in TABLES {
                // Only the columns `src` has: a backup from before a column was added still copies.
                let have = all(&tx, &format!("PRAGMA src.table_info({table})"), [], |r| r.get::<_, String>(1)).unwrap_or_default();
                let cols = cols.split(", ").filter(|c| have.iter().any(|h| h == c)).collect::<Vec<_>>().join(", ");
                let n = cols.split(',').count();
                let insert = format!("INSERT OR IGNORE INTO main.{table}({cols}) VALUES ({})", vec!["?"; n].join(", "));
                let Ok(mut select) = tx.prepare(&format!("SELECT {cols} FROM src.{table}")) else {
                    whole = false;
                    continue;
                };
                let Ok(mut rows) = select.query([]) else {
                    whole = false;
                    continue;
                };
                // shortcut: a read error ends the table (SQLite cannot step past a bad page); rows after it come only from a backup.
                loop {
                    match rows.next() {
                        Ok(Some(row)) => {
                            let values: Vec<Value> = (0..n).map(|i| row.get(i).unwrap_or(Value::Null)).collect();
                            let _ = tx.execute(&insert, rusqlite::params_from_iter(values));
                        }
                        Ok(None) => break,
                        Err(_) => {
                            whole = false;
                            break;
                        }
                    }
                }
            }
            whole &= tx.commit().is_ok();
        }
        let _ = self.conn.execute_batch("DETACH DATABASE src");
        whole
    }

    pub fn load(&self) -> rusqlite::Result<Board> {
        let c = &self.conn;
        let groups = all(c, "SELECT id, kind, parent_id, name, sort, builtin FROM groups WHERE deleted_at IS NULL ORDER BY sort, created_at", [], |r| {
            Ok(Group { id: r.get(0)?, kind: kind(&r.get::<_, String>(1)?), parent: r.get(2)?, name: r.get(3)?, sort: r.get(4)?, builtin: r.get(5)? })
        })?;
        let notes = all(c, "SELECT id, group_id, title, body_md, pinned, created_at, updated_at, deleted_at FROM notes ORDER BY created_at, rowid", [], |r| {
            Ok(Note { id: r.get(0)?, group: r.get(1)?, title: r.get(2)?, body: r.get(3)?, pinned: r.get(4)?, created_at: r.get(5)?, updated_at: r.get(6)?, deleted_at: r.get(7)? })
        })?;
        let sql = "SELECT id, group_id, parent_task_id, title, description, due_at, priority, done_at, created_at, updated_at, deleted_at, repeat FROM tasks ORDER BY created_at, rowid";
        let tasks = all(c, sql, [], |r| {
            Ok(Task {
                id: r.get(0)?,
                group: r.get(1)?,
                parent: r.get(2)?,
                title: r.get(3)?,
                description: r.get(4)?,
                due: r.get(5)?,
                priority: priority(r.get(6)?),
                done_at: r.get(7)?,
                created_at: r.get(8)?,
                updated_at: r.get(9)?,
                deleted_at: r.get(10)?,
                repeat: Repeat::from_i64(r.get(11)?),
            })
        })?;
        let reminders = all(c, &format!("{REMINDERS} ORDER BY task_id, offset_min"), [], reminder)?;
        Ok(Board { groups, notes, tasks, reminders })
    }

    pub fn apply(&mut self, edit: &Edit, now: i64) -> rusqlite::Result<()> {
        let tx = self.conn.transaction()?;
        match edit {
            Edit::AddGroup { id, kind, parent, name } => {
                let sql = "INSERT INTO groups(id, kind, parent_id, name, sort, builtin, created_at, updated_at)
                           VALUES (?1, ?2, ?3, ?4, (SELECT COALESCE(MAX(sort), 0) + 1 FROM groups), 0, ?5, ?5)";
                tx.execute(sql, params![id, kind_text(*kind), parent, title(name), now])?;
            }
            Edit::RenameGroup { id, name } => {
                tx.execute("UPDATE groups SET name = ?2, updated_at = ?3 WHERE id = ?1", params![id, title(name), now])?;
            }
            Edit::DeleteGroup { id } => {
                let target: Option<(String, bool)> = tx
                    .query_row("SELECT kind, builtin FROM groups WHERE id = ?1 AND deleted_at IS NULL", [id], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional()?;
                if let Some((kind, false)) = target {
                    let home = if kind == "task" { TUGAS } else { CATATAN };
                    for sql in [
                        "UPDATE notes SET group_id = ?2, updated_at = ?3 WHERE group_id IN sub",
                        "UPDATE tasks SET group_id = ?2, updated_at = ?3 WHERE group_id IN sub",
                        "UPDATE groups SET deleted_at = ?3, updated_at = ?3 WHERE id IN sub AND deleted_at IS NULL",
                    ] {
                        tx.execute(&format!("{SUBGROUPS} {sql}"), params![id, home, now])?;
                    }
                }
            }
            Edit::AddTask { id, group, parent, title: t, due, priority } => {
                let sql = "INSERT INTO tasks(id, group_id, parent_task_id, title, due_at, priority, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)";
                tx.execute(sql, params![id, group, parent, title(t), due, *priority as i64, now])?;
                if due.is_some() {
                    add_reminders(&tx, id, &default_offsets(&self.dir), *due, now)?;
                }
            }
            Edit::UpdateTask { id, title: t, description, due, priority, group } => {
                let old: Option<Option<i64>> = tx.query_row("SELECT due_at FROM tasks WHERE id = ?1", [id], |r| r.get(0)).optional()?;
                if let Some(old) = old {
                    let sql = "UPDATE tasks SET title = ?2, description = ?3, due_at = ?4, priority = ?5, group_id = ?6, updated_at = ?7 WHERE id = ?1";
                    tx.execute(sql, params![id, title(t), body(description), due, *priority as i64, live_group(&tx, group, TUGAS)?, now])?;
                    // Only a moved deadline rearms: editing the title must not undo a snooze.
                    if let Some(new_due) = due.filter(|d| Some(*d) != old) {
                        let mut rs = all(&tx, &format!("{REMINDERS} WHERE task_id = ?1"), [id], reminder)?;
                        if old.is_none() && rs.is_empty() {
                            add_reminders(&tx, id, &default_offsets(&self.dir), Some(new_due), now)?;
                        }
                        todo::rearm(&mut rs, new_due, now);
                        for r in &rs {
                            tx.execute("UPDATE reminders SET fired_at = ?2, snoozed_until = ?3 WHERE id = ?1", params![r.id, r.fired_at, r.snoozed_until])?;
                        }
                    }
                }
            }
            Edit::SetDone { id, done } => {
                let sql = "SELECT due_at, repeat FROM tasks WHERE id = ?1 AND done_at IS NULL AND deleted_at IS NULL";
                let open: Option<(Option<i64>, i64)> = tx.query_row(sql, [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
                tx.execute("UPDATE tasks SET done_at = ?2, updated_at = ?3 WHERE id = ?1", params![id, done.then_some(now), now])?;
                // A repeating to-do ticked: its next one, with the same reminders; the series moves
                // to it, so unticking and ticking this one again adds no second copy.
                let next = open.filter(|_| *done).and_then(|(due, rep)| todo::next_due(due?, Repeat::from_i64(rep), now, crate::clock::local_offset()));
                if let Some(next) = next {
                    let raw: Vec<u8> = tx.query_row("SELECT randomblob(16)", [], |r| r.get(0))?;
                    let new = guid_string(&raw.try_into().unwrap_or([0; 16]));
                    let sql = "INSERT INTO tasks(id, group_id, parent_task_id, title, description, due_at, priority, repeat, created_at, updated_at)
                               SELECT ?2, group_id, parent_task_id, title, description, ?3, priority, repeat, ?4, ?4 FROM tasks WHERE id = ?1";
                    tx.execute(sql, params![id, new, next, now])?;
                    tx.execute("UPDATE tasks SET repeat = 0 WHERE id = ?1", [id])?;
                    // Its checklist comes along, unticked (subtask deadlines would be stale: none).
                    let subs = all(&tx, "SELECT id FROM tasks WHERE parent_task_id = ?1 AND deleted_at IS NULL ORDER BY created_at, rowid", [id], |r| r.get::<_, String>(0))?;
                    for sub in subs {
                        let raw: Vec<u8> = tx.query_row("SELECT randomblob(16)", [], |r| r.get(0))?;
                        let sql = "INSERT INTO tasks(id, group_id, parent_task_id, title, description, priority, sort, created_at, updated_at)
                                   SELECT ?2, group_id, ?3, title, description, priority, sort, ?4, ?4 FROM tasks WHERE id = ?1";
                        tx.execute(sql, params![sub, guid_string(&raw.try_into().unwrap_or([0; 16])), new, now])?;
                    }
                    let offsets = all(&tx, "SELECT offset_min FROM reminders WHERE task_id = ?1 ORDER BY offset_min", [id], |r| r.get::<_, i64>(0))?;
                    add_reminders(&tx, &new, &offsets, Some(next), now)?;
                }
            }
            Edit::SetRepeat { id, repeat } => {
                tx.execute("UPDATE tasks SET repeat = ?2, updated_at = ?3 WHERE id = ?1", params![id, *repeat as i64, now])?;
            }
            Edit::SetReminders { task, offsets } => {
                // Offsets that stay keep their fired state, so they do not go off twice.
                let have = all(&tx, "SELECT offset_min FROM reminders WHERE task_id = ?1", [task], |r| r.get::<_, i64>(0))?;
                for o in have.iter().filter(|o| !offsets.contains(o)) {
                    tx.execute("DELETE FROM reminders WHERE task_id = ?1 AND offset_min = ?2", params![task, o])?;
                }
                let mut new: Vec<i64> = offsets.iter().copied().filter(|o| !have.contains(o)).collect();
                new.sort();
                new.dedup();
                let due: Option<i64> = tx.query_row("SELECT due_at FROM tasks WHERE id = ?1", [task], |r| r.get(0)).optional()?.flatten();
                add_reminders(&tx, task, &new, due, now)?;
                tx.execute("UPDATE tasks SET updated_at = ?2 WHERE id = ?1", params![task, now])?;
            }
            Edit::AddNote { id, group, title: t, body: b } => {
                let sql = "INSERT INTO notes(id, group_id, title, body_md, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)";
                tx.execute(sql, params![id, group, title(t), body(b), now])?;
            }
            Edit::UpdateNote { id, title: t, body: b, pinned, group } => {
                let sql = "UPDATE notes SET title = ?2, body_md = ?3, pinned = ?4, group_id = ?5, updated_at = ?6 WHERE id = ?1";
                tx.execute(sql, params![id, title(t), body(b), pinned, live_group(&tx, group, CATATAN)?, now])?;
            }
            Edit::Delete { id } => {
                // A blank item (added with "+" and left empty) goes for good, not to "Baru dihapus".
                tx.execute("DELETE FROM notes WHERE id = ?1 AND trim(title) = '' AND trim(body_md) = ''", [id])?;
                let sql = "DELETE FROM tasks WHERE id = ?1 AND trim(title) = '' AND trim(COALESCE(description, '')) = '' AND due_at IS NULL
                           AND NOT EXISTS (SELECT 1 FROM tasks s WHERE s.parent_task_id = ?1)";
                tx.execute(sql, [id])?;
                tx.execute("DELETE FROM reminders WHERE task_id = ?1 AND NOT EXISTS (SELECT 1 FROM tasks WHERE id = ?1)", [id])?;
                tx.execute("UPDATE notes SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1 AND deleted_at IS NULL", params![id, now])?;
                let sql = "UPDATE tasks SET deleted_at = ?2, updated_at = ?2 WHERE (id = ?1 OR parent_task_id = ?1) AND deleted_at IS NULL";
                tx.execute(sql, params![id, now])?;
            }
            Edit::Restore { id } => {
                tx.execute("UPDATE notes SET deleted_at = NULL, updated_at = ?2 WHERE id = ?1", params![id, now])?;
                // The subtasks deleted with it come back with it.
                let sql = "UPDATE tasks SET deleted_at = NULL, updated_at = ?2
                           WHERE (id = ?1 OR parent_task_id = ?1) AND deleted_at = (SELECT deleted_at FROM tasks WHERE id = ?1)";
                tx.execute(sql, params![id, now])?;
            }
            Edit::ReminderFired { id } => {
                tx.execute("UPDATE reminders SET fired_at = ?2 WHERE id = ?1", params![id, now])?;
            }
            Edit::Snooze { reminder, until } => {
                tx.execute("UPDATE reminders SET snoozed_until = ?2, fired_at = NULL WHERE id = ?1", params![reminder, until])?;
            }
        }
        tx.commit()
    }

    /// `backup/hourly-YYYYMMDDHH.db` when `changed`, `backup/daily-YYYYMMDD.db` once a day (UTC
    /// dates), then keeps the newest 24 and 7. Best effort: a failed copy only costs that copy.
    pub fn backup(&self, now: i64, changed: bool) {
        let dir = self.dir.join("backup");
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let stamp = |fmt: &str| self.conn.query_row("SELECT strftime(?1, ?2, 'unixepoch')", params![fmt, now], |r| r.get::<_, String>(0)).ok();
        if let (true, Some(h)) = (changed, stamp("%Y%m%d%H")) {
            self.copy_to(&dir.join(format!("hourly-{h}.db")));
        }
        if let Some(d) = stamp("%Y%m%d") {
            let path = dir.join(format!("daily-{d}.db"));
            if !path.exists() {
                self.copy_to(&path);
            }
        }
        prune(&dir, "hourly-", KEEP_HOURLY);
        prune(&dir, "daily-", KEEP_DAILY);
    }

    /// Through a temp file, so a failed copy never replaces a good one.
    fn copy_to(&self, path: &Path) {
        let tmp = path.with_extension("tmp");
        if self.conn.backup(DatabaseName::Main, &tmp, None).is_err() || std::fs::rename(&tmp, path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    /// Removes notes, tasks (with their reminders) and groups deleted `PURGE_SECS` ago or longer
    /// (`todo::expired`); returns how many notes and tasks went.
    pub fn purge(&mut self, now: i64) -> rusqlite::Result<usize> {
        let cut = now - PURGE_SECS;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM reminders WHERE task_id IN (SELECT id FROM tasks WHERE deleted_at <= ?1)", [cut])?;
        let n = tx.execute("DELETE FROM notes WHERE deleted_at <= ?1", [cut])? + tx.execute("DELETE FROM tasks WHERE deleted_at <= ?1", [cut])?;
        tx.execute("DELETE FROM groups WHERE deleted_at <= ?1 AND builtin = 0", [cut])?;
        tx.commit()?;
        Ok(n)
    }
}

fn all<T>(c: &Connection, sql: &str, p: impl Params, f: impl FnMut(&Row) -> rusqlite::Result<T>) -> rusqlite::Result<Vec<T>> {
    let mut st = c.prepare(sql)?;
    let v = st.query_map(p, f)?.collect();
    v
}

/// `group` when it is live, else `home`: a window draft can still name a group deleted meanwhile.
fn live_group(tx: &Transaction, group: &str, home: &str) -> rusqlite::Result<String> {
    let live = tx.query_row("SELECT id FROM groups WHERE id = ?1 AND deleted_at IS NULL", [group], |r| r.get(0)).optional()?;
    Ok(live.unwrap_or_else(|| home.to_owned()))
}

fn reminder(r: &Row) -> rusqlite::Result<Reminder> {
    Ok(Reminder { id: r.get(0)?, task: r.get(1)?, offset_min: r.get(2)?, fired_at: r.get(3)?, snoozed_until: r.get(4)? })
}

/// The reminders a new deadline gets (Pengaturan > To-do), read when needed so a change applies
/// without a restart; `settings.json` sits beside `data.db`.
fn default_offsets(dir: &Path) -> Vec<i64> {
    island_core::settings::Settings::load(&island_core::settings::Settings::file(dir)).todo_offsets()
}

/// New reminders of a task due at `due`; one whose time has already passed counts as fired, so
/// it never shows a late toast.
fn add_reminders(tx: &Transaction, task: &str, offsets: &[i64], due: Option<i64>, now: i64) -> rusqlite::Result<()> {
    for o in offsets {
        let raw: Vec<u8> = tx.query_row("SELECT randomblob(16)", [], |r| r.get(0))?;
        let id = guid_string(&raw.try_into().unwrap_or([0; 16]));
        let fired = due.filter(|d| d - o * 60 <= now).map(|_| now);
        tx.execute("INSERT INTO reminders(id, task_id, offset_min, fired_at) VALUES (?1, ?2, ?3, ?4)", params![id, task, o, fired])?;
    }
    Ok(())
}

fn kind(s: &str) -> Kind {
    if s == "task" { Kind::Task } else { Kind::Note }
}

fn kind_text(k: Kind) -> &'static str {
    match k {
        Kind::Task => "task",
        Kind::Note => "note",
    }
}

fn priority(n: i64) -> Priority {
    match n {
        1 => Priority::Low,
        2 => Priority::Medium,
        3 => Priority::High,
        _ => Priority::None,
    }
}

fn title(s: &str) -> String {
    s.chars().take(TITLE_MAX).collect()
}

/// The first `BODY_MAX` UTF-16 units, the same measure the body editor limits by.
fn body(s: &str) -> &str {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        units += c.len_utf16();
        if units > BODY_MAX {
            return &s[..i];
        }
    }
    s
}

/// Backup files, newest first.
fn backups(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".db"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.into_iter().map(|(_, p)| p).collect()
}

/// Keeps the newest `keep` files named `<prefix>…db` (the names sort by time).
fn prune(dir: &Path, prefix: &str, keep: usize) {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(prefix) && n.ends_with(".db"))
        .collect();
    names.sort();
    for n in &names[..names.len().saturating_sub(keep)] {
        let _ = std::fs::remove_file(dir.join(n));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use island_core::todo::{Edit, Kind, Repeat};
    use std::path::PathBuf;

    const NOW: i64 = 1_795_921_200;

    fn id(n: u32) -> String {
        format!("{{00000000-0000-0000-0000-{n:012X}}}")
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kipshell-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn tugas(s: &Store) -> String {
        s.load().unwrap().groups.iter().find(|g| g.builtin && g.kind == Kind::Task).unwrap().id.clone()
    }

    fn catatan(s: &Store) -> String {
        s.load().unwrap().groups.iter().find(|g| g.builtin && g.kind == Kind::Note).unwrap().id.clone()
    }

    fn add_task(s: &mut Store, n: u32, group: &str, parent: Option<u32>, due: Option<i64>) {
        let e = Edit::AddTask { id: id(n), group: group.into(), parent: parent.map(id), title: format!("t{n}"), due, priority: Priority::None };
        s.apply(&e, NOW).unwrap();
    }

    #[test]
    fn new_deadlines_get_the_reminders_set_in_settings() {
        let d = dir("settings-offsets");
        std::fs::write(d.join("settings.json"), r#"{"todo.reminders": [60]}"#).unwrap();
        let (mut s, _) = Store::open(&d, NOW).unwrap();
        let t = tugas(&s);
        add_task(&mut s, 1, &t, None, Some(NOW + 7200));
        add_task(&mut s, 2, &t, None, None);
        let e = Edit::UpdateTask { id: id(2), title: "t2".into(), description: String::new(), due: Some(NOW + 7200), priority: Priority::None, group: t };
        s.apply(&e, NOW).unwrap();
        let offsets: Vec<(String, i64)> = s.load().unwrap().reminders.iter().map(|r| (r.task.clone(), r.offset_min)).collect();
        assert_eq!(offsets, [(id(1), 60), (id(2), 60)]);
    }

    /// A database as the first version made it: `tasks` without `repeat`.
    fn old_db(path: &Path) {
        let c = Connection::open(path).unwrap();
        c.execute_batch(&SCHEMA.replace(", repeat INTEGER NOT NULL DEFAULT 0", "")).unwrap();
        let sql = "INSERT INTO tasks(id, group_id, title, created_at, updated_at) VALUES (?1, ?2, 'lama', 1, 1)";
        c.execute(sql, params![id(1), TUGAS]).unwrap();
    }

    #[test]
    fn the_next_repeating_task_keeps_its_subtasks_open() {
        let d = dir("repeat-subs");
        let (mut s, _) = Store::open(&d, NOW).unwrap();
        let t = tugas(&s);
        add_task(&mut s, 1, &t, None, Some(NOW + 3600));
        add_task(&mut s, 2, &t, Some(1), None);
        add_task(&mut s, 3, &t, Some(1), None);
        add_task(&mut s, 4, &t, Some(1), None);
        s.apply(&Edit::SetDone { id: id(2), done: true }, NOW).unwrap();
        s.apply(&Edit::Delete { id: id(4) }, NOW).unwrap();
        s.apply(&Edit::SetRepeat { id: id(1), repeat: Repeat::Weekly }, NOW).unwrap();
        s.apply(&Edit::SetDone { id: id(1), done: true }, NOW).unwrap();
        let b = s.load().unwrap();
        let new = b.tasks.iter().find(|x| x.parent.is_none() && x.done_at.is_none()).unwrap();
        let subs: Vec<(&str, bool)> = todo::subtasks(&b, &new.id).iter().map(|x| (x.title.as_str(), x.done_at.is_some())).collect();
        assert_eq!(subs, [("t2", false), ("t3", false)], "a deleted subtask stays behind; the rest come back unticked");
        assert_eq!(todo::subtasks(&b, &id(1)).len(), 2, "the finished one keeps its own");
    }

    #[test]
    fn ticking_a_repeating_task_adds_the_next_one() {
        let d = dir("repeat");
        let (mut s, _) = Store::open(&d, NOW).unwrap();
        let t = tugas(&s);
        add_task(&mut s, 1, &t, None, Some(NOW + 3600));
        s.apply(&Edit::UpdateTask { id: id(1), title: "t1".into(), description: "isi".into(), due: Some(NOW + 3600), priority: Priority::High, group: t.clone() }, NOW).unwrap();
        s.apply(&Edit::SetRepeat { id: id(1), repeat: Repeat::Daily }, NOW).unwrap();
        s.apply(&Edit::SetDone { id: id(1), done: true }, NOW).unwrap();
        let b = s.load().unwrap();
        assert_eq!(b.tasks.len(), 2);
        let (old, new) = (&b.tasks[0], &b.tasks[1]);
        assert!(old.done_at.is_some() && old.repeat == Repeat::None, "the series moves to the new one");
        assert!(todo::is_id(&new.id) && new.done_at.is_none());
        assert_eq!((new.title.as_str(), new.description.as_str(), new.priority, new.group.as_str(), new.repeat), ("t1", "isi", Priority::High, t.as_str(), Repeat::Daily));
        assert_eq!(new.due, Some(NOW + 3600 + 86_400));
        let offsets: Vec<(i64, Option<i64>)> = b.reminders.iter().filter(|r| r.task == new.id).map(|r| (r.offset_min, r.fired_at)).collect();
        assert_eq!(offsets, [(0, None), (15, None)]);
        // Unticked and ticked again: no second copy.
        s.apply(&Edit::SetDone { id: id(1), done: false }, NOW).unwrap();
        s.apply(&Edit::SetDone { id: id(1), done: true }, NOW).unwrap();
        assert_eq!(s.load().unwrap().tasks.len(), 2);
    }

    #[test]
    fn an_old_database_and_an_old_backup_gain_repeat() {
        let d = dir("migrate");
        old_db(&d.join("data.db"));
        let (s, _) = Store::open(&d, NOW).unwrap();
        assert_eq!(s.load().unwrap().tasks[0].repeat, Repeat::None);
        let d = dir("migrate-backup");
        std::fs::create_dir_all(d.join("backup")).unwrap();
        old_db(&d.join("backup").join("hourly-2026112900.db"));
        let (s, opened) = Store::open(&d, NOW).unwrap();
        assert_eq!(opened, Opened::Recovered);
        assert_eq!(s.load().unwrap().tasks[0].title, "lama", "rows of a backup from before repeat still come back");
    }

    #[test]
    fn a_quick_added_task_keeps_its_priority() {
        let d = dir("quick-priority");
        let (mut s, _) = Store::open(&d, NOW).unwrap();
        let e = Edit::AddTask { id: id(1), group: tugas(&s), parent: None, title: "a".into(), due: Some(NOW + 3600), priority: Priority::High };
        s.apply(&e, NOW).unwrap();
        assert_eq!(s.load().unwrap().tasks[0].priority, Priority::High);
    }

    #[test]
    fn fresh_store_has_builtin_groups() {
        let d = dir("fresh");
        let (s, opened) = Store::open(&d, NOW).unwrap();
        assert!(matches!(opened, Opened::Fresh));
        let groups = s.load().unwrap().groups;
        assert!(groups.iter().any(|g| g.name == "Tugas" && g.kind == Kind::Task && g.builtin));
        assert!(groups.iter().any(|g| g.name == "Catatan" && g.kind == Kind::Note && g.builtin));
        assert_eq!(groups.len(), 2);
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn reminders_already_past_when_armed_are_marked_fired() {
        let d = dir("past");
        let (mut s, _) = Store::open(&d, NOW).unwrap();
        let t = tugas(&s);
        // Due in 5 minutes: "15 menit" is already past, "Saat tenggat" is ahead.
        add_task(&mut s, 1, &t, None, Some(NOW + 300));
        // A deadline set later, to a time already gone (the picker's 09.00 at night).
        add_task(&mut s, 2, &t, None, None);
        let e = Edit::UpdateTask { id: id(2), title: "t2".into(), description: String::new(), due: Some(NOW - 3600), priority: Priority::None, group: t.clone() };
        s.apply(&e, NOW).unwrap();
        // A chip switched off and on after its time.
        s.apply(&Edit::SetReminders { task: id(1), offsets: vec![0] }, NOW).unwrap();
        s.apply(&Edit::SetReminders { task: id(1), offsets: vec![0, 15] }, NOW).unwrap();
        let b = s.load().unwrap();
        let fired = |task: u32, o: i64| b.reminders.iter().find(|r| r.task == id(task) && r.offset_min == o).unwrap().fired_at;
        assert_eq!((fired(1, 0), fired(1, 15), fired(2, 0), fired(2, 15)), (None, Some(NOW), Some(NOW), Some(NOW)));
        assert!(todo::due_reminders(&b, NOW).fire.is_empty());
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn blank_items_are_removed_for_good_on_delete() {
        let d = dir("blank");
        let (mut s, _) = Store::open(&d, NOW).unwrap();
        let (t, c) = (tugas(&s), catatan(&s));
        s.apply(&Edit::AddTask { id: id(1), group: t.clone(), parent: None, title: " ".into(), due: None, priority: Priority::None }, NOW).unwrap();
        s.apply(&Edit::AddNote { id: id(2), group: c, title: String::new(), body: String::new() }, NOW).unwrap();
        add_task(&mut s, 3, &t, None, None);
        for n in 1..=3 {
            s.apply(&Edit::Delete { id: id(n) }, NOW).unwrap();
        }
        let b = s.load().unwrap();
        // Only the titled task stays, in "Baru dihapus".
        assert_eq!(b.tasks.iter().map(|t| t.id.clone()).collect::<Vec<_>>(), [id(3)]);
        assert!(b.notes.is_empty());
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn store_survives_reopen() {
        let d = dir("reopen");
        let body: String = "isi catatan\n".repeat(200);
        {
            let (mut s, _) = Store::open(&d, NOW).unwrap();
            let g = catatan(&s);
            s.apply(&Edit::AddNote { id: id(1), group: g, title: "Catatan".into(), body: body.clone() }, NOW).unwrap();
            let t = tugas(&s);
            add_task(&mut s, 2, &t, None, Some(NOW + 3600));
        }
        let (s, opened) = Store::open(&d, NOW).unwrap();
        assert!(matches!(opened, Opened::Existing));
        let b = s.load().unwrap();
        assert_eq!(b.notes.len(), 1);
        assert_eq!(b.notes[0].body, body);
        assert_eq!(b.tasks[0].title, "t2");
        assert_eq!(b.tasks[0].due, Some(NOW + 3600));
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn task_with_due_gets_default_reminders() {
        let d = dir("reminders");
        let (mut s, _) = Store::open(&d, NOW).unwrap();
        let t = tugas(&s);
        add_task(&mut s, 1, &t, None, Some(NOW + 3600));
        add_task(&mut s, 2, &t, None, None);
        let mut offsets: Vec<i64> = s.load().unwrap().reminders.iter().map(|r| r.offset_min).collect();
        offsets.sort();
        assert_eq!(offsets, [0, 15]);
        // A deadline added later brings the defaults too.
        let e = Edit::UpdateTask { id: id(2), title: "t2".into(), description: String::new(), due: Some(NOW + 60), priority: Default::default(), group: t };
        s.apply(&e, NOW).unwrap();
        assert_eq!(s.load().unwrap().reminders.iter().filter(|r| r.task == id(2)).count(), 2);
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn hard_deleting_a_blank_task_takes_its_reminders() {
        let d = dir("blankrem");
        let (mut s, _) = Store::open(&d, NOW).unwrap();
        let t = tugas(&s);
        let e = Edit::AddTask { id: id(1), group: t, parent: None, title: String::new(), due: None, priority: Priority::None };
        s.apply(&e, NOW).unwrap();
        s.apply(&Edit::SetReminders { task: id(1), offsets: vec![15] }, NOW).unwrap();
        s.apply(&Edit::Delete { id: id(1) }, NOW).unwrap();
        let b = s.load().unwrap();
        assert!(b.tasks.is_empty());
        assert!(b.reminders.is_empty());
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn body_keeps_everything_the_editor_allows() {
        // The body editor takes BODY_MAX UTF-16 units; a non-Latin body that fills it must not be cut.
        let full = "\u{8a9e}".repeat(BODY_MAX);
        assert_eq!(body(&full).len(), full.len());
        let over = "\u{8a9e}".repeat(BODY_MAX + 5);
        assert_eq!(body(&over).chars().count(), BODY_MAX);
        // An emoji is two units: one that would straddle the limit is dropped whole.
        let emoji = format!("{}\u{1F600}", "a".repeat(BODY_MAX - 1));
        assert_eq!(body(&emoji), "a".repeat(BODY_MAX - 1));
    }

    #[test]
    fn empty_data_db_is_recovered_from_backup() {
        let d = dir("zerobyte");
        {
            let (mut s, _) = Store::open(&d, NOW).unwrap();
            let g = catatan(&s);
            s.apply(&Edit::AddNote { id: id(1), group: g, title: "Penting".into(), body: "isi".into() }, NOW).unwrap();
            s.backup(NOW, true);
        }
        for f in ["data.db-wal", "data.db-shm"] {
            let _ = std::fs::remove_file(d.join(f));
        }
        std::fs::write(d.join("data.db"), b"").unwrap();
        let (s, opened) = Store::open(&d, NOW + 60).unwrap();
        assert!(matches!(opened, Opened::Recovered));
        assert_eq!(s.load().unwrap().notes.len(), 1);
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn deleting_a_task_takes_subtasks_and_restore_brings_back_the_task() {
        let d = dir("delete");
        let (mut s, _) = Store::open(&d, NOW).unwrap();
        let t = tugas(&s);
        add_task(&mut s, 1, &t, None, None);
        add_task(&mut s, 2, &t, Some(1), None);
        s.apply(&Edit::Delete { id: id(1) }, NOW).unwrap();
        assert!(s.load().unwrap().tasks.iter().all(|t| t.deleted_at == Some(NOW)));
        s.apply(&Edit::Restore { id: id(1) }, NOW + 10).unwrap();
        assert!(s.load().unwrap().tasks.iter().all(|t| t.deleted_at.is_none()));
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn deleting_a_group_moves_its_items_to_builtin() {
        let d = dir("group");
        let (mut s, _) = Store::open(&d, NOW).unwrap();
        let t = tugas(&s);
        s.apply(&Edit::AddGroup { id: id(10), kind: Kind::Task, parent: None, name: "Kantor".into() }, NOW).unwrap();
        s.apply(&Edit::AddGroup { id: id(11), kind: Kind::Task, parent: Some(id(10)), name: "Rapat".into() }, NOW).unwrap();
        add_task(&mut s, 1, &id(10), None, None);
        add_task(&mut s, 2, &id(11), None, None);
        s.apply(&Edit::DeleteGroup { id: id(10) }, NOW).unwrap();
        let b = s.load().unwrap();
        assert_eq!(b.groups.len(), 2);
        assert!(b.tasks.iter().all(|x| x.group == t && x.deleted_at.is_none()));
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn saving_into_a_deleted_group_lands_in_builtin() {
        let d = dir("stale-group");
        let (mut s, _) = Store::open(&d, NOW).unwrap();
        let (t, c) = (tugas(&s), catatan(&s));
        s.apply(&Edit::AddGroup { id: id(10), kind: Kind::Task, parent: None, name: "Kantor".into() }, NOW).unwrap();
        s.apply(&Edit::AddGroup { id: id(11), kind: Kind::Note, parent: None, name: "Ide".into() }, NOW).unwrap();
        add_task(&mut s, 1, &id(10), None, None);
        s.apply(&Edit::AddNote { id: id(2), group: id(11), title: "n".into(), body: String::new() }, NOW).unwrap();
        s.apply(&Edit::DeleteGroup { id: id(10) }, NOW).unwrap();
        s.apply(&Edit::DeleteGroup { id: id(11) }, NOW).unwrap();
        // A window draft still holding the old group saves.
        let e = Edit::UpdateTask { id: id(1), title: "t1".into(), description: String::new(), due: None, priority: Default::default(), group: id(10) };
        s.apply(&e, NOW).unwrap();
        s.apply(&Edit::UpdateNote { id: id(2), title: "n".into(), body: String::new(), pinned: false, group: id(11) }, NOW).unwrap();
        let b = s.load().unwrap();
        assert_eq!(b.tasks[0].group, t);
        assert_eq!(b.notes[0].group, c);
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn builtin_group_cannot_be_deleted() {
        let d = dir("builtin");
        let (mut s, _) = Store::open(&d, NOW).unwrap();
        let t = tugas(&s);
        s.apply(&Edit::DeleteGroup { id: t }, NOW).unwrap();
        assert_eq!(s.load().unwrap().groups.len(), 2);
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn purge_removes_only_expired() {
        let d = dir("purge");
        let (mut s, _) = Store::open(&d, NOW).unwrap();
        let t = tugas(&s);
        add_task(&mut s, 1, &t, None, Some(NOW + 60));
        add_task(&mut s, 2, &t, None, None);
        add_task(&mut s, 3, &t, None, None);
        s.apply(&Edit::Delete { id: id(1) }, NOW - island_core::todo::PURGE_SECS).unwrap();
        s.apply(&Edit::Delete { id: id(2) }, NOW - 60).unwrap();
        assert_eq!(s.purge(NOW).unwrap(), 1);
        let b = s.load().unwrap();
        let mut ids: Vec<_> = b.tasks.iter().map(|t| t.id.clone()).collect();
        ids.sort();
        assert_eq!(ids, [id(2), id(3)]);
        assert!(b.reminders.is_empty());
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn long_title_is_cut() {
        let d = dir("title");
        let (mut s, _) = Store::open(&d, NOW).unwrap();
        let t = tugas(&s);
        s.apply(&Edit::AddTask { id: id(1), group: t, parent: None, title: "é".repeat(400), due: None, priority: Priority::None }, NOW).unwrap();
        assert_eq!(s.load().unwrap().tasks[0].title.chars().count(), 300);
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn backup_writes_hourly_and_daily_and_prunes() {
        let d = dir("backup");
        let (s, _) = Store::open(&d, NOW).unwrap();
        for h in 0..30 {
            s.backup(NOW + h * 3600, true);
        }
        let names: Vec<String> = std::fs::read_dir(d.join("backup")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names.iter().filter(|n| n.starts_with("hourly-")).count(), 24);
        assert_eq!(names.iter().filter(|n| n.starts_with("daily-")).count(), 2);
        // Unchanged: no new hourly copy.
        s.backup(NOW + 40 * 3600, false);
        let hourly = std::fs::read_dir(d.join("backup")).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with("hourly-2026113019")).count();
        assert_eq!(hourly, 0);
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn unopenable_data_db_is_not_treated_as_corrupt() {
        let d = dir("cantopen");
        // A directory named data.db: SQLite cannot open it, but nothing in it is damaged.
        std::fs::create_dir_all(d.join("data.db")).unwrap();
        assert!(Store::open(&d, NOW).is_err());
        assert!(d.join("data.db").is_dir());
        assert!(!std::fs::read_dir(&d).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("data.corrupt-")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn missing_data_db_is_recovered_from_backup() {
        let d = dir("missing");
        {
            let (mut s, _) = Store::open(&d, NOW).unwrap();
            let g = catatan(&s);
            s.apply(&Edit::AddNote { id: id(1), group: g, title: "Penting".into(), body: "isi".into() }, NOW).unwrap();
            s.backup(NOW, true);
        }
        for f in ["data.db", "data.db-wal", "data.db-shm"] {
            let _ = std::fs::remove_file(d.join(f));
        }
        let (s, opened) = Store::open(&d, NOW + 60).unwrap();
        assert!(matches!(opened, Opened::Recovered));
        assert_eq!(s.load().unwrap().notes.len(), 1);
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn garbage_file_is_kept_and_recovered_from_backup() {
        let d = dir("garbage");
        {
            let (mut s, _) = Store::open(&d, NOW).unwrap();
            let g = catatan(&s);
            s.apply(&Edit::AddNote { id: id(1), group: g, title: "Penting".into(), body: "isi".into() }, NOW).unwrap();
            s.backup(NOW, true);
        }
        std::fs::write(d.join("data.db"), vec![0xAB; 4096]).unwrap();
        let (s, opened) = Store::open(&d, NOW + 60).unwrap();
        assert!(matches!(opened, Opened::Recovered));
        assert!(std::fs::read_dir(&d).unwrap().any(|e| {
            let n = e.unwrap().file_name().to_string_lossy().into_owned();
            n.starts_with("data.corrupt-") && n.ends_with(".db")
        }));
        let b = s.load().unwrap();
        assert_eq!(b.notes.len(), 1);
        assert_eq!(b.notes[0].title, "Penting");
        assert_eq!(b.groups.len(), 2);
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }
}
