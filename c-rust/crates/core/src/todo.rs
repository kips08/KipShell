//! Notes and to-dos: the model, the edits the UI sends, and the view, sort and reminder rules.
//! Times are unix seconds (UTC); `offset` is local seconds east of UTC.
//! The `Debug` derives are for tests only: note and to-do text is never logged.

use crate::calendar;
use std::cmp::Reverse;

/// The braced UUID text `tray_pins::guid_string` makes.
pub type Id = String;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Note,
    Task,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum Priority {
    #[default]
    None = 0,
    Low = 1,
    Medium = 2,
    High = 3,
}

/// How a to-do comes back once it is ticked (`next_due`); the number is what the store keeps.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Repeat {
    #[default]
    None = 0,
    Daily = 1,
    Weekly = 2,
    Monthly = 3,
    /// Monday to Friday.
    Weekdays = 4,
}

/// Beside a repeating to-do's deadline in a row.
pub const REPEAT_MARK: &str = "↻";

impl Repeat {
    /// The stored number; anything unknown is no repeat.
    pub fn from_i64(n: i64) -> Repeat {
        match n {
            1 => Repeat::Daily,
            2 => Repeat::Weekly,
            3 => Repeat::Monthly,
            4 => Repeat::Weekdays,
            _ => Repeat::None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: Id,
    pub kind: Kind,
    pub parent: Option<Id>,
    pub name: String,
    pub sort: i64,
    pub builtin: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: Id,
    pub group: Id,
    pub title: String,
    pub body: String,
    pub pinned: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub id: Id,
    pub group: Id,
    pub parent: Option<Id>,
    pub title: String,
    pub description: String,
    pub due: Option<i64>,
    pub priority: Priority,
    pub done_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
    pub repeat: Repeat,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reminder {
    pub id: Id,
    pub task: Id,
    pub offset_min: i64,
    pub fired_at: Option<i64>,
    pub snoozed_until: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    pub groups: Vec<Group>,
    pub notes: Vec<Note>,
    pub tasks: Vec<Task>,
    pub reminders: Vec<Reminder>,
}

/// What the UI asks the store to change.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    AddGroup { id: Id, kind: Kind, parent: Option<Id>, name: String },
    RenameGroup { id: Id, name: String },
    /// Contents move to the builtin group of its kind.
    DeleteGroup { id: Id },
    AddTask { id: Id, group: Id, parent: Option<Id>, title: String, due: Option<i64>, priority: Priority },
    UpdateTask { id: Id, title: String, description: String, due: Option<i64>, priority: Priority, group: Id },
    SetDone { id: Id, done: bool },
    SetReminders { task: Id, offsets: Vec<i64> },
    SetRepeat { id: Id, repeat: Repeat },
    AddNote { id: Id, group: Id, title: String, body: String },
    UpdateNote { id: Id, title: String, body: String, pinned: bool, group: Id },
    /// A note or a task (a task takes its subtasks).
    Delete { id: Id },
    Restore { id: Id },
    ReminderFired { id: Id },
    Snooze { reminder: Id, until: i64 },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bucket {
    Overdue,
    Today,
    Upcoming,
    Undated,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum View {
    Today,
    Overdue,
    Upcoming,
    All,
    Group(Id),
    Deleted,
}

/// What the bar's one-line box adds.
pub enum Quick {
    Task(String),
    Note(String),
    Nothing,
}

/// Reminder ids: `fire` shows a toast, `missed` is only marked fired.
pub struct Due {
    pub fire: Vec<Id>,
    pub missed: Vec<Id>,
}

pub const DEFAULT_OFFSETS: [i64; 2] = [0, 15];
pub const OFFSET_CHOICES: [i64; 6] = [0, 5, 15, 30, 60, 1440];
/// A deadline picked or typed without a time: 09.00 (minutes after midnight).
pub const DEFAULT_DUE_MIN: u32 = 9 * 60;
pub const PURGE_SECS: i64 = 30 * 86_400;
pub const MISSED_WINDOW_SECS: i64 = 86_400;
pub const MAX_CATCH_UP: usize = 3;
/// A reminder this late still counts as on time (the store worker wakes at least every 30 s).
pub const ON_TIME_SECS: i64 = 60;
/// A reminder shown later than this (the PC was asleep or off) says "Terlewat".
pub const MISSED_LATE_SECS: i64 = 300;
pub const POPUP_ROWS: usize = 8;
/// How far ahead the bar looks for the next deadline.
pub const NEXT_HORIZON_SECS: i64 = 12 * 3600;
pub const TITLE_MAX: usize = 300;
/// Note body / task description limit in UTF-16 units: what the editor control counts.
pub const BODY_MAX: usize = 1 << 20;

fn local_day(t: i64, offset: i64) -> i64 {
    (t + offset).div_euclid(86_400)
}

pub fn bucket(t: &Task, now: i64, offset: i64) -> Bucket {
    let Some(due) = t.due else { return Bucket::Undated };
    let (day, today) = (local_day(due, offset), local_day(now, offset));
    if (due < now && t.done_at.is_none()) || day < today {
        Bucket::Overdue
    } else if day == today {
        Bucket::Today
    } else {
        Bucket::Upcoming
    }
}

/// Top-level tasks of a view: undone first (overdue, then due, priority, age), done ones after.
pub fn tasks_in<'a>(b: &'a Board, view: &View, now: i64, offset: i64, query: &str) -> Vec<&'a Task> {
    let mut out: Vec<&Task> = b
        .tasks
        .iter()
        .filter(|t| t.parent.is_none() && t.deleted_at.is_some() == (*view == View::Deleted))
        .filter(|t| match view {
            View::Today => bucket(t, now, offset) == Bucket::Today,
            View::Overdue => bucket(t, now, offset) == Bucket::Overdue,
            View::Upcoming => bucket(t, now, offset) == Bucket::Upcoming,
            View::All | View::Deleted => true,
            View::Group(id) => t.group == *id,
        })
        .filter(|t| matches(query, &t.title, &t.description))
        .collect();
    if *view == View::Deleted {
        out.sort_by_key(|t| Reverse(t.deleted_at));
    } else {
        out.sort_by_key(|t| {
            let undone = (bucket(t, now, offset) != Bucket::Overdue, t.due.is_none(), t.due, Reverse(t.priority), t.created_at);
            (t.done_at.is_some(), Reverse(t.done_at), undone)
        });
    }
    out
}

/// Undone top-level tasks in a view.
pub fn count(b: &Board, view: &View, now: i64, offset: i64) -> usize {
    tasks_in(b, view, now, offset, "").iter().filter(|t| t.done_at.is_none()).count()
}

pub fn badge(b: &Board, now: i64, offset: i64) -> usize {
    count(b, &View::Overdue, now, offset) + count(b, &View::Today, now, offset)
}

/// Live notes (all groups for `None`), pinned first, then last changed.
pub fn notes_in<'a>(b: &'a Board, group: Option<&str>, query: &str) -> Vec<&'a Note> {
    let mut out: Vec<&Note> = b
        .notes
        .iter()
        .filter(|n| n.deleted_at.is_none() && group.is_none_or(|g| n.group == g) && matches(query, &n.title, &n.body))
        .collect();
    out.sort_by_key(|n| (Reverse(n.pinned), Reverse(n.updated_at)));
    out
}

/// Live subtasks, in the order they were made.
pub fn subtasks<'a>(b: &'a Board, parent: &str) -> Vec<&'a Task> {
    let mut out: Vec<&Task> =
        b.tasks.iter().filter(|t| t.deleted_at.is_none() && t.parent.as_deref() == Some(parent)).collect();
    out.sort_by_key(|t| t.created_at);
    out
}

/// The bar popup: undone overdue, today, then undated (newest first), at most `POPUP_ROWS`.
/// How many to-dos `popup_rows` would list without its limit (overdue, today, undated).
pub fn popup_count(b: &Board, now: i64, offset: i64) -> usize {
    badge(b, now, offset) + tasks_in(b, &View::All, now, offset, "").iter().filter(|t| t.due.is_none() && t.done_at.is_none()).count()
}

pub fn popup_rows<'a>(b: &'a Board, now: i64, offset: i64) -> Vec<(Bucket, &'a Task)> {
    let undone = |view| tasks_in(b, &view, now, offset, "").into_iter().filter(|t| t.done_at.is_none());
    let mut undated: Vec<&Task> = undone(View::All).filter(|t| t.due.is_none()).collect();
    undated.sort_by_key(|t| Reverse(t.created_at));
    undone(View::Overdue)
        .map(|t| (Bucket::Overdue, t))
        .chain(undone(View::Today).map(|t| (Bucket::Today, t)))
        .chain(undated.into_iter().map(|t| (Bucket::Undated, t)))
        .take(POPUP_ROWS)
        .collect()
}

/// The bar's next deadline: the earliest due of the agenda up to `now + horizon` (overdue ones
/// come first by being earlier), then higher priority, then the older one.
pub fn next_up(b: &Board, now: i64, horizon: i64) -> Option<&Task> {
    agenda(b).filter(|t| t.due.is_some_and(|d| d <= now + horizon)).min_by_key(|t| (t.due, Reverse(t.priority), t.created_at))
}

/// Undone, live, top-level tasks with a deadline: what the calendar shows.
fn agenda(b: &Board) -> impl Iterator<Item = &Task> {
    b.tasks.iter().filter(|t| t.done_at.is_none() && t.deleted_at.is_none() && t.parent.is_none() && t.due.is_some())
}

/// For each cell of `calendar::grid(year, month)`: Some(true) when an in-month day has an
/// overdue to-do, Some(false) when it only has ones still to come, None otherwise.
pub fn due_days(b: &Board, year: i32, month: u32, now: i64, offset: i64) -> [Option<bool>; 42] {
    let first = local_day(from_local((year, month, 1, 0, 0), offset), offset);
    let lead = i64::from(calendar::weekday(year, month, 1));
    let days = i64::from(calendar::days_in_month(year, month));
    let mut out = [None; 42];
    for t in agenda(b) {
        let due = t.due.unwrap_or_default();
        let i = local_day(due, offset) - first;
        if (0..days).contains(&i) {
            let cell = &mut out[(lead + i) as usize];
            *cell = Some(cell.unwrap_or(false) || due < now);
        }
    }
    out
}

/// A local day's to-dos for the calendar's agenda, by deadline then priority.
pub fn on_day(b: &Board, year: i32, month: u32, day: u32, offset: i64) -> Vec<&Task> {
    let target = local_day(from_local((year, month, day, 0, 0), offset), offset);
    let mut out: Vec<&Task> = agenda(b).filter(|t| t.due.is_some_and(|d| local_day(d, offset) == target)).collect();
    out.sort_by_key(|t| (t.due, Reverse(t.priority)));
    out
}

/// Every word of `query` appears in the title or body, ignoring case; an empty query matches.
pub fn matches(query: &str, title: &str, body: &str) -> bool {
    let text = format!("{title}\n{body}").to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| text.contains(w))
}

pub fn parse_quick(s: &str) -> Quick {
    let s = s.trim();
    match s.strip_prefix('#') {
        _ if s.is_empty() => Quick::Nothing,
        Some(rest) if rest.trim().is_empty() => Quick::Nothing,
        Some(rest) => Quick::Note(rest.trim().to_owned()),
        None => Quick::Task(s.chars().take(TITLE_MAX).collect()),
    }
}

/// A quick-add line read for its deadline and priority.
#[derive(Clone, Debug, PartialEq)]
pub struct Parsed {
    pub title: String,
    pub due: Option<i64>,
    pub priority: Priority,
}

/// Reads "beli susu besok 14.00 !tinggi": a day (hari ini, besok, lusa, senin..minggu = the next
/// such day, "tgl 5", "5 des"), a time ("14.00", "14:00", "jam 9", "9 pagi", "3 sore", "8 malam")
/// and a priority (!tinggi/!sedang/!rendah, !1/!2/!3). Every other word stays in the title, as
/// does a second day or time. A day alone takes `default_min` (minutes after midnight), or the
/// next whole hour when that is already gone today; a time alone is today's, or tomorrow's once gone.
pub fn parse_task(s: &str, now: i64, offset: i64, default_min: u32) -> Parsed {
    let words: Vec<&str> = s.split_whitespace().collect();
    let low: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let word = |i: usize| low.get(i).map_or("", String::as_str);
    let today = local_day(now, offset);
    let (ty, tm, td) = civil(today);
    let (mut day, mut time, mut priority) = (None, None, Priority::None);
    let mut used = vec![false; words.len()];
    let mut i = 0;
    while i < words.len() {
        let w = word(i);
        let mut n = 0;
        if day.is_none() {
            let weekday = calendar::DAYS.iter().position(|d| d.eq_ignore_ascii_case(w) || (w == "jum'at" && *d == "Jumat"));
            let found = match (w, weekday) {
                ("hari", _) if word(i + 1) == "ini" => Some((2, today)),
                ("besok", _) => Some((1, today + 1)),
                ("lusa", _) => Some((1, today + 2)),
                // "minggu depan" is "next week": not a day.
                (_, Some(_)) if matches!(word(i + 1), "depan" | "ini" | "lalu") => None,
                // "2 minggu", "tiap minggu", "akhir minggu": the week, not Sunday.
                (_, Some(_)) if i > 0 && (number(word(i - 1)).is_some() || matches!(word(i - 1), "tiap" | "setiap" | "akhir")) => None,
                (_, Some(k)) => {
                    let ahead = (k as i64 - i64::from(calendar::weekday(ty, tm, td))).rem_euclid(7);
                    Some((1, today + if ahead == 0 { 7 } else { ahead }))
                }
                ("tgl" | "tanggal", _) => number(word(i + 1)).and_then(|d| date_on(d, None, (ty, tm, td))).map(|t| (2, t)),
                _ => number(w).zip(month(word(i + 1))).and_then(|(d, m)| date_on(d, Some(m), (ty, tm, td))).map(|t| (2, t)),
            };
            if let Some((k, d)) = found {
                (n, day) = (k, Some(d));
            }
        }
        if n == 0 && time.is_none() {
            // "jam 9", "14.00", "9 pagi": the clock, then an optional part of the day.
            let at = if w == "jam" { 1 } else { 0 };
            let clock = clock(word(i + at)).filter(|(h, m)| at == 1 || *m > 0 || word(i).contains(['.', ':']) || part_of_day(*h, word(i + 1)).is_some());
            if let Some((h, m)) = clock {
                let h2 = part_of_day(h, word(i + at + 1));
                (n, time) = (at + 1 + usize::from(h2.is_some()), Some((h2.unwrap_or(h), m)));
            }
        }
        if n == 0 && priority == Priority::None {
            priority = match w {
                "!tinggi" | "!1" => Priority::High,
                "!sedang" | "!2" => Priority::Medium,
                "!rendah" | "!3" => Priority::Low,
                _ => Priority::None,
            };
            n = usize::from(priority != Priority::None);
        }
        used[i..i + n].iter_mut().for_each(|u| *u = true);
        i += n.max(1);
    }
    let at = |d: i64, (h, m): (u32, u32)| d * 86_400 + i64::from(h * 3600 + m * 60) - offset;
    let due = match (day, time) {
        (Some(d), Some(t)) => Some(at(d, t)),
        (Some(d), None) => {
            let t = at(d, (default_min / 60, default_min % 60));
            Some(if t > now { t } else { ((now + offset).div_euclid(3600) + 1) * 3600 - offset })
        }
        (None, Some(t)) => Some(if at(today, t) > now { at(today, t) } else { at(today + 1, t) }),
        (None, None) => None,
    };
    let rest: Vec<&str> = words.iter().zip(&used).filter(|(_, u)| !**u).map(|(w, _)| *w).collect();
    let title = if rest.is_empty() { s.trim().to_owned() } else { rest.join(" ") };
    Parsed { title: title.chars().take(TITLE_MAX).collect(), due, priority }
}

/// The small line under a quick-add box: "Besok 14.00 · Prioritas tinggi"; None when nothing was read.
pub fn quick_chip(p: &Parsed, now: i64, offset: i64) -> Option<String> {
    let level = match p.priority {
        Priority::High => Some("Prioritas tinggi"),
        Priority::Medium => Some("Prioritas sedang"),
        Priority::Low => Some("Prioritas rendah"),
        Priority::None => None,
    };
    let parts: Vec<String> = p.due.map(|d| due_text(d, now, offset)).into_iter().chain(level.map(String::from)).collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn number(w: &str) -> Option<u32> {
    w.bytes().all(|b| b.is_ascii_digit()).then(|| w.parse().ok()).flatten().filter(|n| (1..=31).contains(n))
}

/// "jan".."des", "januari".."desember" (and "agt"/"ags"), as 1..=12.
fn month(w: &str) -> Option<u32> {
    let w = match w {
        "agt" | "ags" => "agu",
        w => w,
    };
    (w.len() >= 3).then(|| calendar::MONTHS.iter().position(|m| m.to_lowercase().starts_with(w))).flatten().map(|i| i as u32 + 1)
}

/// "14.00", "14:00" or a bare hour "9" as (hour, minute).
fn clock(w: &str) -> Option<(u32, u32)> {
    let digits = |s: &str| !s.is_empty() && s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit());
    let (h, m) = w.split_once(['.', ':']).unwrap_or((w, "00"));
    (digits(h) && m.len() == 2 && digits(m)).then(|| (h.parse().unwrap_or(99), m.parse().unwrap_or(99))).filter(|(h, m)| *h < 24 && *m < 60)
}

/// The 24-hour hour of "9 pagi", "12 siang", "3 sore", "8 malam" (1..=12 only).
fn part_of_day(h: u32, w: &str) -> Option<u32> {
    if !(1..=12).contains(&h) {
        return None;
    }
    match w {
        "pagi" => Some(h % 12),
        "siang" => Some(if h < 11 { h + 12 } else { h }),
        "sore" => Some(if h < 12 { h + 12 } else { h }),
        // "jam 1 malam" is past midnight; "12 malam" is midnight itself.
        "malam" => Some(match h {
            1..=4 => h,
            12 => 0,
            _ => h + 12,
        }),
        _ => None,
    }
}

/// The day count of day `d` (of month `m`, or of this month) on or after `today`: this month or
/// year when still ahead, else the next; None when that date does not exist.
fn date_on(d: u32, m: Option<u32>, (ty, tm, td): (i32, u32, u32)) -> Option<i64> {
    let (y, m) = match m {
        Some(m) if (m, d) >= (tm, td) => (ty, m),
        Some(m) => (ty + 1, m),
        None if d >= td && d <= calendar::days_in_month(ty, tm) => (ty, tm),
        None if tm == 12 => (ty + 1, 1),
        None => (ty, tm + 1),
    };
    (d <= calendar::days_in_month(y, m)).then(|| from_local((y, m, d, 0, 0), 0).div_euclid(86_400))
}

/// The deadline after `due` for a to-do that repeats, the first one past `now` (ticked days late,
/// the missed ones are skipped), at the same local time. Monthly keeps the day of the month, or
/// a short month's last day. None when it does not repeat.
pub fn next_due(due: i64, repeat: Repeat, now: i64, offset: i64) -> Option<i64> {
    let (y, m, d, hh, mm) = local_parts(due, offset);
    let mut day = local_day(due, offset);
    for k in 1.. {
        let next = match repeat {
            Repeat::None => return None,
            Repeat::Daily => day + 1,
            Repeat::Weekly => day + 7,
            // Day 0 (1970-01-01) was a Thursday: 1 is a Friday, 2 a Saturday.
            Repeat::Weekdays => day + match day.rem_euclid(7) { 1 => 3, 2 => 2, _ => 1 },
            Repeat::Monthly => {
                let months = i64::from(m) - 1 + k;
                let (ny, nm) = (y + months.div_euclid(12) as i32, months.rem_euclid(12) as u32 + 1);
                from_local((ny, nm, d.min(calendar::days_in_month(ny, nm)), 0, 0), 0).div_euclid(86_400)
            }
        };
        let (ny, nm, nd) = civil(next);
        let t = from_local((ny, nm, nd, hh, mm), offset);
        if t > now {
            return Some(t);
        }
        day = next;
    }
    None
}

pub fn remind_at(due: i64, r: &Reminder) -> i64 {
    r.snoozed_until.unwrap_or(due - r.offset_min * 60)
}

/// Unfired reminders of live, undone tasks with a deadline, with the time they go off.
fn armed(b: &Board) -> impl Iterator<Item = (i64, &Reminder)> {
    b.reminders.iter().filter(|r| r.fired_at.is_none()).filter_map(|r| {
        let t = b.tasks.iter().find(|t| t.id == r.task)?;
        let due = t.due.filter(|_| t.deleted_at.is_none() && t.done_at.is_none())?;
        Some((remind_at(due, r), r))
    })
}

/// Reminders whose time has come: those on time (within `ON_TIME_SECS`) always fire; of the late
/// ones (KipShell was off or asleep) the latest `MAX_CATCH_UP` of the last day fire, the rest are
/// missed (marked fired without a toast).
pub fn due_reminders(b: &Board, now: i64) -> Due {
    let mut ready: Vec<(i64, &Reminder)> = armed(b).filter(|(at, _)| *at <= now).collect();
    ready.sort_by_key(|(at, _)| Reverse(*at));
    let mut due = Due { fire: Vec::new(), missed: Vec::new() };
    let mut late = 0;
    for (at, r) in ready {
        if now - at < ON_TIME_SECS {
            due.fire.push(r.id.clone());
        } else if now - at < MISSED_WINDOW_SECS && late < MAX_CATCH_UP {
            late += 1;
            due.fire.push(r.id.clone());
        } else {
            due.missed.push(r.id.clone());
        }
    }
    due
}

/// The reminder toast's second line for a task due at `due` whose reminder was set for `at`:
/// "Terlewat" only when it shows late and the deadline itself has already passed.
pub fn remind_line(due: i64, at: i64, now: i64, offset: i64) -> String {
    let when = due_text(due, now, offset);
    if now - at > MISSED_LATE_SECS && due <= now { format!("Terlewat · {when}") } else { format!("Tenggat {when}") }
}

pub fn next_wake(b: &Board, now: i64) -> Option<i64> {
    armed(b).map(|(at, _)| at).filter(|at| *at > now).min()
}

/// After a task's deadline moves: reminders whose new time is still ahead go off again; those
/// whose time has already passed count as fired, so setting a deadline never shows a late toast.
pub fn rearm(rs: &mut [Reminder], new_due: i64, now: i64) {
    for r in rs.iter_mut() {
        if new_due - r.offset_min * 60 > now {
            r.fired_at = None;
        } else {
            r.fired_at = r.fired_at.or(Some(now));
        }
        r.snoozed_until = None;
    }
}

pub fn expired(deleted_at: i64, now: i64) -> bool {
    now - deleted_at >= PURGE_SECS
}

/// (year, month, day) of a day count since 1970-01-01 (Howard Hinnant's civil_from_days).
fn civil(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((yoe + era * 400 + i64::from(month <= 2)) as i32, month, day)
}

/// Local (year, month, day, hour, minute) of `t`, for the date and time pickers.
pub fn local_parts(t: i64, offset: i64) -> (i32, u32, u32, u32, u32) {
    let (y, m, d) = civil(local_day(t, offset));
    let secs = (t + offset).rem_euclid(86_400);
    (y, m, d, (secs / 3600) as u32, (secs % 3600 / 60) as u32)
}

/// The unix time of a local (year, month, day, hour, minute).
pub fn from_local((y, m, d, h, min): (i32, u32, u32, u32, u32), offset: i64) -> i64 {
    // Days from civil (Howard Hinnant), the inverse of `civil`.
    let y = i64::from(y) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    days * 86_400 + i64::from(h) * 3600 + i64::from(min) * 60 - offset
}

/// A deadline in a row: "14.00" today, "Besok 09.30", else "Kam 3 Des 14.00".
pub fn due_text(due: i64, now: i64, offset: i64) -> String {
    let secs = (due + offset).rem_euclid(86_400);
    let time = format!("{:02}.{:02}", secs / 3600, secs % 3600 / 60);
    let (day, today) = (local_day(due, offset), local_day(now, offset));
    if day == today {
        return time;
    }
    if day == today + 1 {
        return format!("Besok {time}");
    }
    let (y, m, d) = civil(day);
    let weekday = &calendar::DAYS[calendar::weekday(y, m, d) as usize][..3];
    format!("{weekday} {d} {} {time}", &calendar::MONTHS[m as usize - 1][..3])
}

/// A deadline in a narrow row: "14.00" today, "Besok 14.00", "Sen 09.00" this week, else the
/// date alone ("5 Des", "8 Jan 2027" in another year).
pub fn short_due(due: i64, now: i64, offset: i64) -> String {
    let (day, today) = (local_day(due, offset), local_day(now, offset));
    let (y, m, d) = civil(day);
    let month = &calendar::MONTHS[m as usize - 1][..3];
    match day - today {
        0 | 1 => due_text(due, now, offset),
        2..=6 => {
            let full = due_text(due, now, offset);
            format!("{} {}", &calendar::DAYS[calendar::weekday(y, m, d) as usize][..3], &full[full.len() - 5..])
        }
        _ if y != civil(today).0 => format!("{d} {month} {y}"),
        _ => format!("{d} {month}"),
    }
}

/// The shape `tray_pins::guid_string` writes ("{8-4-4-4-12}" hex, either case). Ids reach file
/// names and toast arguments, so anything else is refused.
pub fn is_id(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 38
        && b[0] == b'{'
        && b[37] == b'}'
        && b[1..37].iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// What a toast click asks for (`kipshell:<verb>/<id>`, from Windows' protocol launch).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Link {
    /// Show this task.
    Open(Id),
    /// Mark this task done.
    Done(Id),
    /// Snooze this reminder.
    Snooze(Id),
}

/// Reads a toast link; None for anything else. Windows may percent-encode the braces or add a
/// trailing slash, so both are undone before the id check.
pub fn parse_link(s: &str) -> Option<Link> {
    let (scheme, rest) = s.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("kipshell") {
        return None;
    }
    let (verb, id) = rest.split_once('/')?;
    let id = id.strip_suffix('/').unwrap_or(id).replace("%7B", "{").replace("%7b", "{").replace("%7D", "}").replace("%7d", "}");
    if !is_id(&id) {
        return None;
    }
    match verb {
        "open" => Some(Link::Open(id)),
        "done" => Some(Link::Done(id)),
        "snooze" => Some(Link::Snooze(id)),
        _ => None,
    }
}

/// Groups of a kind in sidebar order, children right under their parent, with their depth.
pub fn group_tree(b: &Board, kind: Kind) -> Vec<(usize, &Group)> {
    fn walk<'a>(all: &[&'a Group], parent: Option<&str>, depth: usize, out: &mut Vec<(usize, &'a Group)>) {
        // A group whose parent is gone sits at the top, so it never disappears from the sidebar.
        let orphan = |g: &Group| !all.iter().any(|p| Some(p.id.as_str()) == g.parent.as_deref());
        let mut level: Vec<&Group> = all
            .iter()
            .copied()
            .filter(|g| g.parent.as_deref() == parent || (parent.is_none() && orphan(g)))
            .collect();
        level.sort_by_key(|g| g.sort);
        for g in level {
            out.push((depth, g));
            walk(all, Some(&g.id), depth + 1, out);
        }
    }
    let all: Vec<&Group> = b.groups.iter().filter(|g| g.kind == kind).collect();
    let mut out = Vec::new();
    walk(&all, None, 0, &mut out);
    out
}

/// Whether the edited text needs saving.
pub fn differs(t: &Task, title: &str, description: &str) -> bool {
    t.title != title || t.description != description
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIB: i64 = 7 * 3600;
    /// 2026-11-29 10:00 WIB (a Sunday).
    const NOW: i64 = 1_795_921_200;
    const H: i64 = 3600;

    fn task(id: &str, due: Option<i64>) -> Task {
        Task {
            id: id.into(),
            group: "g".into(),
            parent: None,
            title: id.into(),
            description: String::new(),
            due,
            priority: Priority::None,
            done_at: None,
            created_at: 0,
            updated_at: 0,
            deleted_at: None,
            repeat: Repeat::None,
        }
    }

    fn note(id: &str, pinned: bool, updated_at: i64) -> Note {
        Note {
            id: id.into(),
            group: "n".into(),
            title: id.into(),
            body: String::new(),
            pinned,
            created_at: 0,
            updated_at,
            deleted_at: None,
        }
    }

    fn reminder(id: &str, task: &str, offset_min: i64) -> Reminder {
        Reminder { id: id.into(), task: task.into(), offset_min, fired_at: None, snoozed_until: None }
    }

    fn group(id: &str, kind: Kind, parent: Option<&str>, sort: i64) -> Group {
        Group { id: id.into(), kind, parent: parent.map(Into::into), name: id.into(), sort, builtin: false }
    }

    fn ids(ts: &[&Task]) -> Vec<String> {
        ts.iter().map(|t| t.id.clone()).collect()
    }

    /// The calendar's month: 29 November 2026 sits in cell 34, the 30th in 35, 1 December in 36.
    fn agenda_board() -> Board {
        Board {
            tasks: vec![
                Task { priority: Priority::Low, ..task("late_low", Some(NOW + 13 * H + 59 * 60)) },
                Task { priority: Priority::High, ..task("late_high", Some(NOW + 13 * H + 59 * 60)) },
                task("overdue", Some(NOW - H)),
                // 00:00 WIB on the 30th, still the 29th in UTC.
                task("monday", Some(NOW + 14 * H)),
                Task { done_at: Some(NOW), ..task("done", Some(NOW - 96 * H)) },
                Task { deleted_at: Some(NOW), ..task("gone", Some(NOW - 72 * H)) },
                Task { parent: Some("x".into()), ..task("sub", Some(NOW - 48 * H)) },
                task("december", Some(NOW + 38 * H)),
                task("undated", None),
            ],
            ..Board::default()
        }
    }

    #[test]
    fn next_up_picks_the_most_urgent_deadline() {
        let b = agenda_board();
        assert_eq!(next_up(&b, NOW, NEXT_HORIZON_SECS).map(|t| t.id.as_str()), Some("overdue"), "overdue beats upcoming; done, deleted and subtasks skipped");
        let b = Board { tasks: b.tasks.into_iter().filter(|t| t.id != "overdue").collect(), ..Board::default() };
        assert_eq!(next_up(&b, NOW, 13 * H).map(|t| t.id.as_str()), None, "nothing within the horizon");
        assert_eq!(next_up(&b, NOW, 14 * H).map(|t| t.id.as_str()), Some("late_high"), "same deadline: higher priority first");
        let tie = Board { tasks: vec![Task { created_at: 5, ..task("b", Some(NOW + H)) }, Task { created_at: 1, ..task("a", Some(NOW + H)) }], ..Board::default() };
        assert_eq!(next_up(&tie, NOW, NEXT_HORIZON_SECS).map(|t| t.id.as_str()), Some("a"), "then the older one");
    }

    #[test]
    fn due_days_mark_the_calendar_grid() {
        let days = due_days(&agenda_board(), 2026, 11, NOW, WIB);
        assert_eq!(days[34], Some(true), "an overdue one wins the day");
        assert_eq!(days[35], Some(false), "local midnight starts the 30th");
        assert_eq!(days.iter().filter(|d| d.is_some()).count(), 2, "done, deleted, subtasks and other months stay blank");
        let utc = due_days(&agenda_board(), 2026, 11, NOW, 0);
        assert_eq!((utc[34], utc[35]), (Some(true), Some(false)), "in UTC 1 December 00:00 WIB is still the 30th");
        assert_eq!(due_days(&agenda_board(), 2026, 12, NOW, WIB)[0], None, "December's grid starts on 30 November, outside the month");
        assert_eq!(due_days(&agenda_board(), 2026, 12, NOW, WIB)[1], Some(false));
    }

    #[test]
    fn on_day_lists_a_day_by_due_then_priority() {
        let b = agenda_board();
        assert_eq!(ids(&on_day(&b, 2026, 11, 29, WIB)), ["overdue", "late_high", "late_low"]);
        assert_eq!(ids(&on_day(&b, 2026, 11, 30, WIB)), ["monday"]);
        assert_eq!(ids(&on_day(&b, 2026, 11, 29, 0)), ["overdue", "late_high", "late_low", "monday"], "the day follows the offset");
        assert!(on_day(&b, 2026, 11, 25, WIB).is_empty(), "done ones leave the agenda");
        assert!(on_day(&b, 2026, 11, 26, WIB).is_empty(), "deleted too");
        assert!(on_day(&b, 2026, 11, 27, WIB).is_empty(), "and subtasks");
    }

    #[test]
    fn buckets_follow_local_day() {
        assert_eq!(bucket(&task("a", Some(NOW - H)), NOW, WIB), Bucket::Overdue);
        assert_eq!(bucket(&task("a", Some(NOW + 13 * H + 59 * 60)), NOW, WIB), Bucket::Today);
        assert_eq!(bucket(&task("a", Some(NOW + 14 * H)), NOW, WIB), Bucket::Upcoming);
        assert_eq!(bucket(&task("a", None), NOW, WIB), Bucket::Undated);
        let done = Task { done_at: Some(NOW), ..task("a", Some(NOW - H)) };
        assert_eq!(bucket(&done, NOW, WIB), Bucket::Today);
    }

    #[test]
    fn tasks_sort_overdue_then_due_then_priority() {
        let b = Board {
            tasks: vec![
                Task { done_at: Some(NOW), ..task("done", Some(NOW - 2 * H)) },
                task("undated", None),
                Task { priority: Priority::Low, ..task("today_low", Some(NOW + H)) },
                Task { priority: Priority::High, ..task("overdue", Some(NOW - H)) },
                Task { priority: Priority::High, ..task("today_high", Some(NOW + H)) },
            ],
            ..Board::default()
        };
        assert_eq!(ids(&tasks_in(&b, &View::All, NOW, WIB, "")), ["overdue", "today_high", "today_low", "undated", "done"]);
    }

    #[test]
    fn subtasks_and_deleted_stay_out_of_views_and_counts() {
        let b = Board {
            tasks: vec![
                Task { parent: Some("x".into()), ..task("sub", Some(NOW + H)) },
                Task { deleted_at: Some(NOW), ..task("gone", Some(NOW + H)) },
            ],
            ..Board::default()
        };
        assert!(tasks_in(&b, &View::Today, NOW, WIB, "").is_empty());
        assert_eq!(badge(&b, NOW, WIB), 0);
        assert_eq!(ids(&tasks_in(&b, &View::Deleted, NOW, WIB, "")), ["gone"]);
    }

    #[test]
    fn badge_counts_overdue_and_today_only() {
        let b = Board {
            tasks: vec![
                task("o", Some(NOW - H)),
                task("t", Some(NOW + H)),
                task("u", Some(NOW + 48 * H)),
                task("n", None),
            ],
            ..Board::default()
        };
        assert_eq!(badge(&b, NOW, WIB), 2);
        assert_eq!(count(&b, &View::All, NOW, WIB), 4);
    }

    #[test]
    fn notes_pinned_first_then_recent() {
        let mut gone = note("gone", true, 9);
        gone.deleted_at = Some(1);
        let b = Board { notes: vec![note("old", false, 1), note("pin", true, 0), note("new", false, 5), gone], ..Board::default() };
        let got: Vec<&str> = notes_in(&b, None, "").iter().map(|n| n.id.as_str()).collect();
        assert_eq!(got, ["pin", "new", "old"]);
        assert!(notes_in(&b, Some("other"), "").is_empty());
    }

    #[test]
    fn search_needs_every_word_case_insensitive() {
        assert!(matches("laporan KANTOR", "Kirim laporan", "untuk kantor pusat"));
        assert!(!matches("laporan rumah", "Kirim laporan", "untuk kantor pusat"));
        assert!(matches("  ", "x", ""));
    }

    #[test]
    fn popup_rows_order_and_limit() {
        let mut tasks = Vec::new();
        for i in 0..3 {
            tasks.push(task(&format!("o{i}"), Some(NOW - H - i)));
        }
        for i in 0..4 {
            tasks.push(task(&format!("t{i}"), Some(NOW + H + i)));
        }
        for i in 0..5 {
            tasks.push(Task { created_at: i, ..task(&format!("n{i}"), None) });
        }
        let b = Board { tasks, ..Board::default() };
        let rows = popup_rows(&b, NOW, WIB);
        assert_eq!(rows.len(), POPUP_ROWS);
        assert_eq!(popup_count(&b, NOW, WIB), 12, "the count is not cut at the limit");
        let kinds: Vec<Bucket> = rows.iter().map(|r| r.0).collect();
        assert_eq!(kinds[..3], [Bucket::Overdue; 3]);
        assert_eq!(kinds[3..7], [Bucket::Today; 4]);
        assert_eq!((rows[7].0, rows[7].1.id.as_str()), (Bucket::Undated, "n4"));
    }

    #[test]
    fn quick_add_parses_hash_as_note() {
        assert!(matches!(parse_quick("  beli kopi "), Quick::Task(s) if s == "beli kopi"));
        assert!(matches!(parse_quick("#ide baru"), Quick::Note(s) if s == "ide baru"));
        assert!(matches!(parse_quick("#"), Quick::Nothing));
        assert!(matches!(parse_quick("   "), Quick::Nothing));
        assert!(matches!(parse_quick(&"é".repeat(400)), Quick::Task(s) if s.chars().count() == TITLE_MAX));
    }

    fn reminder_board(n: usize, ago: i64) -> Board {
        let mut b = Board::default();
        for i in 0..n {
            let t = format!("t{i}");
            // Due `ago` minus i minutes before now, reminder at the deadline.
            b.tasks.push(task(&t, Some(NOW - ago - i as i64 * 60)));
            b.reminders.push(reminder(&format!("r{i}"), &t, 0));
        }
        b
    }

    #[test]
    fn due_reminders_fire_once_and_catch_up_three() {
        let mut b = reminder_board(5, 60);
        let due = due_reminders(&b, NOW);
        assert_eq!(due.fire, ["r0", "r1", "r2"]);
        assert_eq!(due.missed.len(), 2);
        b.tasks.push(task("old", Some(NOW - 48 * H)));
        b.reminders.push(reminder("rold", "old", 0));
        assert!(due_reminders(&b, NOW).missed.contains(&"rold".to_owned()));
    }

    #[test]
    fn reminders_due_now_all_fire() {
        let mut b = reminder_board(4, 0);
        b.tasks.iter_mut().for_each(|t| t.due = Some(NOW));
        let due = due_reminders(&b, NOW + 1);
        assert_eq!(due.fire.len(), 4);
        assert!(due.missed.is_empty());
    }

    #[test]
    fn fired_reminder_does_not_fire_again() {
        let mut b = reminder_board(1, 60);
        b.reminders[0].fired_at = Some(NOW - 30);
        let due = due_reminders(&b, NOW);
        assert!(due.fire.is_empty() && due.missed.is_empty());
    }

    #[test]
    fn done_task_does_not_remind() {
        let mut b = reminder_board(1, 60);
        b.tasks[0].done_at = Some(NOW - 100);
        let due = due_reminders(&b, NOW);
        assert!(due.fire.is_empty() && due.missed.is_empty());
        assert_eq!(next_wake(&b, NOW - 3 * H), None);
    }

    #[test]
    fn snooze_overrides_offset() {
        let r = Reminder { snoozed_until: Some(NOW + 600), ..reminder("r", "t", 15) };
        assert_eq!(remind_at(NOW, &r), NOW + 600);
        assert_eq!(remind_at(NOW, &reminder("r", "t", 15)), NOW - 900);
    }

    #[test]
    fn moving_due_later_rearms() {
        let mut rs = vec![Reminder { fired_at: Some(NOW - 10), snoozed_until: Some(NOW - 5), ..reminder("r", "t", 0) }];
        rearm(&mut rs, NOW - H, NOW);
        assert!(rs[0].fired_at.is_some(), "a time in the past stays fired");
        rearm(&mut rs, NOW + H, NOW);
        assert_eq!((rs[0].fired_at, rs[0].snoozed_until), (None, None));
    }

    #[test]
    fn rearm_into_the_past_never_toasts() {
        // A deadline moved to a time whose reminder already passed: marked fired, no catch-up toast.
        let mut rs = vec![reminder("r0", "t", 0), Reminder { snoozed_until: Some(NOW + 60), ..reminder("r15", "t", 15) }];
        rearm(&mut rs, NOW + 5 * 60, NOW);
        assert_eq!((rs[0].fired_at, rs[1].fired_at, rs[1].snoozed_until), (None, Some(NOW), None));
    }

    #[test]
    fn next_wake_is_earliest_future_reminder() {
        let mut b = Board::default();
        b.tasks.push(task("a", Some(NOW + 2 * H)));
        b.reminders.push(reminder("a0", "a", 0));
        b.reminders.push(reminder("a15", "a", 15));
        b.tasks.push(task("past", Some(NOW - H)));
        b.reminders.push(reminder("p", "past", 0));
        assert_eq!(next_wake(&b, NOW), Some(NOW + 2 * H - 900));
    }

    #[test]
    fn purge_after_thirty_days() {
        assert!(expired(NOW - PURGE_SECS, NOW));
        assert!(!expired(NOW - PURGE_SECS + 1, NOW));
    }

    #[test]
    fn remind_line_says_missed_when_more_than_five_minutes_late() {
        assert_eq!(remind_line(NOW + 4 * H, NOW - 60, NOW, WIB), "Tenggat 14.00");
        assert_eq!(remind_line(NOW + 4 * H, NOW - MISSED_LATE_SECS, NOW, WIB), "Tenggat 14.00");
        assert_eq!(remind_line(NOW - H, NOW - H - 15 * 60, NOW, WIB), "Terlewat · 09.00");
        // Late, but the deadline itself is still ahead: "Terlewat · Besok 14.00" would mislead.
        assert_eq!(remind_line(NOW + 28 * H, NOW - 2 * H, NOW, WIB), "Tenggat Besok 14.00");
    }

    #[test]
    fn due_text_is_short_and_local() {
        assert_eq!(due_text(NOW + 4 * H, NOW, WIB), "14.00");
        assert_eq!(due_text(NOW + 23 * H + 30 * 60, NOW, WIB), "Besok 09.30");
        // Thursday 2026-12-03 14:00 WIB.
        assert_eq!(due_text(NOW + 4 * 86_400 + 4 * H, NOW, WIB), "Kam 3 Des 14.00");
        assert_eq!(due_text(NOW - 86_400 - H, NOW, WIB), "Sab 28 Nov 09.00");
    }

    #[test]
    fn short_due_names_the_day_then_only_the_date() {
        assert_eq!(short_due(NOW + 4 * H, NOW, WIB), "14.00");
        assert_eq!(short_due(NOW + 28 * H, NOW, WIB), "Besok 14.00");
        // Monday 2026-11-30 is tomorrow; Thursday 2026-12-03 and Saturday 2026-12-05 are this week.
        assert_eq!(short_due(NOW + 4 * 86_400 - H, NOW, WIB), "Kam 09.00");
        assert_eq!(short_due(NOW + 6 * 86_400 - H, NOW, WIB), "Sab 09.00");
        // A week or more ahead, or already past: the date alone.
        assert_eq!(short_due(NOW + 7 * 86_400, NOW, WIB), "6 Des");
        assert_eq!(short_due(NOW - 86_400, NOW, WIB), "28 Nov");
        assert_eq!(short_due(NOW + 40 * 86_400, NOW, WIB), "8 Jan 2027");
    }

    /// `parse_task` at NOW (Sunday 10.00 WIB) with the 09.00 default: (title, due, priority).
    fn quick_add(s: &str) -> (String, Option<i64>, Priority) {
        let p = parse_task(s, NOW, WIB, 9 * 60);
        (p.title, p.due, p.priority)
    }

    const D: i64 = 86_400;

    #[test]
    fn quick_add_reads_day_time_and_priority() {
        assert_eq!(quick_add("beli susu besok 14.00 !tinggi"), ("beli susu".into(), Some(NOW + 28 * H), Priority::High));
        assert_eq!(quick_add("14:00 Besok beli susu"), ("beli susu".into(), Some(NOW + 28 * H), Priority::None), "any order, any case");
        assert_eq!(quick_add("rapat hari ini 15:30").1, Some(NOW + 5 * H + 30 * 60));
        assert_eq!(quick_add("lapor lusa").1, Some(NOW + 2 * D - H), "a day alone takes the default time");
        assert_eq!(quick_add("!sedang a").2, Priority::Medium);
        assert_eq!(quick_add("a !rendah").2, Priority::Low);
        assert_eq!([quick_add("a !1").2, quick_add("a !2").2, quick_add("a !3").2], [Priority::High, Priority::Medium, Priority::Low]);
    }

    #[test]
    fn quick_add_day_names_mean_the_next_such_day() {
        assert_eq!(quick_add("senin jam 9").1, Some(NOW + D - H));
        assert_eq!(quick_add("kamis").1, Some(NOW + 4 * D - H));
        // Today is Sunday: "minggu" is next week's.
        assert_eq!(quick_add("minggu 8 malam").1, Some(NOW + 7 * D + 10 * H));
        // "minggu depan" is "next week", not a day: left alone.
        assert_eq!(quick_add("rapat minggu depan"), ("rapat minggu depan".into(), None, Priority::None));
        // "minggu" is also "week": after a number or tiap/setiap/akhir it is no day.
        for s in ["selesai dalam 2 minggu", "olahraga tiap minggu", "cuci mobil setiap minggu", "libur akhir minggu", "3 minggu lagi"] {
            assert_eq!(quick_add(s), (s.into(), None, Priority::None), "{s}");
        }
    }

    #[test]
    fn quick_add_dates() {
        assert_eq!(quick_add("bayar tgl 30").1, Some(NOW + D - H));
        assert_eq!(quick_add("bayar tgl 5").1, Some(NOW + 6 * D - H), "a day gone this month is next month's");
        assert_eq!(quick_add("bayar tanggal 29").1, Some(NOW + H), "today's date past the default time: the next hour");
        assert_eq!(quick_add("ultah 5 des").1, Some(NOW + 6 * D - H));
        assert_eq!(quick_add("ultah 5 Desember 10.00").1, Some(NOW + 6 * D));
        assert_eq!(quick_add("libur 5 jan").1, Some(from_local((2027, 1, 5, 9, 0), WIB)), "a month gone this year is next year's");
        assert_eq!(quick_add("x tgl 31 feb"), ("x feb".into(), Some(from_local((2026, 12, 31, 9, 0), WIB)), Priority::None), "no 31 Nov: 31 Des; feb stays a word");
    }

    #[test]
    fn quick_add_times() {
        assert_eq!(quick_add("telepon 3 sore").1, Some(NOW + 5 * H));
        assert_eq!(quick_add("makan 12 siang").1, Some(NOW + 2 * H));
        assert_eq!(quick_add("olahraga 9 pagi").1, Some(NOW + 23 * H), "a time gone today is tomorrow's");
        assert_eq!(quick_add("nonton jam 9.30 malam").1, Some(NOW + 11 * H + 30 * 60));
        assert_eq!(quick_add("x jam 21").1, Some(NOW + 11 * H));
    }

    #[test]
    fn quick_add_leaves_unknown_words_in_the_title() {
        for s in ["jam tangan baru", "tgl merah", "5 apel", "!penting", "x 25:00", "x jam 25", "x 9.5", "beli 2 roti"] {
            assert_eq!(quick_add(s), (s.into(), None, Priority::None), "{s}");
        }
        // Only the first day and time count; a second stays a word.
        assert_eq!(quick_add("besok lusa").0, "lusa");
        // Nothing left: the typed text stays the title.
        assert_eq!(quick_add("besok 14.00"), ("besok 14.00".into(), Some(NOW + 28 * H), Priority::None));
    }

    #[test]
    fn quick_add_today_without_a_time_past_the_default_takes_the_next_hour() {
        assert_eq!(quick_add("x hari ini").1, Some(NOW + H));
        assert_eq!(parse_task("x hari ini", NOW, WIB, 17 * 60).due, Some(NOW + 7 * H));
    }

    #[test]
    fn quick_chip_shows_what_was_read() {
        assert_eq!(quick_chip(&parse_task("a besok 14.00 !1", NOW, WIB, 540), NOW, WIB).as_deref(), Some("Besok 14.00 · Prioritas tinggi"));
        assert_eq!(quick_chip(&parse_task("a !rendah", NOW, WIB, 540), NOW, WIB).as_deref(), Some("Prioritas rendah"));
        assert_eq!(quick_chip(&parse_task("a", NOW, WIB, 540), NOW, WIB), None);
    }

    #[test]
    fn next_due_moves_a_repeating_deadline_forward() {
        let at = |y, m, d| from_local((y, m, d, 9, 0), WIB);
        assert_eq!(next_due(NOW + 4 * H, Repeat::Daily, NOW, WIB), Some(NOW + 28 * H));
        assert_eq!(next_due(NOW + 4 * H, Repeat::Weekly, NOW, WIB), Some(NOW + 7 * D + 4 * H));
        assert_eq!(next_due(at(2026, 12, 4), Repeat::Weekdays, NOW, WIB), Some(at(2026, 12, 7)), "Friday to Monday");
        assert_eq!(next_due(NOW + H, Repeat::Weekdays, NOW, WIB), Some(at(2026, 11, 30) + 2 * H), "Sunday to Monday");
        assert_eq!(next_due(at(2026, 12, 29), Repeat::Monthly, NOW, WIB), Some(at(2027, 1, 29)));
        assert_eq!(next_due(at(2027, 1, 31), Repeat::Monthly, NOW, WIB), Some(at(2027, 2, 28)), "a short month takes its last day");
        assert_eq!(next_due(NOW + H, Repeat::None, NOW, WIB), None);
        // Ticked days late: the next one still ahead, not a string of overdue copies.
        assert_eq!(next_due(NOW - 3 * D - H, Repeat::Daily, NOW, WIB), Some(NOW + D - H));
        assert_eq!(next_due(at(2026, 9, 30), Repeat::Monthly, NOW, WIB), Some(at(2026, 11, 30)));
    }

    #[test]
    fn ids_are_uuid_shaped_only() {
        let g = crate::tray_pins::guid_string(&[0xDC, 0xE2, 0x82, 0xBA, 0x05, 0xF4, 0xAD, 0x47, 0xB0, 0x32, 0xCF, 0x0F, 0xAA, 0x0E, 0x39, 0x33]);
        assert!(is_id(&g));
        assert!(is_id(&g.to_lowercase()));
        assert!(!is_id("BA82E2DC-F405-47AD-B032-CF0FAA0E3933"));
        assert!(!is_id("{BA82E2DC-F405-47AD-B032-CF0FAA0E393G}"));
        assert!(!is_id("{BA82E2DCF-405-47AD-B032-CF0FAA0E3933}"));
        assert!(!is_id(""));
        assert!(!is_id("../data.db"));
    }

    #[test]
    fn group_tree_orders_children_under_parents() {
        let b = Board {
            groups: vec![
                group("child_b", Kind::Note, Some("ide"), 2),
                group("ide", Kind::Note, None, 1),
                group("catatan", Kind::Note, None, 0),
                group("child_a", Kind::Note, Some("ide"), 1),
                group("grand", Kind::Note, Some("child_a"), 0),
                group("tugas", Kind::Task, None, 0),
                group("lost", Kind::Note, Some("gone"), 5),
            ],
            ..Board::default()
        };
        let got: Vec<(usize, &str)> = group_tree(&b, Kind::Note).iter().map(|(d, g)| (*d, g.id.as_str())).collect();
        assert_eq!(got, [(0, "catatan"), (0, "ide"), (1, "child_a"), (2, "grand"), (1, "child_b"), (0, "lost")]);
        assert_eq!(group_tree(&b, Kind::Task).len(), 1);
    }

    #[test]
    fn differs_only_on_real_change() {
        let t = Task { description: "isi".into(), ..task("Judul", None) };
        assert!(!differs(&t, "Judul", "isi"));
        assert!(differs(&t, "Judul!", "isi"));
        assert!(differs(&t, "Judul", "isi baru"));
    }

    #[test]
    fn links_parse_and_reject_garbage() {
        let id = "{BA82E2DC-F405-47AD-B032-CF0FAA0E3933}";
        assert_eq!(parse_link(&format!("kipshell:open/{id}")), Some(Link::Open(id.into())));
        assert_eq!(parse_link(&format!("kipshell:done/{id}")), Some(Link::Done(id.into())));
        assert_eq!(parse_link(&format!("KipShell:snooze/{id}/")), Some(Link::Snooze(id.into())));
        assert_eq!(parse_link("kipshell:done/%7BBA82E2DC-F405-47AD-B032-CF0FAA0E3933%7d"), Some(Link::Done(id.into())));
        assert_eq!(parse_link(&format!("kipshell:delete/{id}")), None);
        assert_eq!(parse_link(&format!("other:done/{id}")), None);
        assert_eq!(parse_link("kipshell:open/../data.db"), None);
        assert_eq!(parse_link("kipshell:open/"), None);
        assert_eq!(parse_link(""), None);
    }

    #[test]
    fn local_parts_round_trip() {
        // 2026-11-29 10:00 WIB.
        assert_eq!(local_parts(NOW, WIB), (2026, 11, 29, 10, 0));
        assert_eq!(from_local((2026, 11, 29, 10, 0), WIB), NOW);
        assert_eq!(from_local((2024, 2, 29, 23, 59), WIB), from_local((2024, 3, 1, 0, 0), WIB) - 60);
        let t = from_local((1999, 12, 31, 7, 5), -5 * H);
        assert_eq!(local_parts(t, -5 * H), (1999, 12, 31, 7, 5));
    }
}
