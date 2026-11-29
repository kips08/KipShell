# Stage 4: Notes + To-do + Reminders Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Local notes and to-dos with deadlines, priorities, subtasks and reminder toasts, in a macOS Notes/Reminders-style window plus a bar popup.

**Architecture:** Pure model and rules in `island-core::todo` (types, `Edit` commands, view/sort/reminder rules, all tested). A `system-store` worker thread in `island-win::system` owns the SQLite file, applies `Edit`s, reloads the whole `Board` and publishes it as `Snapshot.board: Option<Arc<Board>>` like the other workers; it also fires reminder toasts. The UI (popover page `Todo`, `notes_window`) only reads `Board` and sends `Command::Todo(Edit)`.

**Tech Stack:** Rust (x86_64-pc-windows-gnu), `windows` 0.58, `rusqlite` (bundled), Direct2D via the existing `Canvas`, Win32 EDIT and DateTimePicker controls, WinRT `ToastNotificationManager`.

**Spec:** `docs/superpowers/specs/2026-11-29-notes-todo-design.md` (on top of `docs/superpowers/specs/2026-11-26-island-dock-design.md` sections 2 and 7).

## Global Constraints

- All `unsafe` only in `island-win`, each block with a `// SAFETY:` comment. `island-core` has no Win32 and no `unsafe`.
- Wndprocs wrapped in `catch_unwind`; no `RefCell` borrow held across calls that pump messages (`SetWindowTextW`, `DestroyWindow`, DateTimePicker messages, `TrackPopupMenu`).
- UI text in Indonesian; Segoe UI Variable, icons from Segoe Fluent Icons.
- Note/to-do text is **never logged** (not in `log`, not in `Debug` output written anywhere, not in error strings).
- Database: `%APPDATA%\KipShell\data.db` (`paths::data_dir()`), WAL, `synchronous=NORMAL`. Backups in `%APPDATA%\KipShell\backup\`: hourly when changed (keep 24), daily (keep 7).
- Soft delete; purge after 30 days. Default groups "Tugas" (task) and "Catatan" (note) cannot be deleted.
- Default reminders for a task that gets a deadline: at deadline and 15 minutes before. Choices: 0, 5, 15, 30, 60, 1440 minutes before.
- Limits: title 300 chars, note body 1 MB.
- Toast AUMID `KipShell`, Start Menu shortcut `%APPDATA%\Microsoft\Windows\Start Menu\Programs\KipShell.lnk`.
- Build/test from the repo root: `powershell.exe -NoProfile -File tools/cargo.ps1 test --workspace` (and `build --release`, `build --examples`).
- One commit per task on `main`, never push. Commit trailer: `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Ruling (plan vs main spec): times are stored as INTEGER unix seconds (UTC), not ISO-8601 text — comparisons and sorting stay in plain integers; the Drive backup copies the file, so the format is internal.

## Review Focus

1. Typing fast in the note body then closing the window within 0.5 s: the last keystrokes must be saved (flush on window close, on item switch, on app exit). Pinned by the Task 7 manual check and `store_survives_reopen` in Task 4.
2. A reminder must fire exactly once, also across a KipShell restart and when the deadline is moved. Tested in Task 2 (`fired_reminder_does_not_fire_again`, `moving_due_later_rearms`) and Task 5 (marked fired in the DB before the toast is shown).
3. A to-do due earlier today counts as overdue, not today; one due at 23:59 local is today, at 00:00 tomorrow is upcoming (local day boundaries, UTC+7/8/9). Tested in Task 1 (`buckets_follow_local_day`).
4. Corrupt `data.db` (garbage bytes, truncated file): KipShell must start, keep a copy of the bad file, and recover rows. Tested in Task 4 (`garbage_file_is_kept_and_recovered_from_backup`).
5. Search with mixed case and several words, and an empty query, across titles and bodies. Tested in Task 1 (`search_needs_every_word_case_insensitive`).

---

### Task 1: Spikes — rusqlite builds, toast from elevated KipShell (gate)

**Files:**
- Modify: `c-rust/crates/win/Cargo.toml` (add `rusqlite = { version = "0.32", features = ["bundled"] }`; windows features `UI_Notifications` already present, add `Data_Xml_Dom`, `Win32_Storage_EnhancedStorage` already present)
- Create: `c-rust/crates/win/examples/toast_spike.rs` (throwaway, deleted in Task 5)

- [ ] **Step 1:** Add `rusqlite` and a one-line ignored test in `win/src/lib.rs`-adjacent scratch (`#[test] fn sqlite_opens_in_memory()` opening `Connection::open_in_memory()` and running `select sqlite_version()`), run `powershell.exe -NoProfile -File tools/cargo.ps1 test -p island-win sqlite_opens`. Expected: PASS. If the bundled C build fails on the GNU toolchain, Ruling: switch to linking Windows' own `winsqlite3.dll` (`SQLITE3_LIB_DIR` / `SQLITE3_LIB_NAME=winsqlite3`) and ledger it.
- [ ] **Step 2:** Write `toast_spike.rs`: creates the `KipShell.lnk` shortcut (IShellLinkW → target current exe, IPropertyStore `PKEY_AppUserModel_ID` = `KipShell`, IPersistFile save), then shows a toast via `ToastNotificationManager::CreateToastNotifierWithId("KipShell")` with XML: text "Spike KipShell", actions "Selesai" (`arguments="done:spike"`) and "Tunda 10 menit" (`arguments="snooze:spike"`), and prints which argument the `Activated` event delivered (cast `args` to `ToastActivatedEventArgs`, read `Arguments`). Stays alive 60 s.
- [ ] **Step 3:** Run it elevated (the same way as `drive.ps1`, the user approves UAC) and non-elevated. Expected: toast appears titled "KipShell" in both; clicking a button prints `done:spike` / `snooze:spike`.
- [ ] **Step 4:** Gate: if the toast never appears elevated, stop and use the spec's fallback (own banner window) — tell the user before continuing. Otherwise ledger the result.
- [ ] **Step 5:** Commit `chore: rusqlite dependency and toast spike`.

### Task 2: `island-core::todo` — model, edits, views, reminders

**Files:**
- Create: `c-rust/crates/core/src/todo.rs`; Modify: `c-rust/crates/core/src/lib.rs` (`pub mod todo;`)

**Interfaces — Produces:**
```rust
pub type Id = String;                       // UUID text (core::…::guid_string elsewhere makes them)
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Kind { Note, Task }
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)] pub enum Priority { #[default] None = 0, Low = 1, Medium = 2, High = 3 }
#[derive(Clone, Debug, PartialEq)] pub struct Group { pub id: Id, pub kind: Kind, pub parent: Option<Id>, pub name: String, pub sort: i64, pub builtin: bool }
#[derive(Clone, Debug, PartialEq)] pub struct Note { pub id: Id, pub group: Id, pub title: String, pub body: String, pub pinned: bool, pub created_at: i64, pub updated_at: i64, pub deleted_at: Option<i64> }
#[derive(Clone, Debug, PartialEq)] pub struct Task { pub id: Id, pub group: Id, pub parent: Option<Id>, pub title: String, pub description: String, pub due: Option<i64>, pub priority: Priority, pub done_at: Option<i64>, pub created_at: i64, pub updated_at: i64, pub deleted_at: Option<i64> }
#[derive(Clone, Debug, PartialEq)] pub struct Reminder { pub id: Id, pub task: Id, pub offset_min: i64, pub fired_at: Option<i64>, pub snoozed_until: Option<i64> }
#[derive(Clone, Debug, Default, PartialEq)] pub struct Board { pub groups: Vec<Group>, pub notes: Vec<Note>, pub tasks: Vec<Task>, pub reminders: Vec<Reminder> }
// No Debug derive prints text anywhere: Debug is only for tests.

pub enum Edit {
    AddGroup { id: Id, kind: Kind, parent: Option<Id>, name: String },
    RenameGroup { id: Id, name: String },
    DeleteGroup { id: Id },                 // contents move to the builtin group of its kind
    AddTask { id: Id, group: Id, parent: Option<Id>, title: String, due: Option<i64> },
    UpdateTask { id: Id, title: String, description: String, due: Option<i64>, priority: Priority, group: Id },
    SetDone { id: Id, done: bool },
    SetReminders { task: Id, offsets: Vec<i64> },
    AddNote { id: Id, group: Id, title: String, body: String },
    UpdateNote { id: Id, title: String, body: String, pinned: bool, group: Id },
    Delete { id: Id },                      // note or task (a task takes its subtasks)
    Restore { id: Id },
    ReminderFired { id: Id },
    Snooze { reminder: Id, until: i64 },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Bucket { Overdue, Today, Upcoming, Undated }
#[derive(Clone, PartialEq, Eq, Debug)] pub enum View { Today, Overdue, Upcoming, All, Group(Id), Deleted }
pub enum Quick { Task(String), Note(String), Nothing }
pub struct Due { pub fire: Vec<Id>, pub missed: Vec<Id> }   // reminder ids

pub const DEFAULT_OFFSETS: [i64; 2] = [0, 15];
pub const OFFSET_CHOICES: [i64; 6] = [0, 5, 15, 30, 60, 1440];
pub const PURGE_SECS: i64 = 30 * 86_400;
pub const MISSED_WINDOW_SECS: i64 = 86_400;
pub const MAX_CATCH_UP: usize = 3;
pub const POPUP_ROWS: usize = 8;
pub const TITLE_MAX: usize = 300;

pub fn bucket(t: &Task, now: i64, offset: i64) -> Bucket;   // offset = local seconds east of UTC
pub fn tasks_in<'a>(b: &'a Board, view: &View, now: i64, offset: i64, query: &str) -> Vec<&'a Task>;
pub fn count(b: &Board, view: &View, now: i64, offset: i64) -> usize;   // undone, top-level, live
pub fn badge(b: &Board, now: i64, offset: i64) -> usize;               // Overdue + Today
pub fn notes_in<'a>(b: &'a Board, group: Option<&str>, query: &str) -> Vec<&'a Note>;
pub fn subtasks<'a>(b: &'a Board, parent: &str) -> Vec<&'a Task>;     // live, created order
pub fn popup_rows<'a>(b: &'a Board, now: i64, offset: i64) -> Vec<(Bucket, &'a Task)>;
pub fn matches(query: &str, title: &str, body: &str) -> bool;
pub fn parse_quick(s: &str) -> Quick;
pub fn remind_at(due: i64, r: &Reminder) -> i64;            // snoozed_until, else due - offset*60
pub fn due_reminders(b: &Board, now: i64) -> Due;
pub fn next_wake(b: &Board, now: i64) -> Option<i64>;
pub fn rearm(rs: &mut [Reminder], new_due: i64, now: i64);  // clears fired/snooze where new time > now
pub fn expired(deleted_at: i64, now: i64) -> bool;          // now - deleted_at >= PURGE_SECS
```
Rules the tests pin: `bucket` — `due < now` and not done → Overdue; else same local day as `now` → Today; later → Upcoming; `None` → Undated. `tasks_in` returns live top-level tasks (no `parent`, no `deleted_at`; `View::Deleted` returns only deleted ones, newest deletion first); undone first sorted by (Overdue first, due ascending with None last, priority descending, created ascending); done ones after, `done_at` descending. `View::Today` = Today bucket; `Overdue`; `Upcoming`; `All` = everything live; `Group(id)` = that group only. `notes_in`: live notes, group `None` = all, pinned first then `updated_at` descending. `popup_rows`: undone Overdue, then Today, then Undated (newest created first), at most `POPUP_ROWS`. `parse_quick`: trimmed; empty → Nothing; `#rest` → Note(rest trimmed) (Nothing if rest empty); else Task, cut to `TITLE_MAX` chars. `due_reminders`: reminders whose task is live, undone, has `due`, not fired, `remind_at <= now`; those with `now - at < MISSED_WINDOW_SECS` sorted latest first → first `MAX_CATCH_UP` in `fire`, the rest in `missed`; older ones in `missed`.

- [ ] **Step 1: Write the failing tests** in `todo.rs` `mod tests`, with a helper `task(id, due: Option<i64>) -> Task` and `const WIB: i64 = 7 * 3600`:
  - `buckets_follow_local_day`: `now` = 2026-11-29 10:00 WIB (`1_764_385_200`); due 09:00 same day → Overdue; 23:59 → Today; next day 00:00 → Upcoming; None → Undated; done task due 09:00 → Today (not Overdue).
  - `tasks_sort_overdue_then_due_then_priority`: assert the id order for a fixed set (overdue High, today Low, today High at same time, undated, done) → `["overdue", "today_high", "today_low", "undated", "done"]`.
  - `subtasks_and_deleted_stay_out_of_views_and_counts`: a subtask due today and a deleted task due today don't appear in `tasks_in(Today)` and aren't counted by `badge`; `View::Deleted` lists the deleted one.
  - `badge_counts_overdue_and_today_only`: overdue + today + upcoming + undated → `badge == 2`.
  - `notes_pinned_first_then_recent`.
  - `search_needs_every_word_case_insensitive`: `matches("laporan KANTOR", "Kirim laporan", "untuk kantor pusat")` true; `matches("laporan rumah", …)` false; `matches("  ", "x", "")` true.
  - `popup_rows_order_and_limit`: 3 overdue, 4 today, 5 undated → 8 rows: 3 Overdue, 4 Today, 1 Undated (the newest).
  - `quick_add_parses_hash_as_note`: `"  beli kopi "` → Task("beli kopi"); `"#ide baru"` → Note("ide baru"); `"#"` and `"   "` → Nothing; 400 chars → Task of 300 chars.
  - `due_reminders_fire_once_and_catch_up_three`: 5 reminders due within the last hour → `fire.len() == 3` (latest three), `missed.len() == 2`; one due 2 days ago → missed.
  - `fired_reminder_does_not_fire_again`: `fired_at = Some(_)` → not in fire or missed.
  - `done_task_does_not_remind`.
  - `snooze_overrides_offset`: `remind_at(due, &Reminder{snoozed_until: Some(x), ..}) == x`.
  - `moving_due_later_rearms`: fired reminder, `rearm(&mut rs, now + 3600, now)` → `fired_at == None`; moving to the past leaves it fired.
  - `next_wake_is_earliest_future_reminder`.
  - `purge_after_thirty_days`: `expired(now - PURGE_SECS, now)` true, `expired(now - PURGE_SECS + 1, now)` false.
- [ ] **Step 2:** Run `powershell.exe -NoProfile -File tools/cargo.ps1 test -p island-core todo`. Expected: FAIL (does not compile: items missing).
- [ ] **Step 3:** Implement the interfaces above in `core/src/todo.rs`. Local day = `(t + offset).div_euclid(86_400)`.
- [ ] **Step 4:** Run the same command. Expected: all `todo::tests` PASS.
- [ ] **Step 5:** Commit `feat(core): notes and to-do model, views and reminder rules`.

### Task 3: Bar item `todo` and its page kind

**Files:** Modify `c-rust/crates/core/src/bar_items.rs`, `c-rust/crates/core/src/settings.rs` (only if the saved-list migration lives there; keep it where `bar.items` is parsed).

**Interfaces — Produces:** `ItemId::Todo` (name `"todo"`), `PageKind::Todo`, `ItemId::Todo.page() == Some(PageKind::Todo)`, `DEFAULT_ITEMS` gains `Todo` between `ControlCenter` and `Clock` (array length 11). `pub fn with_new_items(saved: Vec<String>) -> Vec<String>` inserts `"todo"` before `"clock"` (or at the end without a clock) when `"todo"` is absent **and** the settings key `bar.itemsVersion` is below 2; settings get `#[serde(rename = "bar.itemsVersion")] pub items_version: u32` (default 0), written as 2 after the migration so a user who later removes `todo` keeps it removed.

- [ ] **Step 1:** Tests in `bar_items.rs`: `todo_opens_its_page` (`Todo.page() == Some(PageKind::Todo)`), existing `name_is_the_inverse_of_parse` covers `"todo"`; `saved_list_gets_todo_before_clock_once`: `with_new_items(vec!["wifi","clock"])` → `["wifi","todo","clock"]`; already containing `"todo"` → unchanged. In `settings.rs`: `items_version_defaults_to_zero_and_round_trips`.
- [ ] **Step 2:** Run `… test -p island-core bar_items settings`. Expected: FAIL.
- [ ] **Step 3:** Implement; fix every `match` on `ItemId`/`PageKind` in `island-win` (bar_window item drawing: glyph `"\u{E73A}"` CheckboxComposite, plus the badge from Task 6 later — for now the glyph only; `popover` maps `PageKind::Todo` → `PageId::Todo` placeholder that Task 6 fills, so compile with a temporary `todo!()`-free stub page that draws nothing).
- [ ] **Step 4:** Run `powershell.exe -NoProfile -File tools/cargo.ps1 test --workspace`. Expected: PASS.
- [ ] **Step 5:** Commit `feat(bar): to-do item`.

### Task 4: `island-win::store` — SQLite file, edits, backups, recovery

**Files:** Create `c-rust/crates/win/src/store.rs`; Modify `c-rust/crates/win/src/lib.rs`.

**Interfaces — Consumes:** `island_core::todo::{Board, Edit, Group, Note, Task, Reminder, Kind, Priority, DEFAULT_OFFSETS, expired, rearm}`.
**Produces:**
```rust
pub enum Opened { Fresh, Existing, Recovered }
pub struct Store { /* rusqlite::Connection, dir */ }
impl Store {
    pub fn open(dir: &Path, now: i64) -> rusqlite::Result<(Store, Opened)>;
    pub fn load(&self) -> rusqlite::Result<Board>;
    pub fn apply(&mut self, edit: &Edit, now: i64) -> rusqlite::Result<()>;
    pub fn backup(&self, now: i64, changed: bool);   // hourly (if changed) + daily, prunes to 24/7
    pub fn purge(&mut self, now: i64) -> rusqlite::Result<usize>;
}
```
Schema (version 1, in `schema_version`): main spec section 7 tables with INTEGER times, plus `groups.builtin INTEGER`, `reminders.offset_min INTEGER NOT NULL`, `reminders.snoozed_until INTEGER`. Fresh database creates builtin groups "Tugas" (Task) and "Catatan" (Note). `apply` rules: `AddTask` with `due` inserts `DEFAULT_OFFSETS` reminders; `UpdateTask` that changes `due` from None to Some adds defaults if the task has none, and calls `rearm`; `SetDone{done:true}` sets `done_at = now`; `Delete` of a task also soft-deletes its subtasks; `DeleteGroup` on a builtin group is a no-op, otherwise moves its notes/tasks (and those of its subgroups) to the builtin group of its kind and soft-deletes the group and subgroups; every edit runs in one transaction and bumps `updated_at`. Text is cut to `TITLE_MAX` (titles) and 1 MB (bodies). Backups: `backup/hourly-YYYYMMDDHH.db` and `backup/daily-YYYYMMDD.db` via `rusqlite::backup`. Open: `PRAGMA integrity_check`; on failure or open error rename `data.db` to `data.corrupt-<unix>.db`, create a fresh DB, copy readable rows table by table from the corrupt file (skip rows that error), then add rows from the newest backup whose `id` is missing, return `Opened::Recovered`.

- [ ] **Step 1:** Tests in `store.rs` using a temp dir under `std::env::temp_dir()` (unique name per test, removed at the end):
  - `fresh_store_has_builtin_groups`: `open` → `Opened::Fresh`; `load().groups` has "Tugas" (Task, builtin) and "Catatan" (Note, builtin).
  - `store_survives_reopen`: add a note with a 2 KB body and a task with due; drop; reopen → `Opened::Existing`, both present byte-identical.
  - `task_with_due_gets_default_reminders`: offsets `[0, 15]`.
  - `deleting_a_task_takes_subtasks_and_restore_brings_back_the_task`.
  - `deleting_a_group_moves_its_items_to_builtin`; `builtin_group_cannot_be_deleted`.
  - `purge_removes_only_expired`.
  - `long_title_is_cut`: 400-char title stored as 300 chars.
  - `backup_writes_hourly_and_daily_and_prunes`: 30 hourly calls with `changed = true` over 30 hours → 24 hourly files.
  - `garbage_file_is_kept_and_recovered_from_backup`: create, add a note, `backup`, overwrite `data.db` with 4 KB of `0xAB`, reopen → `Opened::Recovered`, a `data.corrupt-*.db` exists, the note is back.
- [ ] **Step 2:** Run `… test -p island-win store`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `… test -p island-win store`. Expected: PASS.
- [ ] **Step 5:** Commit `feat(store): notes and to-do database with backups and recovery`.

### Task 5: Store worker, reminder toasts, Start Menu shortcut

**Files:** Create `c-rust/crates/win/src/system/store_worker.rs`, `c-rust/crates/win/src/toast.rs`; Modify `system/mod.rs`, `lib.rs`; Delete `examples/toast_spike.rs`.

**Interfaces — Consumes:** Task 2 rules, Task 4 `Store`.
**Produces:**
- `Snapshot.board: Option<Arc<island_core::todo::Board>>` (None until loaded or when the store failed to open).
- `Command::Todo(island_core::todo::Edit)` routed to the store thread by `System::send`.
- `toast::ensure_shortcut()` (creates/updates `KipShell.lnk` with AUMID `KipShell` once at start), `toast::remind(task_id: &str, reminder_id: &str, title: &str, due_text: &str, on: fn(ToastAnswer))` with `pub enum ToastAnswer { Open(String), Done(String /*task*/), Snooze(String /*reminder*/) }`, `toast::notice(title: &str, body: &str)` for the one-time recovery message ("Data Notes & To-do dipulihkan").
- `pub fn local_offset() -> i64` in `win/src/clock.rs` (seconds east of UTC, from `GetTimeZoneInformation`; shortcut: ignores DST, fine for Indonesia; upgrade with `GetDynamicTimeZoneInformation` if needed).

Worker loop (`system-store`): open `Store` (on `Recovered` → `toast::notice`), `purge`, publish `board`; then `recv_timeout(min(next_wake - now, 30 s))`: on `Command::Todo(e)` → `apply`, reload, publish, mark changed; on timeout → `due_reminders`: for each `missed` apply `ReminderFired`; for each `fire` **apply `ReminderFired` first, then** show the toast (so a crash never repeats it); hourly `backup(now, changed)`. Toast answers arrive on a WinRT thread: `Done` → `send(Command::Todo(SetDone))`, `Snooze` → `send(Command::Todo(Snooze{until: now + 600}))`, `Open(id)` → post to the bar window a message that calls `notes_window::open(Some(id))` on the UI thread (Task 7 provides `open`; until then log-free no-op).

- [ ] **Step 1:** Ignored live test `#[ignore] fn toast_shows_with_kipshell_name()` in `toast.rs` (manual, like the DND test). Unit-test the pure part only: `due_text(due: i64, now: i64, offset: i64) -> String` in `core::todo` → `"14.00"` today, `"Besok 09.30"`, `"Kam 4 Des 14.00"`; add it to Task 2's module with test `due_text_is_short_and_local`.
- [ ] **Step 2:** Run `… test -p island-core due_text`. Expected: FAIL; implement; PASS.
- [ ] **Step 3:** Implement worker, toast, shortcut, `local_offset`; wire `Command::Todo`; delete `toast_spike.rs`.
- [ ] **Step 4:** Run `powershell.exe -NoProfile -File tools/cargo.ps1 test --workspace` and `build --examples`. Expected: PASS, builds.
- [ ] **Step 5:** Commit `feat(todo): store worker and reminder toasts`.

### Task 6: Popover page `Todo` and the bar badge

**Files:** Create `c-rust/crates/win/src/popover/todo.rs`; Modify `popover/mod.rs` (`PageId::Todo`, `make`, `Action::OpenTodo(Option<String>)`), `bar_window.rs` (badge, `Action::OpenTodo` → `notes_window::open`), `examples/popover_preview.rs` (`todo` argument with a sample `Board`).

**Interfaces — Consumes:** `popup_rows`, `badge`, `parse_quick`, `due_text`, `Snapshot.board`, `Command::Todo`, `crate::clock::local_offset`. UUIDs: `CoCreateGuid` bytes through `island_core::tray_pins::guid_string`.
**Produces:** `Action::OpenTodo(Option<String>)` (Some = focus that task).

Layout (DIP, width as other popovers): title "To-do hari ini"; one-line input "Tambah to-do…" (reuse the Wi-Fi password field's typing code: `char`/`key`, caret, no logging; Enter → `parse_quick` → `AddTask{group: builtin Tugas, due: None}` or `AddNote{group: builtin Catatan}`); sections "Terlambat" (red `Rgb(255, 99, 99)` due text), "Hari ini", "Tanpa tanggal" with rows: check circle (click → `SetDone{done:true}`, 0.2 s fill animation), title, due text right; row click → `Action::OpenTodo(Some(id))`; empty state "Tidak ada to-do hari ini"; button "Buka Notes & To-do" → `Action::OpenTodo(None)`. When `board` is None: "Notes & To-do belum siap" and only the open button. Badge: small accent circle with `badge()` on the item glyph's top-right when > 0 (9+ shows "9+").

- [ ] **Step 1:** Pure layout test in `core` only if a layout helper is added (`todo_layout::rows_height(n)`), else none; the visual check is Step 4.
- [ ] **Step 2:** Implement.
- [ ] **Step 3:** Run `powershell.exe -NoProfile -File tools/cargo.ps1 test --workspace` and `build --examples`. Expected: PASS.
- [ ] **Step 4:** `popover_preview todo 6` and `popover_preview todo 6 glass`, screenshot, check: no truncated text at 3 sections × 8 rows, red overdue, legible over glass.
- [ ] **Step 5:** Commit `feat(todo): bar popup with today's to-dos and quick add`.

### Task 7: Notes & To-do window

**Files:** Create `c-rust/crates/win/src/notes_window/mod.rs` (window, wndproc, layout, drawing), `notes_window/controls.rs` (EDIT/DateTimePicker creation, dark styling, get/set text); Modify `lib.rs`, `canvas.rs` (`pub fn paint(&mut self, hdc: HDC, width: i32, height: i32)` that BitBlts the canvas DIB onto a normal window's DC), `power.rs` (menu item "Notes & To-do" under "Pengaturan KipShell"), `bar_window.rs` (forward each new snapshot's `board` to `notes_window::snapshot`, `destroy` on exit).

**Interfaces — Consumes:** all of Task 2 views, `Command::Todo`, `Snapshot.board`, `due_text`, `local_offset`, `guid_string`.
**Produces:** `pub fn open(focus: Option<String>)`, `pub fn snapshot(board: &Arc<Board>)`, `pub fn destroy()` (flushes pending edits first).

Behaviour (spec section 2 "Jendela"): normal top-level window (`WS_OVERLAPPEDWINDOW`), Mica (`DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_MAINWINDOW`) + `DWMWA_USE_IMMERSIVE_DARK_MODE`; default 980×640 DIP, min 760×480, position/size saved in `settings.json` key `notes.window` (`[x, y, w, h]`). Three columns: sidebar 220 DIP, list 300 DIP, detail rest. Sidebar: search EDIT; TO-DO (Hari ini, Terlambat, Akan datang, Semua, task groups) with `count`; NOTES (Semua, note groups indented by depth); "Baru dihapus" only when anything is deleted; "+ Grup" (new group under the current section, name EDIT inline). Right-click group: Ganti nama / Grup baru di dalamnya (notes only) / Hapus (not builtin). List: header with "+" (new task or note in the current group/builtin, focus title); rows per spec; done tasks hidden behind "Tampilkan selesai (n)". Detail: title EDIT; task: DateTimePicker date + time (`DTS_SHOWNONE`), priority chips, group dropdown (popup menu), reminder chips from `OFFSET_CHOICES`, subtasks (check, title, ✕, "+ tambah" EDIT), description multi-line EDIT; note: pin toggle, group, body multi-line EDIT. In "Baru dihapus": detail shows "Pulihkan". Autosave: `EN_CHANGE` restarts a 500 ms timer; timer, item switch, window close and `destroy` send `UpdateTask`/`UpdateNote` when the text differs from the board. Del in the list → `Delete`. Controls created on open, destroyed on close; `EM_SETLIMITTEXT` 300 / 1_048_576. Dark controls: `SetWindowTheme(h, "DarkMode_Explorer")`, `WM_CTLCOLOREDIT`/`WM_CTLCOLORSTATIC` with text `Rgb(235,235,240)` on `Rgb(32,32,36)`. A snapshot arriving while the user types never overwrites the focused control's text.

- [ ] **Step 1:** Pure helpers into `core::todo` with tests: `group_tree(b: &Board, kind: Kind) -> Vec<(usize /*depth*/, &Group)>` (`group_tree_orders_children_under_parents`), `differs(t: &Task, title, description) -> bool` used by autosave (`differs_only_on_real_change`).
- [ ] **Step 2:** Run `… test -p island-core todo`. Expected: FAIL; implement helpers; PASS.
- [ ] **Step 3:** Implement the window.
- [ ] **Step 4:** Run `powershell.exe -NoProfile -File tools/cargo.ps1 test --workspace`, `build --release`. Expected: PASS. Manual check (run a debug build with `APPDATA` pointed at a scratch folder, which `paths::data_dir()` reads, so the real data is untouched): create group, task with due + subtasks, note with multi-line body, type then close within 0.5 s and reopen (text kept), delete → Baru dihapus → Pulihkan, search finds a body word, IME/paste work.
- [ ] **Step 5:** Commit `feat(todo): Notes & To-do window`.

### Task 8: Opening from toasts across restarts

**Files:** Modify `c-rust/crates/kipshell/src/main.rs`, `win/src/bar_window.rs`, `win/src/toast.rs`.

**Produces:** `kipshell.exe --open-todo <id>`: when another instance holds `Local\KipShell.Shell`, find its bar window (class used by `bar_window`) and send `WM_COPYDATA` (`dwData = 0x4B54`, payload UTF-16 id), then exit. The bar window calls `ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW)` and on that message calls `notes_window::open(Some(id))` (ids validated: 36-char UUID shape, else `open(None)`). Toast XML gets `launch="--open-todo <task id>"` so Windows starts the exe with it when the original toast object is gone.

- [ ] **Step 1:** Test in `core::todo`: `is_id(s: &str) -> bool` (`ids_are_uuid_shaped_only`: a guid_string output true; `"../x"`, `""`, 37 chars false).
- [ ] **Step 2:** Run → FAIL; implement → PASS.
- [ ] **Step 3:** Implement forwarding.
- [ ] **Step 4:** Full suite + release build. Expected: PASS.
- [ ] **Step 5:** Commit `feat(todo): open a to-do from its reminder after a restart`.

### Task 9: Deploy and live check

- [ ] **Step 1:** `build --release`, deploy elevated with the scratchpad `drive.ps1 -Deploy` (user approves UAC).
- [ ] **Step 2:** Live: bar shows the to-do item; quick add "test pengingat" with a deadline 2 minutes ahead set in the window; toast "KipShell" appears at the deadline and 15-min one fires immediately if inside the window rules; "Tunda 10 menit" and "Selesai" work; restart KipShell, click an old toast → window opens. Delete the test items afterwards (they go to Baru dihapus; purge not forced).
- [ ] **Step 3:** RAM: `Get-Process kipshell` working set with the window closed ≤ 60 MB.
- [ ] **Step 4:** Final whole-branch review (fresh reviewer), fix Critical/Important, commit.
