//! The Notes & To-do window (spec "Jendela"): a normal resizable window whose title bar is drawn
//! (macOS traffic lights, `island_core::chrome`); the sidebar, list and detail are drawn with Direct2D, text is typed into native EDITs and date/time
//! pickers. The window only reads `Board` snapshots and sends `Command::Todo` edits. Typing is
//! saved 0.5 s after it stops, and at once on item switch, close and exit. Text is never logged.

mod controls;

use crate::canvas::{Canvas, Face, Font};
use crate::popover::ui::{ACCENT, CHECK, WHITE};
use crate::store::{CATATAN, TUGAS};
use crate::system::Command;
use controls::{FIELD, TEXT};
use island_core::bar::Rgb;
use island_core::chrome::{self, Light, LIGHTS};
use island_core::control_layout::Rect;
use island_core::todo::{self, Board, Bucket, Edit, Id, Kind, Note, Priority, Repeat, Task, View, OFFSET_CHOICES, TITLE_MAX};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, DeleteObject, EndPaint, InvalidateRect, MonitorFromRect, ScreenToClient, SetBkColor, SetTextColor, HDC, HFONT, MONITOR_DEFAULTTONULL, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{NMHDR, DTN_DATETIMECHANGE};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DELETE, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, GetClientRect, GetCursorPos, GetWindowPlacement, GetWindowRect, IsIconic, IsZoomed, KillTimer,
    PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer, SetWindowPlacement, SetWindowPos, ShowWindow, TrackPopupMenu, CS_HREDRAW, CS_VREDRAW, EN_CHANGE,
    EN_KILLFOCUS, MF_CHECKED, MF_SEPARATOR, MF_STRING, MINMAXINFO, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOWNA, SW_SHOWNORMAL, TPM_RETURNCMD,
    WA_INACTIVE, WINDOWPLACEMENT, WM_ACTIVATE, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCALCSIZE, WM_NCHITTEST, WM_NOTIFY, WM_PAINT, WM_RBUTTONUP, WM_SIZE, WM_TIMER, WNDCLASSW, WS_CLIPCHILDREN,
    WS_OVERLAPPEDWINDOW, HTCAPTION, HTCLIENT, HTTOP,
};

const CLASS: PCWSTR = w!("KipShellNotes");
const SIDEBAR: f32 = 220.0;
const LIST: f32 = 300.0;
const DEFAULT_SIZE: (f32, f32) = (980.0, 640.0);
const MIN_SIZE: (f32, f32) = (760.0, 480.0);
const KEY: &str = "notes.window";
const SAVE_TIMER: usize = 1;
const SAVE_MS: u32 = 500;
const WM_MOUSELEAVE: u32 = 0x02A3;
const PAD: f32 = 24.0;
const HEADER: f32 = 56.0;
/// The sidebar starts below the traffic lights.
const CHROME: f32 = 40.0;
const SIDE_TOP: f32 = 56.0 + CHROME;
const SIDE_ROW: f32 = 30.0;
const TASK_ROW: f32 = 52.0;
const NOTE_ROW: f32 = 56.0;
const TOGGLE_ROW: f32 = 36.0;
const LABEL: f32 = 84.0;
const CHIP_H: f32 = 26.0;
const SUB_ROW: f32 = 30.0;
const RING: f32 = 8.0;

const SIDE_BG: Rgb = Rgb(25, 25, 28);
const LIST_BG: Rgb = Rgb(29, 29, 32);
const RED: Rgb = Rgb(255, 99, 99);
const ORANGE: Rgb = Rgb(255, 159, 10);
const BLUE: Rgb = Rgb(100, 170, 255);

const ROW_FONT: Font = Font::Sized(Face::Text, false, 135);
const ROW_BOLD: Font = Font::Sized(Face::Text, true, 135);
const SMALL: Font = Font::Sized(Face::Text, false, 115);
const HEADING: Font = Font::Sized(Face::Text, true, 105);
const BIG: Font = Font::Sized(Face::Display, true, 200);
const ICON: Font = Font::Sized(Face::Icons, false, 140);
const ICON_SMALL: Font = Font::Sized(Face::Icons, false, 100);

// Control ids.
const SEARCH: u16 = 10;
const TITLE: u16 = 11;
const BODY: u16 = 12;
const DATE: u16 = 13;
const TIME: u16 = 14;
const SUB: u16 = 15;
const NAME: u16 = 16;

const REPEATS: [(Repeat, &str); 5] =
    [(Repeat::None, "Tidak"), (Repeat::Daily, "Harian"), (Repeat::Weekly, "Mingguan"), (Repeat::Monthly, "Bulanan"), (Repeat::Weekdays, "Hari kerja")];
const PRIORITIES: [(Priority, &str); 4] = [(Priority::None, "Tidak ada"), (Priority::Low, "Rendah"), (Priority::Medium, "Sedang"), (Priority::High, "Tinggi")];

fn offset_label(min: i64) -> &'static str {
    match min {
        0 => "Saat tenggat",
        5 => "5 menit",
        15 => "15 menit",
        30 => "30 menit",
        60 => "1 jam",
        _ => "1 hari",
    }
}

/// A sidebar view.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Side {
    Tasks(View),
    Notes(Option<Id>),
    Deleted,
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum Item {
    Task(Id),
    Note(Id),
}

/// A clickable part of the window.
#[derive(Clone, PartialEq, Debug)]
enum Spot {
    Side(Side),
    NewGroup,
    Row(usize),
    Check(usize),
    ShowDone,
    Add,
    Done,
    Delete,
    Restore,
    Priority(Priority),
    Group,
    Remind(i64),
    Repeat(Repeat),
    Pin,
    SubCheck(usize),
    SubDelete(usize),
    Light(Light),
}

/// The selected item's choices, kept apart from the board: a snapshot that is behind must not
/// undo a choice made since (the text lives in the EDITs).
#[derive(Clone)]
struct Draft {
    item: Item,
    due: Option<i64>,
    priority: Priority,
    group: Id,
    pinned: bool,
}

enum Naming {
    New { kind: Kind, parent: Option<Id> },
    Rename(Id),
}

struct Win {
    hwnd: HWND,
    canvas: Canvas,
    scale: f32,
    board: Arc<Board>,
    side: Side,
    draft: Option<Draft>,
    /// The selected item was just added and is not in the board yet.
    pending: bool,
    query: String,
    show_done: bool,
    /// Sidebar, list and detail scroll, DIP.
    scroll: [f32; 3],
    spots: Vec<(Spot, Rect)>,
    hover: Option<Spot>,
    tracking: bool,
    /// The list rows drawn last, for `Spot::Row` and `Spot::Check`.
    rows: Vec<Item>,
    naming: Option<(Naming, Rect)>,
    dirty: bool,
    /// The window is the foreground one (the lights are grey otherwise).
    active: bool,
}

/// The child controls and their fonts (plain handles, copied out so no borrow is held while they are messaged).
#[derive(Clone, Copy)]
struct Ctl {
    search: HWND,
    title: HWND,
    body: HWND,
    date: HWND,
    time: HWND,
    sub: HWND,
    name: HWND,
    fonts: [HFONT; 3],
}

impl Ctl {
    fn all(&self) -> [HWND; 7] {
        [self.search, self.title, self.body, self.date, self.time, self.sub, self.name]
    }
}

thread_local! {
    static WIN: RefCell<Option<Win>> = const { RefCell::new(None) };
    static CTL: Cell<Option<Ctl>> = const { Cell::new(None) };
    /// The newest board, kept while the window is closed so it opens with data.
    static BOARD: RefCell<Arc<Board>> = RefCell::new(Arc::default());
    /// A board has come from the store; until then nothing can be saved, so nothing can be made.
    static LOADED: Cell<bool> = const { Cell::new(false) };
    /// `data.db` cannot be opened yet; the store keeps trying.
    static STORE_ERROR: Cell<bool> = const { Cell::new(false) };
    /// Set while we change a control's text ourselves (its EN_CHANGE is not typing).
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

fn with<T>(f: impl FnOnce(&mut Win) -> T) -> Option<T> {
    WIN.with(|w| w.try_borrow_mut().ok()?.as_mut().map(f))
}

fn ctl() -> Option<Ctl> {
    CTL.with(Cell::get)
}

fn quiet(f: impl FnOnce()) {
    QUIET.with(|q| q.set(true));
    f();
    QUIET.with(|q| q.set(false));
}

fn send(e: Edit) {
    crate::bar_window::send_command(Command::Todo(e));
}

fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn px(s: f32, r: Rect) -> Rect {
    (r.0 * s, r.1 * s, r.2 * s, r.3 * s)
}

fn inside(p: (f32, f32), r: Rect) -> bool {
    p.0 >= r.0 && p.0 < r.2 && p.1 >= r.1 && p.1 < r.3
}

fn settings_file() -> std::path::PathBuf {
    island_core::settings::Settings::file(&island_core::paths::data_dir())
}

// ---- What the window shows (pure) ----

enum SideLine {
    Heading(&'static str),
    Entry { side: Side, label: String, glyph: &'static str, depth: usize, count: usize },
}

fn sidebar(b: &Board, now: i64, offset: i64) -> Vec<SideLine> {
    let mut out = vec![SideLine::Heading("TO-DO")];
    let views = [(View::Today, "Hari ini", "\u{E8BF}"), (View::Overdue, "Terlambat", "\u{E823}"), (View::Upcoming, "Akan datang", "\u{E787}"), (View::All, "Semua", "\u{E8FD}")];
    for (view, label, glyph) in views {
        let count = todo::count(b, &view, now, offset);
        out.push(SideLine::Entry { side: Side::Tasks(view), label: label.into(), glyph, depth: 0, count });
    }
    for (depth, g) in todo::group_tree(b, Kind::Task) {
        let view = View::Group(g.id.clone());
        let count = todo::count(b, &view, now, offset);
        out.push(SideLine::Entry { side: Side::Tasks(view), label: g.name.clone(), glyph: "\u{E8B7}", depth, count });
    }
    out.push(SideLine::Heading("NOTES"));
    out.push(SideLine::Entry { side: Side::Notes(None), label: "Semua".into(), glyph: "\u{E70B}", depth: 0, count: 0 });
    for (depth, g) in todo::group_tree(b, Kind::Note) {
        out.push(SideLine::Entry { side: Side::Notes(Some(g.id.clone())), label: g.name.clone(), glyph: "\u{E8B7}", depth, count: 0 });
    }
    if b.tasks.iter().any(|t| t.parent.is_none() && t.deleted_at.is_some()) || b.notes.iter().any(|n| n.deleted_at.is_some()) {
        out.push(SideLine::Entry { side: Side::Deleted, label: "Baru dihapus".into(), glyph: "\u{E74D}", depth: 0, count: 0 });
    }
    out
}

enum Line<'a> {
    Task(&'a Task),
    Note(&'a Note),
    /// "Tampilkan selesai (n)", or "Sembunyikan selesai" when shown.
    ShowDone(usize, bool),
}

fn group_name<'a>(b: &'a Board, id: &str) -> &'a str {
    b.groups.iter().find(|g| g.id == id).map_or("", |g| g.name.as_str())
}

/// The list's title and rows. A search looks through every live to-do and note.
fn list<'a>(b: &'a Board, side: &Side, query: &str, show_done: bool, now: i64, offset: i64) -> (String, Vec<Line<'a>>) {
    let searching = !query.trim().is_empty();
    if searching && *side != Side::Deleted {
        let mut rows: Vec<Line> = todo::tasks_in(b, &View::All, now, offset, query).into_iter().map(Line::Task).collect();
        rows.extend(todo::notes_in(b, None, query).into_iter().map(Line::Note));
        return ("Hasil pencarian".into(), rows);
    }
    match side {
        Side::Tasks(view) => {
            let title = match view {
                View::Today => "Hari ini".into(),
                View::Overdue => "Terlambat".into(),
                View::Upcoming => "Akan datang".into(),
                View::Group(id) => group_name(b, id).to_string(),
                _ => "Semua to-do".into(),
            };
            let tasks = todo::tasks_in(b, view, now, offset, query);
            let (done, undone): (Vec<&Task>, Vec<&Task>) = tasks.into_iter().partition(|t| t.done_at.is_some());
            let mut rows: Vec<Line> = undone.into_iter().map(Line::Task).collect();
            if !done.is_empty() {
                rows.push(Line::ShowDone(done.len(), show_done));
                if show_done {
                    rows.extend(done.into_iter().map(Line::Task));
                }
            }
            (title, rows)
        }
        Side::Notes(group) => {
            let title = group.as_deref().map_or("Semua catatan".to_string(), |g| group_name(b, g).to_string());
            (title, todo::notes_in(b, group.as_deref(), query).into_iter().map(Line::Note).collect())
        }
        Side::Deleted => {
            let mut rows: Vec<(i64, Line)> = todo::tasks_in(b, &View::Deleted, now, offset, query).into_iter().map(|t| (t.deleted_at.unwrap_or(0), Line::Task(t))).collect();
            rows.extend(b.notes.iter().filter(|n| n.deleted_at.is_some() && todo::matches(query, &n.title, &n.body)).map(|n| (n.deleted_at.unwrap_or(0), Line::Note(n))));
            rows.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
            ("Baru dihapus".into(), rows.into_iter().map(|(_, l)| l).collect())
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
enum Mode {
    #[default]
    Empty,
    Task,
    Note,
    Deleted,
}

/// Where the detail's parts go, DIP; `x0`..`right` is the detail column.
#[derive(Default)]
struct Detail {
    mode: Mode,
    check: Rect,
    title: Rect,
    delete: Rect,
    labels: Vec<(&'static str, Rect)>,
    date: Rect,
    time: Rect,
    prio: Vec<Rect>,
    group: Rect,
    remind: Vec<Rect>,
    repeat: Vec<Rect>,
    sub_head: f32,
    subs: Vec<Rect>,
    sub_add: Rect,
    body_head: f32,
    body: Rect,
    pin: Rect,
    restore: Rect,
    /// Where the content ends (with the scroll applied).
    bottom: f32,
}

fn chip_w(label: &str) -> f32 {
    20.0 + 6.8 * label.chars().count() as f32
}

/// Chips left to right from `x`, wrapping before `right`; returns them and the bottom.
fn chips<'a>(labels: impl IntoIterator<Item = &'a str>, x: f32, y: f32, right: f32) -> (Vec<Rect>, f32) {
    let (mut out, mut cx, mut cy) = (Vec::new(), x, y);
    for l in labels {
        let w = chip_w(l);
        if cx + w > right && cx > x {
            cx = x;
            cy += CHIP_H + 6.0;
        }
        out.push((cx, cy, cx + w, cy + CHIP_H));
        cx += w + 6.0;
    }
    (out, cy + CHIP_H)
}

fn mode(b: &Board, d: Option<&Draft>) -> Mode {
    let Some(d) = d else { return Mode::Empty };
    let deleted = match &d.item {
        Item::Task(id) => b.tasks.iter().find(|t| t.id == *id).map(|t| t.deleted_at.is_some()),
        Item::Note(id) => b.notes.iter().find(|n| n.id == *id).map(|n| n.deleted_at.is_some()),
    };
    match (&d.item, deleted) {
        (_, Some(true)) => Mode::Deleted,
        (Item::Task(_), _) => Mode::Task,
        (Item::Note(_), _) => Mode::Note,
    }
}

/// The list column's right edge: 300 DIP wide, narrower in a small window so the detail keeps room.
fn list_end(width: f32) -> f32 {
    SIDEBAR + (width - SIDEBAR - 400.0).clamp(240.0, LIST)
}

/// The detail laid out from `scroll` DIP down; a narrow column puts labels above their values.
fn detail(b: &Board, d: Option<&Draft>, width: f32, height: f32, scroll: f32) -> Detail {
    let (x0, right) = (list_end(width) + PAD, width - PAD);
    let top = -scroll;
    let mut out = Detail { mode: mode(b, d), ..Detail::default() };
    let Some(d) = d else { return out };
    out.delete = (right - 32.0, top + 20.0, right, top + 52.0);
    match out.mode {
        Mode::Empty => {}
        Mode::Deleted => {
            out.title = (x0, top + 18.0, right - 40.0, top + 54.0);
            out.restore = (x0, top + 96.0, x0 + 120.0, top + 128.0);
            out.bottom = top + 128.0;
        }
        Mode::Note => {
            out.title = (x0, top + 22.0, right - 44.0, top + 50.0);
            let pin = if d.pinned { "Disematkan" } else { "Sematkan" };
            let group = format!("Grup: {}", group_name(b, &d.group));
            let (c, bottom) = chips([pin, group.as_str()], x0, top + 66.0, right);
            out.pin = c[0];
            out.group = c[1];
            out.body = (x0, bottom + 18.0, right, (height - 20.0).max(bottom + 138.0));
            out.bottom = out.body.3;
        }
        Mode::Task => {
            out.check = (x0, top + 26.0, x0 + 20.0, top + 46.0);
            out.title = (x0 + 30.0, top + 22.0, right - 44.0, top + 50.0);
            let stacked = right - x0 < LABEL + 250.0;
            let (cx, drop) = if stacked { (x0, 22.0) } else { (x0 + LABEL, 0.0) };
            let label_h = if stacked { 18.0 } else { 28.0 };
            let mut y = top + 66.0;
            out.labels.push(("Tenggat", (x0, y, x0 + LABEL, y + label_h)));
            y += drop;
            let date_w = (right - cx - 80.0).min(170.0);
            out.date = (cx, y, cx + date_w, y + 28.0);
            out.time = (cx + date_w + 8.0, y, cx + date_w + 80.0, y + 28.0);
            y += 40.0;
            out.labels.push(("Prioritas", (x0, y, x0 + LABEL, y + label_h)));
            y += drop;
            let (c, bottom) = chips(PRIORITIES.iter().map(|(_, l)| *l), cx, y + 1.0, right);
            out.prio = c;
            y = bottom + 12.0;
            out.labels.push(("Grup", (x0, y, x0 + LABEL, y + label_h)));
            y += drop;
            let group = group_name(b, &d.group).to_string();
            out.group = chips([group.as_str()], cx, y + 1.0, right).0[0];
            y += 40.0;
            out.labels.push(("Pengingat", (x0, y, x0 + LABEL, y + label_h)));
            y += drop;
            let (c, bottom) = chips(OFFSET_CHOICES.iter().map(|m| offset_label(*m)), cx, y + 1.0, right);
            out.remind = c;
            y = bottom + 12.0;
            out.labels.push(("Ulangi", (x0, y, x0 + LABEL, y + label_h)));
            y += drop;
            let (c, bottom) = chips(REPEATS.iter().map(|(_, l)| *l), cx, y + 1.0, right);
            out.repeat = c;
            y = bottom + 18.0;
            out.sub_head = y;
            y += 26.0;
            let n = match &d.item {
                Item::Task(id) => todo::subtasks(b, id).len(),
                Item::Note(_) => 0,
            };
            for _ in 0..n {
                out.subs.push((x0, y, right, y + SUB_ROW));
                y += SUB_ROW;
            }
            out.sub_add = (x0, y, right, y + SUB_ROW);
            y += SUB_ROW + 14.0;
            out.body_head = y;
            // Never shorter than a few lines: a long task scrolls the detail instead.
            out.body = (x0, y + 26.0, right, (height - 20.0).max(y + 146.0));
            out.bottom = out.body.3;
        }
    }
    out
}

/// The window's detail, its scroll kept inside the content.
fn detail_of(w: &mut Win, width: f32, height: f32) -> Detail {
    let d = detail(&w.board, w.draft.as_ref(), width, height, w.scroll[2]);
    let max = (d.bottom + w.scroll[2] + 20.0 - height).max(0.0);
    if w.scroll[2] <= max {
        return d;
    }
    w.scroll[2] = max;
    detail(&w.board, w.draft.as_ref(), width, height, max)
}

/// The control rects in DIP (search, title, body, date, time, sub, name); None: hidden.
fn control_rects(w: &mut Win, width: f32, height: f32) -> [Option<Rect>; 7] {
    let d = detail_of(w, width, height);
    let mut r = [None; 7];
    r[0] = Some((40.0, 20.0 + CHROME, SIDEBAR - 18.0, 38.0 + CHROME));
    match d.mode {
        Mode::Task => {
            r[1] = Some(d.title);
            r[2] = Some(d.body);
            r[3] = Some(d.date);
            r[4] = Some(d.time);
            r[5] = Some((d.sub_add.0 + 28.0, d.sub_add.1 + 5.0, d.sub_add.2, d.sub_add.3 - 5.0));
        }
        Mode::Note => {
            r[1] = Some(d.title);
            r[2] = Some(d.body);
        }
        _ => {}
    }
    if let Some((_, nr)) = &w.naming {
        r[6] = Some((nr.0 + 10.0, nr.1 + 6.0, nr.2 - 10.0, nr.3 - 5.0));
    }
    r
}

// ---- Opening, closing ----

/// Opens the window, on `focus` (a task or note id) when given. Called on the UI thread with no borrow held.
pub fn open(focus: Option<String>) {
    let hwnd = match with(|w| w.hwnd) {
        Some(h) => {
            // SAFETY: brings our own window back and forward.
            unsafe {
                if IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                let _ = SetForegroundWindow(h);
            }
            h
        }
        None => match create() {
            Ok(h) => h,
            Err(_) => return,
        },
    };
    let _ = hwnd;
    if let Some(id) = focus {
        focus_on(&id);
    }
}

/// Opens the window on the notes ("Catatan"), as a click on that sidebar entry does: the bar's Notes item.
pub fn open_notes() {
    open(None);
    if let Some(hwnd) = with(|w| w.hwnd) {
        click(hwnd, Spot::Side(Side::Notes(None)));
    }
}

pub fn is_open() -> bool {
    WIN.with(|w| w.try_borrow().map_or(true, |w| w.is_some()))
}

/// Whether `data.db` is failing to open (each new snapshot's `store_error`).
pub fn store_error(failing: bool) {
    if STORE_ERROR.with(|e| e.replace(failing)) != failing {
        invalidate();
    }
}

/// The newest board from the store worker (each new snapshot's `board`).
pub fn snapshot(board: &Arc<Board>) {
    let same = BOARD.with(|b| Arc::ptr_eq(&b.borrow(), board));
    if same {
        return;
    }
    BOARD.with(|b| *b.borrow_mut() = board.clone());
    LOADED.with(|l| l.set(true));
    let gone = with(|w| {
        w.board = board.clone();
        let Some(d) = &mut w.draft else { return false };
        let here = match &d.item {
            Item::Task(id) => w.board.tasks.iter().any(|t| t.id == *id),
            Item::Note(id) => w.board.notes.iter().any(|n| n.id == *id),
        };
        if here {
            follow_group(d, &w.board);
            w.pending = false;
        }
        !here && !w.pending
    });
    match gone {
        // Purged, or never made: nothing to show. Typed text is never overwritten here.
        Some(true) => select(None),
        Some(false) => {
            place();
            invalidate();
        }
        None => {}
    }
}

/// The draft's group was deleted (its items moved to a builtin group): take the item's group from
/// the board, or the next save would put it back into the deleted one.
fn follow_group(d: &mut Draft, b: &Board) {
    if b.groups.iter().any(|g| g.id == d.group) {
        return;
    }
    let group = match &d.item {
        Item::Task(id) => b.tasks.iter().find(|t| t.id == *id).map(|t| &t.group),
        Item::Note(id) => b.notes.iter().find(|n| n.id == *id).map(|n| &n.group),
    };
    if let Some(g) = group {
        d.group = g.clone();
    }
}

/// Saves what is typed, keeping the window (the session is ending); nothing without one.
pub fn save_now() {
    leave();
}

/// Saves what is typed, then closes the window (before exit, like the other windows).
pub fn destroy() {
    leave();
    let Some(hwnd) = with(|w| {
        w.naming = None;
        w.hwnd
    }) else {
        return;
    };
    save_rect(hwnd);
    // SAFETY: destroys our own window (and its controls) on its own thread; no borrow held.
    let _ = unsafe { DestroyWindow(hwnd) };
    WIN.with(|w| w.borrow_mut().take());
    if let Some(c) = CTL.with(|c| c.take()) {
        for f in c.fonts {
            // SAFETY: the fonts were made for these controls, which are gone now.
            let _ = unsafe { DeleteObject(f) };
        }
    }
}

fn create() -> windows::core::Result<HWND> {
    controls::init();
    let canvas = Canvas::new()?;
    let (scale, _, screen) = crate::bar_window::metrics();
    let (w, h) = ((DEFAULT_SIZE.0 * scale) as i32, (DEFAULT_SIZE.1 * scale) as i32);
    let (x, y) = (screen.left + (screen.right - screen.left - w) / 2, screen.top + (screen.bottom - screen.top - h) / 2);
    // SAFETY: class registration and window creation on this thread with static strings.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(PCWSTR::null())?;
        let class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            hCursor: crate::scene::arrow_cursor(),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(Default::default(), CLASS, w!("Notes & To-do"), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, x, y, w, h, HWND::default(), None, instance, None)?
    };
    // SAFETY: a DWM attribute on our own window from a local: dark frame (border, system menu).
    unsafe {
        let dark: u32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(20), &dark as *const _ as *const _, 4);
    }
    // SAFETY: reads our own window's DPI.
    let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
    let c = Ctl {
        search: controls::edit(hwnd, SEARCH, false, 200, "Cari"),
        title: controls::edit(hwnd, TITLE, false, TITLE_MAX, "Judul"),
        body: controls::edit(hwnd, BODY, true, todo::BODY_MAX, "Tulis di sini…"),
        date: controls::picker(hwnd, DATE, false),
        time: controls::picker(hwnd, TIME, true),
        sub: controls::edit(hwnd, SUB, false, TITLE_MAX, "Tambah subtask…"),
        name: controls::edit(hwnd, NAME, false, 100, "Nama grup"),
        fonts: fonts(scale),
    };
    set_fonts(&c);
    CTL.with(|cell| cell.set(Some(c)));
    let board = BOARD.with(|b| b.borrow().clone());
    WIN.with(|cell| {
        *cell.borrow_mut() = Some(Win {
            hwnd,
            canvas,
            scale,
            board,
            side: Side::Tasks(View::Today),
            draft: None,
            pending: false,
            query: String::new(),
            show_done: crate::store::show_done(),
            scroll: [0.0; 3],
            spots: Vec::new(),
            hover: None,
            tracking: false,
            rows: Vec::new(),
            naming: None,
            dirty: false,
            active: true,
        })
    });
    restore_rect(hwnd);
    place();
    // SAFETY: brings our own new window forward.
    let _ = unsafe { SetForegroundWindow(hwnd) };
    Ok(hwnd)
}

fn fonts(scale: f32) -> [HFONT; 3] {
    [controls::font(20.0 * scale, true, true), controls::font(14.0 * scale, false, false), controls::font(13.0 * scale, false, false)]
}

fn set_fonts(c: &Ctl) {
    controls::set_font(c.title, c.fonts[0]);
    controls::set_font(c.body, c.fonts[1]);
    for h in [c.search, c.date, c.time, c.sub, c.name] {
        controls::set_font(h, c.fonts[2]);
    }
}

/// Puts the window where it was last closed (`notes.window` = [x, y, w, h], workspace px), when that is still on a screen.
fn restore_rect(hwnd: HWND) {
    let saved = island_core::settings::read_key::<[i32; 4]>(&settings_file(), KEY)
        .filter(|r| r[2] > 200 && r[3] > 200);
    let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: reads and sets our own window's placement through a local struct.
    unsafe {
        if let Some([x, y, w, h]) = saved {
            let r = RECT { left: x, top: y, right: x + w, bottom: y + h };
            if !MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_invalid() && GetWindowPlacement(hwnd, &mut wp).is_ok() {
                wp.rcNormalPosition = r;
                wp.showCmd = SW_SHOWNORMAL.0 as u32;
                let _ = SetWindowPlacement(hwnd, &wp);
                return;
            }
        }
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
    }
}

fn save_rect(hwnd: HWND) {
    let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: reads our own window's placement into a local.
    if unsafe { GetWindowPlacement(hwnd, &mut wp) }.is_err() {
        return;
    }
    let r = wp.rcNormalPosition;
    let _ = island_core::settings::write_key(&settings_file(), KEY, &[r.left, r.top, r.right - r.left, r.bottom - r.top]);
}

// ---- Keeping the controls in step ----

fn invalidate() {
    if let Some(h) = with(|w| w.hwnd) {
        // SAFETY: asks for a repaint of our own window.
        let _ = unsafe { InvalidateRect(h, None, false) };
    }
}

fn client_dip(w: &Win) -> (f32, f32) {
    let mut rc = RECT::default();
    // SAFETY: reads our own window's client rect into a local.
    let _ = unsafe { GetClientRect(w.hwnd, &mut rc) };
    (rc.right as f32 / w.scale, rc.bottom as f32 / w.scale)
}

/// Shows, moves or hides each control to match the layout.
fn place() {
    let Some(c) = ctl() else { return };
    let Some((rects, s)) = with(|w| {
        let (width, height) = client_dip(w);
        (control_rects(w, width, height), w.scale)
    }) else {
        return;
    };
    for (h, r) in c.all().into_iter().zip(rects) {
        // SAFETY: moves and shows or hides our own child controls; no borrow held.
        unsafe {
            match r {
                Some(r) => {
                    let (x, y) = ((r.0 * s).round() as i32, (r.1 * s).round() as i32);
                    let _ = SetWindowPos(h, None, x, y, (r.2 * s).round() as i32 - x, (r.3 * s).round() as i32 - y, SWP_NOZORDER | SWP_NOACTIVATE);
                    let _ = ShowWindow(h, SW_SHOWNA);
                }
                None => {
                    let _ = ShowWindow(h, SW_HIDE);
                }
            }
        }
    }
}

fn draft_of(b: &Board, item: Item) -> Option<Draft> {
    match &item {
        Item::Task(id) => {
            let t = b.tasks.iter().find(|t| t.id == *id)?;
            Some(Draft { due: t.due, priority: t.priority, group: t.group.clone(), pinned: false, item })
        }
        Item::Note(id) => {
            let n = b.notes.iter().find(|n| n.id == *id)?;
            Some(Draft { due: None, priority: Priority::None, group: n.group.clone(), pinned: n.pinned, item })
        }
    }
}

/// The selected item's saved title and body.
fn texts(b: &Board, d: &Draft) -> (String, String) {
    match &d.item {
        Item::Task(id) => b.tasks.iter().find(|t| t.id == *id).map(|t| (t.title.clone(), t.description.clone())),
        Item::Note(id) => b.notes.iter().find(|n| n.id == *id).map(|n| (n.title.clone(), n.body.clone())),
    }
    .unwrap_or_default()
}

/// Shows `draft` in the detail (saving the previous item first). `pending`: just added, not in the board yet.
fn show(draft: Option<Draft>, pending: bool) {
    leave();
    let Some(c) = ctl() else { return };
    let Some((title, body, due)) = with(|w| {
        let (title, body) = draft.as_ref().map(|d| texts(&w.board, d)).unwrap_or_default();
        let due = draft.as_ref().and_then(|d| d.due);
        w.draft = draft;
        w.scroll[2] = 0.0;
        w.pending = pending;
        w.dirty = false;
        (title, body, due)
    }) else {
        return;
    };
    quiet(|| {
        controls::set_text(c.title, &title, false);
        controls::set_text(c.body, &body, false);
        controls::set_text(c.sub, "", false);
    });
    set_pickers(&c, due);
    place();
    invalidate();
}

fn select(item: Option<Item>) {
    let draft = item.and_then(|i| with(|w| draft_of(&w.board, i)).flatten());
    show(draft, false);
}

fn set_pickers(c: &Ctl, due: Option<i64>) {
    let offset = crate::clock::local_offset();
    controls::set_time(c.date, due.map(|d| todo::local_parts(d, offset)));
    let (y, m, d, ..) = todo::local_parts(due.unwrap_or_else(now_secs), offset);
    let min = crate::store::due_min();
    let time = due.map_or((y, m, d, min / 60, min % 60), |t| todo::local_parts(t, offset));
    controls::set_time(c.time, Some(time));
    // SAFETY: enables or greys our own control.
    let _ = unsafe { EnableWindow(c.time, due.is_some()) };
}

/// Moving off the selected item: one left blank (no title, text or deadline) is removed, the
/// store drops it for good; anything else is saved.
fn leave() {
    let Some(c) = ctl() else { return };
    let blank = controls::text(c.title).trim().is_empty() && controls::text(c.body).trim().is_empty();
    let id = with(|w| {
        let d = w.draft.as_ref().filter(|d| blank && d.due.is_none())?;
        match &d.item {
            Item::Task(id) => (!w.board.tasks.iter().any(|t| t.parent.as_deref() == Some(id.as_str()))).then(|| id.clone()),
            Item::Note(id) => Some(id.clone()),
        }
    })
    .flatten();
    match id {
        Some(id) => {
            with(|w| {
                w.draft = None;
                w.dirty = false;
            });
            send(Edit::Delete { id });
        }
        None => flush(),
    }
}

/// Sends what changed in the selected item (typed text or a choice) to the store.
fn flush() {
    let Some(c) = ctl() else { return };
    if with(|w| w.draft.is_some()) != Some(true) {
        return;
    }
    let (title, body) = (controls::text(c.title), controls::text(c.body));
    let edit = with(|w| {
        if std::mem::take(&mut w.dirty) {
            // SAFETY: stops the save timer on our own window.
            let _ = unsafe { KillTimer(w.hwnd, SAVE_TIMER) };
        }
        let d = w.draft.as_ref()?;
        match &d.item {
            Item::Task(id) => {
                let t = w.board.tasks.iter().find(|t| t.id == *id);
                if t.is_some_and(|t| t.deleted_at.is_some()) {
                    return None;
                }
                let changed = t.map_or(w.pending, |t| todo::differs(t, &title, &body) || t.due != d.due || t.priority != d.priority || t.group != d.group);
                changed.then(|| Edit::UpdateTask { id: id.clone(), title, description: body, due: d.due, priority: d.priority, group: d.group.clone() })
            }
            Item::Note(id) => {
                let n = w.board.notes.iter().find(|n| n.id == *id);
                if n.is_some_and(|n| n.deleted_at.is_some()) {
                    return None;
                }
                let changed = n.map_or(w.pending, |n| n.title != title || n.body != body || n.pinned != d.pinned || n.group != d.group);
                changed.then(|| Edit::UpdateNote { id: id.clone(), title, body, pinned: d.pinned, group: d.group.clone() })
            }
        }
    })
    .flatten();
    if let Some(e) = edit {
        send(e);
    }
}

fn focus_on(id: &str) {
    let Some(item) = with(|w| {
        let b = w.board.clone();
        if let Some(t) = b.tasks.iter().find(|t| t.id == id) {
            // A subtask opens its parent.
            let id = t.parent.clone().unwrap_or_else(|| t.id.clone());
            w.side = if t.deleted_at.is_some() { Side::Deleted } else { Side::Tasks(View::All) };
            Some(Item::Task(id))
        } else if let Some(n) = b.notes.iter().find(|n| n.id == id) {
            w.side = if n.deleted_at.is_some() { Side::Deleted } else { Side::Notes(None) };
            // A search or scroll left from before must not hide the note's row.
            w.scroll[1] = 0.0;
            Some(Item::Note(n.id.clone()))
        } else {
            None
        }
    })
    .flatten() else {
        return;
    };
    if matches!(item, Item::Note(_)) {
        if let Some(c) = ctl() {
            if !controls::text(c.search).is_empty() {
                controls::set_text(c.search, "", false);
            }
        }
    }
    select(Some(item));
}

// ---- Drawing ----

fn render(w: &mut Win, hdc: HDC) {
    let mut rc = RECT::default();
    // SAFETY: reads our own window's client rect into a local.
    let _ = unsafe { GetClientRect(w.hwnd, &mut rc) };
    if rc.right <= 0 || rc.bottom <= 0 || w.canvas.begin(rc.right, rc.bottom, w.scale).is_err() {
        return;
    }
    let s = w.scale;
    let (width, height) = (rc.right as f32 / s, rc.bottom as f32 / s);
    w.spots.clear();
    w.canvas.fill(px(s, (0.0, 0.0, width, height)), FIELD, 1.0);
    let (now, offset) = (now_secs(), crate::clock::local_offset());
    draw_sidebar(w, height, now, offset);
    draw_list(w, width, height, now, offset);
    draw_detail(w, width, height, now);
    let _ = w.canvas.paint(hdc, rc.right, rc.bottom);
}

fn hover_fill(w: &mut Win, spot: &Spot, r: Rect, radius: f32) {
    if w.hover.as_ref() == Some(spot) {
        let s = w.scale;
        w.canvas.rounded(px(s, r), radius * s, WHITE, 0.06, None);
    }
}

fn draw_sidebar(w: &mut Win, height: f32, now: i64, offset: i64) {
    let s = w.scale;
    w.canvas.fill(px(s, (0.0, 0.0, SIDEBAR, height)), SIDE_BG, 1.0);
    draw_lights(w);
    w.canvas.rounded(px(s, (12.0, 14.0 + CHROME, SIDEBAR - 12.0, 44.0 + CHROME)), 8.0 * s, controls::SEARCH, 1.0, None);
    w.canvas.centered("\u{E721}", ICON_SMALL, px(s, (16.0, 14.0 + CHROME, 38.0, 44.0 + CHROME)), TEXT, 0.6);
    let bottom = height - 48.0;
    let board = w.board.clone();
    let lines = sidebar(&board, now, offset);
    w.canvas.clip(px(s, (0.0, 52.0 + CHROME, SIDEBAR, bottom)));
    let mut y = SIDE_TOP - w.scroll[0];
    for line in &lines {
        match line {
            SideLine::Heading(t) => {
                w.canvas.text_in(t, HEADING, px(s, (20.0, y + 10.0, SIDEBAR - 12.0, y + 28.0)), false, TEXT, 0.45);
                y += 30.0;
            }
            SideLine::Entry { side, label, glyph, depth, count } => {
                let r = (8.0, y, SIDEBAR - 8.0, y + SIDE_ROW);
                if r.3 > 52.0 + CHROME && r.1 < bottom {
                    w.spots.push((Spot::Side(side.clone()), r));
                }
                if *side == w.side && w.query.trim().is_empty() {
                    w.canvas.rounded(px(s, r), 6.0 * s, ACCENT, 0.9, None);
                } else {
                    hover_fill(w, &Spot::Side(side.clone()), r, 6.0);
                }
                let x = r.0 + 10.0 + 14.0 * *depth as f32;
                w.canvas.centered(glyph, ICON_SMALL, px(s, (x, r.1, x + 18.0, r.3)), TEXT, 0.85);
                let count_w = if *count > 0 { 30.0 } else { 0.0 };
                w.canvas.text_in(label, ROW_FONT, px(s, (x + 26.0, r.1, r.2 - 8.0 - count_w, r.3)), false, TEXT, 0.95);
                if *count > 0 {
                    w.canvas.text_in(&count.to_string(), SMALL, px(s, (r.2 - 40.0, r.1, r.2 - 10.0, r.3)), true, TEXT, 0.6);
                }
                y += SIDE_ROW;
            }
        }
    }
    let content = y + w.scroll[0] - SIDE_TOP;
    w.scroll[0] = w.scroll[0].min((content - (bottom - SIDE_TOP)).max(0.0));
    w.canvas.unclip();
    let new = (8.0, height - 42.0, SIDEBAR - 8.0, height - 12.0);
    if matches!(w.naming, Some((Naming::New { .. }, _))) {
        w.canvas.rounded(px(s, new), 6.0 * s, FIELD, 1.0, Some((ACCENT, 1.0)));
    } else {
        w.spots.push((Spot::NewGroup, new));
        hover_fill(w, &Spot::NewGroup, new, 6.0);
        w.canvas.centered("\u{E710}", ICON_SMALL, px(s, (new.0 + 10.0, new.1, new.0 + 28.0, new.3)), TEXT, 0.8);
        w.canvas.text_in("Grup", ROW_FONT, px(s, (new.0 + 36.0, new.1, new.2, new.3)), false, TEXT, 0.8);
    }
    if let Some((Naming::Rename(_), r)) = &w.naming {
        let r = *r;
        w.canvas.rounded(px(s, r), 6.0 * s, FIELD, 1.0, Some((ACCENT, 1.0)));
    }
    w.canvas.line((SIDEBAR * s, 0.0), (SIDEBAR * s, height * s), WHITE, 0.06, 1.0);
}

/// The close, minimize and zoom dots; hovering any shows all three glyphs, like macOS.
fn draw_lights(w: &mut Win) {
    let s = w.scale;
    let lit = matches!(w.hover, Some(Spot::Light(_)));
    for l in LIGHTS {
        w.spots.push((Spot::Light(l), chrome::light_rect(l)));
        let (x, y) = chrome::light_center(l);
        let fill = match l {
            _ if !w.active && !lit => Rgb(78, 78, 84),
            Light::Close => Rgb(255, 95, 87),
            Light::Minimize => Rgb(254, 188, 46),
            Light::Zoom => Rgb(40, 200, 64),
        };
        w.canvas.circle((x * s, y * s), chrome::LIGHT_R * s, fill, 1.0);
        if !lit {
            continue;
        }
        let (x, y, k, width) = (x * s, y * s, 3.0 * s, 1.3 * s);
        let ink = Rgb(0, 0, 0);
        match l {
            Light::Close => {
                w.canvas.line((x - k, y - k), (x + k, y + k), ink, 0.6, width);
                w.canvas.line((x - k, y + k), (x + k, y - k), ink, 0.6, width);
            }
            Light::Minimize => w.canvas.line((x - k - 0.5 * s, y), (x + k + 0.5 * s, y), ink, 0.6, width),
            Light::Zoom => {
                w.canvas.line((x - k - 0.5 * s, y), (x + k + 0.5 * s, y), ink, 0.6, width);
                w.canvas.line((x, y - k - 0.5 * s), (x, y + k + 0.5 * s), ink, 0.6, width);
            }
        }
    }
}

fn ring(w: &mut Win, center: (f32, f32), done: bool, lit: bool) {
    let s = w.scale;
    let r = (center.0 - RING, center.1 - RING, center.0 + RING, center.1 + RING);
    if done {
        w.canvas.circle((center.0 * s, center.1 * s), RING * s, ACCENT, 1.0);
        w.canvas.centered(CHECK, Font::Sized(Face::Icons, false, 90), px(s, r), WHITE, 1.0);
    } else {
        let fill = if lit { 0.12 } else { 0.0 };
        w.canvas.rounded(px(s, r), RING * s, WHITE, fill, Some((WHITE, 0.55)));
    }
}

fn priority_mark(p: Priority) -> Option<(&'static str, Rgb)> {
    match p {
        Priority::None => None,
        Priority::Low => Some(("! Rendah", BLUE)),
        Priority::Medium => Some(("!! Sedang", ORANGE)),
        Priority::High => Some(("!!! Tinggi", RED)),
    }
}

pub(crate) fn first_line(s: &str) -> &str {
    s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("")
}

fn draw_list(w: &mut Win, width: f32, height: f32, now: i64, offset: i64) {
    let s = w.scale;
    let (x0, x1) = (SIDEBAR, list_end(width));
    w.canvas.fill(px(s, (x0, 0.0, x1, height)), LIST_BG, 1.0);
    let board = w.board.clone();
    let (title, lines) = list(&board, &w.side, &w.query, w.show_done, now, offset);
    let addable = w.query.trim().is_empty() && w.side != Side::Deleted;
    let title_right = if addable { x1 - 52.0 } else { x1 - 16.0 };
    w.canvas.text_in(&title, BIG, px(s, (x0 + 20.0, 12.0, title_right, 48.0)), false, TEXT, 1.0);
    if addable {
        let r = (x1 - 46.0, 14.0, x1 - 14.0, 46.0);
        w.spots.push((Spot::Add, r));
        hover_fill(w, &Spot::Add, r, 6.0);
        w.canvas.centered("\u{E710}", ICON, px(s, r), TEXT, 0.9);
    }
    w.rows.clear();
    if lines.is_empty() {
        let (glyph, text) = match (&w.side, w.query.trim().is_empty()) {
            (_, false) => ("\u{E721}", "Tidak ditemukan"),
            (Side::Notes(_), _) => ("\u{E70B}", "Belum ada catatan"),
            (Side::Deleted, _) => ("\u{E74D}", "Kosong"),
            _ => ("\u{E930}", "Tidak ada to-do"),
        };
        w.canvas.empty_line(px(s, (x0, HEADER + 40.0, x1, HEADER + 70.0)), glyph, ICON, text, ROW_FONT, TEXT, 0.45);
    }
    w.canvas.clip(px(s, (x0, HEADER, x1, height)));
    let selected = w.draft.as_ref().map(|d| d.item.clone());
    let deleted_view = w.side == Side::Deleted;
    let mut y = HEADER - w.scroll[1];
    for line in &lines {
        let h = match line {
            Line::Task(_) => TASK_ROW,
            Line::Note(_) => NOTE_ROW,
            Line::ShowDone(..) => TOGGLE_ROW,
        };
        let r = (x0 + 8.0, y, x1 - 8.0, y + h);
        let visible = r.3 > HEADER && r.1 < height;
        match line {
            Line::ShowDone(n, shown) => {
                if visible {
                    w.spots.push((Spot::ShowDone, r));
                }
                hover_fill(w, &Spot::ShowDone, r, 6.0);
                let text = if *shown { "Sembunyikan selesai".to_string() } else { format!("Tampilkan selesai ({n})") };
                w.canvas.text_in(&text, SMALL, px(s, (r.0 + 12.0, r.1, r.2, r.3)), false, ACCENT, 1.0);
            }
            Line::Task(t) => {
                let i = w.rows.len();
                w.rows.push(Item::Task(t.id.clone()));
                let check = (r.0 + 6.0, r.1 + 6.0, r.0 + 32.0, r.1 + 32.0);
                if visible {
                    if !deleted_view {
                        w.spots.push((Spot::Check(i), check));
                    }
                    w.spots.push((Spot::Row(i), r));
                }
                if selected.as_ref() == Some(&Item::Task(t.id.clone())) {
                    w.canvas.rounded(px(s, r), 8.0 * s, WHITE, 0.10, None);
                } else {
                    hover_fill(w, &Spot::Row(i), r, 8.0);
                }
                let lit = w.hover == Some(Spot::Check(i));
                ring(w, (r.0 + 19.0, r.1 + 19.0), t.done_at.is_some(), lit);
                let a = if t.done_at.is_some() { 0.45 } else { 0.95 };
                let title = if t.title.is_empty() { "Tanpa judul" } else { t.title.as_str() };
                w.canvas.text_in(title, ROW_FONT, px(s, (r.0 + 38.0, r.1 + 8.0, r.2 - 8.0, r.1 + 30.0)), false, TEXT, a);
                let mut x = r.0 + 38.0;
                let meta = (r.1 + 29.0, r.1 + 46.0);
                let mut part = |w: &mut Win, text: &str, rgb: Rgb, alpha: f32| {
                    if x >= r.2 - 12.0 {
                        return;
                    }
                    let width = w.canvas.measure(text, SMALL) / s;
                    w.canvas.text_in(text, SMALL, px(s, (x, meta.0, r.2 - 8.0, meta.1)), false, rgb, alpha * a / 0.95);
                    x += width + 8.0;
                };
                if deleted_view {
                    part(w, &island_core::calendar::ago(now, t.deleted_at.unwrap_or(now)), TEXT, 0.55);
                } else {
                    if let Some(due) = t.due {
                        let late = t.done_at.is_none() && todo::bucket(t, now, offset) == Bucket::Overdue;
                        let text = todo::due_text(due, now, offset);
                        let text = if t.repeat == Repeat::None { text } else { format!("{text} {}", todo::REPEAT_MARK) };
                        part(w, &text, if late { RED } else { TEXT }, if late { 1.0 } else { 0.6 });
                    }
                    if let Some((mark, rgb)) = priority_mark(t.priority) {
                        part(w, mark, rgb, 1.0);
                    }
                    if !matches!(w.side, Side::Tasks(View::Group(_))) {
                        let g = group_name(&board, &t.group).to_string();
                        part(w, &g, TEXT, 0.45);
                    }
                }
            }
            Line::Note(n) => {
                let i = w.rows.len();
                w.rows.push(Item::Note(n.id.clone()));
                if visible {
                    w.spots.push((Spot::Row(i), r));
                }
                if selected.as_ref() == Some(&Item::Note(n.id.clone())) {
                    w.canvas.rounded(px(s, r), 8.0 * s, WHITE, 0.10, None);
                } else {
                    hover_fill(w, &Spot::Row(i), r, 8.0);
                }
                let title = if !n.title.is_empty() { n.title.as_str() } else { "Catatan baru" };
                let pin_w = if n.pinned { 22.0 } else { 0.0 };
                w.canvas.text_in(title, ROW_BOLD, px(s, (r.0 + 12.0, r.1 + 8.0, r.2 - 8.0 - pin_w, r.1 + 30.0)), false, TEXT, 0.95);
                if n.pinned {
                    w.canvas.centered("\u{E840}", ICON_SMALL, px(s, (r.2 - 28.0, r.1 + 8.0, r.2 - 8.0, r.1 + 30.0)), ORANGE, 1.0);
                }
                let second = if deleted_view { island_core::calendar::ago(now, n.deleted_at.unwrap_or(now)) } else { first_line(&n.body).to_string() };
                w.canvas.text_in(&second, SMALL, px(s, (r.0 + 12.0, r.1 + 30.0, r.2 - 8.0, r.1 + 48.0)), false, TEXT, 0.55);
            }
        }
        y += h;
    }
    let content = y + w.scroll[1] - HEADER;
    w.scroll[1] = w.scroll[1].min((content - (height - HEADER)).max(0.0));
    w.canvas.unclip();
    w.canvas.line((x1 * s, 0.0), (x1 * s, height * s), WHITE, 0.06, 1.0);
}

fn chip(w: &mut Win, spot: Spot, r: Rect, label: &str, on: bool, rgb: Rgb, alpha: f32) {
    let s = w.scale;
    if on {
        w.canvas.rounded(px(s, r), CHIP_H / 2.0 * s, rgb, 0.9 * alpha, None);
    } else {
        let lit = if w.hover.as_ref() == Some(&spot) { 0.12 } else { 0.06 };
        w.canvas.rounded(px(s, r), CHIP_H / 2.0 * s, WHITE, lit * alpha, Some((WHITE, 0.10 * alpha)));
    }
    w.canvas.centered(label, SMALL, px(s, r), TEXT, 0.95 * alpha);
    w.spots.push((spot, r));
}

fn draw_detail(w: &mut Win, width: f32, height: f32, now: i64) {
    let s = w.scale;
    let board = w.board.clone();
    let d = detail_of(w, width, height);
    let x0 = list_end(width) + PAD;
    let right = width - PAD;
    let Some(draft) = w.draft.clone() else {
        let text = if LOADED.with(Cell::get) {
            "Pilih atau buat item"
        } else if STORE_ERROR.with(Cell::get) {
            crate::popover::todo::STORE_ERROR
        } else {
            "Notes & To-do belum siap"
        };
        w.canvas.centered(text, ROW_FONT, px(s, (list_end(width), height / 2.0 - 15.0, width, height / 2.0 + 15.0)), TEXT, 0.4);
        return;
    };
    if d.mode != Mode::Deleted {
        w.spots.push((Spot::Delete, d.delete));
        hover_fill(w, &Spot::Delete, d.delete, 6.0);
        w.canvas.centered("\u{E74D}", ICON, px(s, d.delete), TEXT, 0.75);
    }
    let heading = |w: &mut Win, text: &str, y: f32| {
        w.canvas.text_in(text, HEADING, px(s, (x0, y, right, y + 22.0)), false, TEXT, 0.5);
        w.canvas.line((x0 * s, (y + 23.0) * s), (right * s, (y + 23.0) * s), WHITE, 0.07, 1.0);
    };
    match d.mode {
        Mode::Empty => {}
        Mode::Deleted => {
            let (title, _) = texts(&board, &draft);
            let title = if title.is_empty() { "Tanpa judul".to_string() } else { title };
            w.canvas.text_in(&title, BIG, px(s, d.title), false, TEXT, 0.6);
            let y = d.title.3 + 8.0;
            w.canvas.text_in("Dihapus. Hilang permanen 30 hari setelah dihapus.", SMALL, px(s, (x0, y, right, y + 22.0)), false, TEXT, 0.55);
            w.spots.push((Spot::Restore, d.restore));
            let a = if w.hover == Some(Spot::Restore) { 1.0 } else { 0.85 };
            w.canvas.rounded(px(s, d.restore), 8.0 * s, ACCENT, a, None);
            w.canvas.centered("Pulihkan", ROW_FONT, px(s, d.restore), WHITE, 1.0);
        }
        Mode::Note => {
            chip(w, Spot::Pin, d.pin, if draft.pinned { "Disematkan" } else { "Sematkan" }, draft.pinned, ORANGE, 1.0);
            let g = format!("Grup: {}", group_name(&board, &draft.group));
            chip(w, Spot::Group, d.group, &g, false, ACCENT, 1.0);
        }
        Mode::Task => {
            let Item::Task(id) = &draft.item else { return };
            let done = board.tasks.iter().any(|t| t.id == *id && t.done_at.is_some());
            w.spots.push((Spot::Done, d.check));
            let lit = w.hover == Some(Spot::Done);
            ring(w, ((d.check.0 + d.check.2) / 2.0, (d.check.1 + d.check.3) / 2.0), done, lit);
            for (label, r) in &d.labels {
                w.canvas.text_in(label, SMALL, px(s, *r), false, TEXT, 0.6);
            }
            if let Some(due) = draft.due {
                if !done && due < now {
                    w.canvas.text_in("Terlambat", SMALL, px(s, (d.time.2 + 10.0, d.time.1, right, d.time.3)), false, RED, 1.0);
                }
            }
            for ((p, label), r) in PRIORITIES.iter().zip(d.prio.clone()) {
                let rgb = priority_mark(*p).map_or(ACCENT, |(_, c)| c);
                chip(w, Spot::Priority(*p), r, label, draft.priority == *p, rgb, 1.0);
            }
            let g = group_name(&board, &draft.group).to_string();
            chip(w, Spot::Group, d.group, &g, false, ACCENT, 1.0);
            let on: Vec<i64> = board.reminders.iter().filter(|r| r.task == *id).map(|r| r.offset_min).collect();
            let alpha = if draft.due.is_some() { 1.0 } else { 0.4 };
            for (m, r) in OFFSET_CHOICES.iter().zip(d.remind.clone()) {
                chip(w, Spot::Remind(*m), r, offset_label(*m), draft.due.is_some() && on.contains(m), ACCENT, alpha);
            }
            // A to-do repeats from its deadline: without one the choice is greyed, like the reminders.
            let repeat = board.tasks.iter().find(|t| t.id == *id).map_or(Repeat::None, |t| t.repeat);
            for ((rep, label), r) in REPEATS.iter().zip(d.repeat.clone()) {
                chip(w, Spot::Repeat(*rep), r, label, draft.due.is_some() && repeat == *rep, ACCENT, alpha);
            }
            if draft.due.is_none() {
                w.spots.retain(|(sp, _)| !matches!(sp, Spot::Remind(_) | Spot::Repeat(_)));
            }
            heading(w, "SUBTASK", d.sub_head);
            let subs = todo::subtasks(&board, id);
            for (i, (t, r)) in subs.iter().zip(d.subs.clone()).enumerate() {
                let check = (r.0, r.1, r.0 + 26.0, r.3);
                let del = (r.2 - 26.0, r.1 + 2.0, r.2, r.3 - 2.0);
                w.spots.push((Spot::SubCheck(i), check));
                w.spots.push((Spot::SubDelete(i), del));
                let lit = w.hover == Some(Spot::SubCheck(i));
                ring(w, (r.0 + 10.0, (r.1 + r.3) / 2.0), t.done_at.is_some(), lit);
                let a = if t.done_at.is_some() { 0.45 } else { 0.95 };
                w.canvas.text_in(&t.title, ROW_FONT, px(s, (r.0 + 28.0, r.1, r.2 - 32.0, r.3)), false, TEXT, a);
                hover_fill(w, &Spot::SubDelete(i), del, 5.0);
                let da = if w.hover == Some(Spot::SubDelete(i)) { 0.9 } else { 0.35 };
                w.canvas.centered("\u{E711}", ICON_SMALL, px(s, del), TEXT, da);
            }
            let add = d.sub_add;
            w.canvas.centered("\u{E710}", ICON_SMALL, px(s, (add.0, add.1, add.0 + 20.0, add.3)), TEXT, 0.6);
            heading(w, "CATATAN", d.body_head);
        }
    }
}

// ---- Acting on clicks and keys ----

fn new_item() {
    if !LOADED.with(Cell::get) {
        return;
    }
    let Some(id) = crate::popover::todo::new_id() else { return };
    let Some((draft, edit)) = with(|w| match &w.side {
        Side::Tasks(view) => {
            let group = if let View::Group(g) = view { g.clone() } else { TUGAS.to_string() };
            let edit = Edit::AddTask { id: id.clone(), group: group.clone(), parent: None, title: String::new(), due: None, priority: Default::default() };
            Some((Draft { item: Item::Task(id.clone()), due: None, priority: Priority::None, group, pinned: false }, edit))
        }
        Side::Notes(g) => {
            let group = g.clone().unwrap_or_else(|| CATATAN.to_string());
            let edit = Edit::AddNote { id: id.clone(), group: group.clone(), title: String::new(), body: String::new() };
            Some((Draft { item: Item::Note(id.clone()), due: None, priority: Priority::None, group, pinned: false }, edit))
        }
        Side::Deleted => None,
    })
    .flatten() else {
        return;
    };
    show(None, false);
    send(edit);
    show(Some(draft), true);
    if let Some(c) = ctl() {
        // SAFETY: focuses our own title control.
        let _ = unsafe { SetFocus(c.title) };
    }
}

fn delete_selected() {
    let Some(id) = with(|w| {
        let d = w.draft.as_ref()?;
        (mode(&w.board, Some(d)) != Mode::Deleted).then(|| match &d.item {
            Item::Task(id) | Item::Note(id) => id.clone(),
        })
    })
    .flatten() else {
        return;
    };
    show(None, false);
    send(Edit::Delete { id });
}

/// A popup menu at the cursor; returns the picked id (0: none). Runs a modal loop: no borrow held.
fn popup(hwnd: HWND, items: &[(usize, String, bool)]) -> usize {
    let mut cursor = POINT::default();
    // SAFETY: a popup menu owned by this function, shown modally on our own window, then destroyed.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        for (id, label, checked) in items {
            if *id == 0 {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            } else {
                let flags = if *checked { MF_STRING | MF_CHECKED } else { MF_STRING };
                let _ = AppendMenuW(menu, flags, *id, &HSTRING::from(label.as_str()));
            }
        }
        let _ = GetCursorPos(&mut cursor);
        let picked = TrackPopupMenu(menu, TPM_RETURNCMD, cursor.x, cursor.y, 0, hwnd, None).0 as usize;
        let _ = DestroyMenu(menu);
        picked
    }
}

fn pick_group(hwnd: HWND) {
    let Some((ids, items)) = with(|w| {
        let d = w.draft.as_ref()?;
        let kind = if matches!(d.item, Item::Task(_)) { Kind::Task } else { Kind::Note };
        let tree = todo::group_tree(&w.board, kind);
        let ids: Vec<Id> = tree.iter().map(|(_, g)| g.id.clone()).collect();
        let items = tree.iter().enumerate().map(|(i, (depth, g))| (i + 1, format!("{}{}", "    ".repeat(*depth), g.name), g.id == d.group)).collect::<Vec<_>>();
        Some((ids, items))
    })
    .flatten() else {
        return;
    };
    let picked = popup(hwnd, &items);
    if let Some(id) = picked.checked_sub(1).and_then(|i| ids.get(i)) {
        with(|w| {
            if let Some(d) = w.draft.as_mut() {
                d.group = id.clone();
            }
        });
        flush();
        invalidate();
    }
}

fn group_menu(hwnd: HWND, side: Side) {
    let (id, kind) = match &side {
        Side::Tasks(View::Group(id)) => (id.clone(), Kind::Task),
        Side::Notes(Some(id)) => (id.clone(), Kind::Note),
        _ => return,
    };
    let Some((builtin, row)) = with(|w| {
        let builtin = w.board.groups.iter().any(|g| g.id == id && g.builtin);
        let row = w.spots.iter().find(|(s, _)| *s == Spot::Side(side.clone())).map(|(_, r)| *r);
        (builtin, row)
    }) else {
        return;
    };
    let mut items = vec![(1, "Ganti nama".to_string(), false)];
    if kind == Kind::Note {
        items.push((2, "Grup baru di dalamnya".to_string(), false));
    }
    if !builtin {
        items.push((0, String::new(), false));
        items.push((3, "Hapus".to_string(), false));
    }
    match popup(hwnd, &items) {
        1 => {
            if let Some(r) = row {
                start_naming(Naming::Rename(id), r);
            }
        }
        2 => start_naming(Naming::New { kind, parent: Some(id) }, (0.0, 0.0, 0.0, 0.0)),
        3 => {
            let reset = with(|w| {
                let reset = w.side == side;
                if reset {
                    w.side = if kind == Kind::Task { Side::Tasks(View::All) } else { Side::Notes(None) };
                }
                reset
            });
            send(Edit::DeleteGroup { id });
            if reset == Some(true) {
                select(None);
            }
            invalidate();
        }
        _ => {}
    }
}

/// Shows the group-name box: over the group's row when renaming, at "+ Grup" when new.
fn start_naming(naming: Naming, row: Rect) {
    let Some(c) = ctl() else { return };
    let Some(text) = with(|w| {
        let (_, height) = client_dip(w);
        let (rect, text) = match &naming {
            Naming::Rename(id) => (row, group_name(&w.board, id).to_string()),
            Naming::New { .. } => ((8.0, height - 42.0, SIDEBAR - 8.0, height - 12.0), String::new()),
        };
        w.naming = Some((naming, rect));
        text
    }) else {
        return;
    };
    quiet(|| controls::set_text(c.name, &text, true));
    place();
    invalidate();
    // SAFETY: focuses our own name control.
    let _ = unsafe { SetFocus(c.name) };
}

/// Ends naming: saves the name when `keep` and it is not empty.
fn end_naming(keep: bool) {
    let Some(c) = ctl() else { return };
    let Some(naming) = with(|w| w.naming.take()).flatten() else { return };
    let name = controls::text(c.name).trim().to_string();
    place();
    invalidate();
    if !keep || name.is_empty() {
        return;
    }
    match naming {
        (Naming::Rename(id), _) => send(Edit::RenameGroup { id, name }),
        (Naming::New { kind, parent }, _) => {
            if let Some(id) = crate::popover::todo::new_id() {
                send(Edit::AddGroup { id, kind, parent, name });
            }
        }
    }
}

fn add_subtask() {
    let Some(c) = ctl() else { return };
    let title: String = controls::text(c.sub).trim().chars().take(TITLE_MAX).collect();
    if title.is_empty() {
        return;
    }
    let Some((parent, group)) = with(|w| match &w.draft {
        Some(Draft { item: Item::Task(id), group, .. }) => Some((id.clone(), group.clone())),
        _ => None,
    })
    .flatten() else {
        return;
    };
    let Some(id) = crate::popover::todo::new_id() else { return };
    send(Edit::AddTask { id, group, parent: Some(parent), title, due: None, priority: Default::default() });
    quiet(|| controls::set_text(c.sub, "", false));
}

fn picked_due() {
    let Some(c) = ctl() else { return };
    let (date, time) = (controls::time_of(c.date), controls::time_of(c.time));
    let due = date.map(|(y, m, d, ..)| {
        let min = crate::store::due_min();
        let (hh, mm) = time.map_or((min / 60, min % 60), |t| (t.3, t.4));
        todo::from_local((y, m, d, hh, mm), crate::clock::local_offset())
    });
    // SAFETY: enables or greys our own control.
    let _ = unsafe { EnableWindow(c.time, due.is_some()) };
    with(|w| {
        if let Some(d) = w.draft.as_mut() {
            d.due = due;
        }
    });
    flush();
    invalidate();
}

fn click(hwnd: HWND, spot: Spot) {
    match spot {
        Spot::Light(l) => {
            // SAFETY: closes, minimizes or zooms our own window; no borrow held.
            unsafe {
                match l {
                    Light::Close => drop(PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0))),
                    Light::Minimize => drop(ShowWindow(hwnd, SW_MINIMIZE)),
                    Light::Zoom => drop(ShowWindow(hwnd, if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE })),
                }
            }
        }
        Spot::Side(side) => {
            let changed = with(|w| {
                let changed = w.side != side || !w.query.is_empty();
                w.side = side;
                w.scroll[1] = 0.0;
                w.show_done = crate::store::show_done();
                changed
            });
            if changed == Some(true) {
                if let Some(c) = ctl() {
                    if !controls::text(c.search).is_empty() {
                        controls::set_text(c.search, "", false);
                    }
                }
                select(None);
            }
        }
        Spot::NewGroup if !LOADED.with(Cell::get) => {}
        Spot::NewGroup => {
            let kind = with(|w| if matches!(w.side, Side::Notes(_)) { Kind::Note } else { Kind::Task }).unwrap_or(Kind::Task);
            start_naming(Naming::New { kind, parent: None }, (0.0, 0.0, 0.0, 0.0));
        }
        Spot::Row(i) => {
            let item = with(|w| w.rows.get(i).cloned()).flatten();
            if item.is_some() && item != with(|w| w.draft.as_ref().map(|d| d.item.clone())).flatten() {
                select(item);
            }
        }
        Spot::Check(i) => {
            let edit = with(|w| match w.rows.get(i) {
                Some(Item::Task(id)) => w.board.tasks.iter().find(|t| t.id == *id).map(|t| Edit::SetDone { id: id.clone(), done: t.done_at.is_none() }),
                _ => None,
            })
            .flatten();
            if let Some(e) = edit {
                send(e);
            }
        }
        Spot::ShowDone => {
            with(|w| w.show_done = !w.show_done);
            invalidate();
        }
        Spot::Add => new_item(),
        Spot::Done => {
            let edit = with(|w| match &w.draft {
                Some(Draft { item: Item::Task(id), .. }) => w.board.tasks.iter().find(|t| t.id == *id).map(|t| Edit::SetDone { id: id.clone(), done: t.done_at.is_none() }),
                _ => None,
            })
            .flatten();
            if let Some(e) = edit {
                send(e);
            }
        }
        Spot::Delete => delete_selected(),
        Spot::Restore => {
            let id = with(|w| w.draft.as_ref().map(|d| match &d.item {
                Item::Task(id) | Item::Note(id) => id.clone(),
            }))
            .flatten();
            if let Some(id) = id {
                show(None, false);
                send(Edit::Restore { id });
            }
        }
        Spot::Priority(p) => {
            with(|w| w.draft.as_mut().map(|d| d.priority = p));
            flush();
            invalidate();
        }
        Spot::Pin => {
            with(|w| w.draft.as_mut().map(|d| d.pinned = !d.pinned));
            flush();
            invalidate();
        }
        Spot::Group => pick_group(hwnd),
        Spot::Repeat(repeat) => {
            if let Some(Some(Draft { item: Item::Task(id), .. })) = with(|w| w.draft.clone()) {
                send(Edit::SetRepeat { id, repeat });
            }
        }
        Spot::Remind(m) => {
            let edit = with(|w| match &w.draft {
                Some(Draft { item: Item::Task(id), .. }) => {
                    let mut on: Vec<i64> = w.board.reminders.iter().filter(|r| r.task == *id).map(|r| r.offset_min).collect();
                    match on.iter().position(|x| *x == m) {
                        Some(i) => {
                            on.remove(i);
                        }
                        None => on.push(m),
                    }
                    on.sort_unstable();
                    Some(Edit::SetReminders { task: id.clone(), offsets: on })
                }
                _ => None,
            })
            .flatten();
            if let Some(e) = edit {
                send(e);
            }
        }
        Spot::SubCheck(i) | Spot::SubDelete(i) => {
            let edit = with(|w| match &w.draft {
                Some(Draft { item: Item::Task(id), .. }) => todo::subtasks(&w.board, id).get(i).map(|t| match spot {
                    Spot::SubCheck(_) => Edit::SetDone { id: t.id.clone(), done: t.done_at.is_none() },
                    _ => Edit::Delete { id: t.id.clone() },
                }),
                _ => None,
            })
            .flatten();
            if let Some(e) = edit {
                send(e);
            }
        }
    }
}

fn spot_at(lparam: LPARAM) -> Option<Spot> {
    with(|w| {
        let p = ((lparam.0 & 0xFFFF) as i16 as f32 / w.scale, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / w.scale);
        w.spots.iter().find(|(_, r)| inside(p, *r)).map(|(s, _)| s.clone())
    })
    .flatten()
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(|| handle(hwnd, msg, wparam, lparam)).unwrap_or_else(|_| {
        // SAFETY: ends this thread's message loop with the panic code (the taskbar gets restored).
        unsafe { PostQuitMessage(crate::bar_window::PANIC_EXIT_CODE) };
        LRESULT(0)
    })
}

fn handle(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: paints our own window between BeginPaint and EndPaint.
            unsafe {
                let hdc = BeginPaint(hwnd, &mut ps);
                with(|w| render(w, hdc));
                let _ = EndPaint(hwnd, &ps);
            }
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_SIZE => {
            place();
            invalidate();
        }
        WM_GETMINMAXINFO => {
            // SAFETY: reads our own window's DPI.
            let s = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
            // SAFETY: lparam points at the MINMAXINFO Windows passes for this message.
            if let Some(mm) = unsafe { (lparam.0 as *mut MINMAXINFO).as_mut() } {
                mm.ptMinTrackSize = POINT { x: (MIN_SIZE.0 * s) as i32, y: (MIN_SIZE.1 * s) as i32 };
            }
        }
        WM_DPICHANGED => {
            let scale = ((wparam.0 >> 16) & 0xFFFF).max(96) as f32 / 96.0;
            with(|w| w.scale = scale);
            if let Some(mut c) = ctl() {
                let old = std::mem::replace(&mut c.fonts, fonts(scale));
                set_fonts(&c);
                CTL.with(|cell| cell.set(Some(c)));
                for f in old {
                    // SAFETY: the old fonts are no longer selected into any control.
                    let _ = unsafe { DeleteObject(f) };
                }
            }
            // SAFETY: lparam points at the suggested RECT for this message; moves our own window.
            unsafe {
                if let Some(r) = (lparam.0 as *const RECT).as_ref() {
                    let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
            place();
            invalidate();
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            let search = ctl().is_some_and(|c| c.search.0 == lparam.0 as *mut _);
            let hdc = HDC(wparam.0 as _);
            // SAFETY: sets colours on the control's DC Windows hands us for this message.
            unsafe {
                SetTextColor(hdc, controls::colorref(TEXT));
                SetBkColor(hdc, controls::colorref(if search { controls::SEARCH } else { FIELD }));
            }
            return LRESULT(controls::brush(search).0 as isize);
        }
        WM_COMMAND => {
            let (id, code) = ((wparam.0 & 0xFFFF) as u16, ((wparam.0 >> 16) & 0xFFFF) as u32);
            match (id, code) {
                (TITLE | BODY, EN_CHANGE) if !QUIET.with(Cell::get) => {
                    with(|w| {
                        w.dirty = true;
                        // SAFETY: (re)starts the save timer on our own window.
                        unsafe { SetTimer(w.hwnd, SAVE_TIMER, SAVE_MS, None) };
                    });
                }
                (SEARCH, EN_CHANGE) => {
                    if let Some(c) = ctl() {
                        let q = controls::text(c.search);
                        with(|w| {
                            w.query = q;
                            w.scroll[1] = 0.0;
                        });
                        invalidate();
                    }
                }
                (NAME, EN_KILLFOCUS) => end_naming(true),
                _ => {}
            }
        }
        controls::WM_EDIT_KEY => {
            let (id, key) = (wparam.0 as u16, lparam.0 as u16);
            match id {
                NAME => end_naming(key == VK_RETURN.0),
                SUB if key == VK_RETURN.0 => add_subtask(),
                SEARCH if key == VK_ESCAPE.0 => {
                    if let Some(c) = ctl() {
                        controls::set_text(c.search, "", false);
                    }
                }
                TITLE if key == VK_RETURN.0 => {
                    if let Some(c) = ctl() {
                        // SAFETY: moves focus to our own body control.
                        let _ = unsafe { SetFocus(c.body) };
                    }
                }
                _ => {}
            }
        }
        WM_NOTIFY => {
            // SAFETY: lparam points at the NMHDR of this notification.
            let code = unsafe { (lparam.0 as *const NMHDR).as_ref() }.map(|h| (h.idFrom as u16, h.code));
            if let Some((DATE | TIME, DTN_DATETIMECHANGE)) = code {
                picked_due();
            }
        }
        WM_TIMER if wparam.0 == SAVE_TIMER => flush(),
        WM_ACTIVATE => {
            let active = (wparam.0 & 0xFFFF) as u32 != WA_INACTIVE;
            with(|w| w.active = active);
            if !active {
                flush();
            }
            invalidate();
        }
        // No caption: the client starts at the window's top (the side and bottom frames stay
        // native, for resizing and snap); maximized, it drops by the frame so it stays on screen.
        WM_NCCALCSIZE => {
            // The proposed client rect comes first either way (a RECT, or NCCALCSIZE_PARAMS.rgrc[0]).
            let p = lparam.0 as *mut RECT;
            // SAFETY: lparam points at the rect Windows passes for this message; read and
            // written only through the raw pointer, around the default handling that fills it.
            unsafe {
                let (top, left) = ((*p).top, (*p).left);
                DefWindowProcW(hwnd, msg, wparam, lparam);
                let frame = (*p).left - left;
                (*p).top = top + if IsZoomed(hwnd).as_bool() { frame } else { 0 };
            }
        }
        WM_NCHITTEST => {
            // SAFETY: default hit testing (side and bottom frames) with our own arguments.
            let native = unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            if native.0 != HTCLIENT as isize {
                return native;
            }
            let mut pt = POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 };
            let (mut wr, mut origin) = (RECT::default(), POINT::default());
            // SAFETY: reads our own window's rect and client origin, and converts a point, into locals.
            let zoomed = unsafe {
                let _ = GetWindowRect(hwnd, &mut wr);
                let _ = ClientToScreen(hwnd, &mut origin);
                let _ = ScreenToClient(hwnd, &mut pt);
                IsZoomed(hwnd).as_bool()
            };
            let hit = with(|w| {
                let p = (pt.x as f32 / w.scale, pt.y as f32 / w.scale);
                let on_spot = w.spots.iter().any(|(_, r)| inside(p, *r));
                // The top resize edge is as thick as the native side frame.
                chrome::hit(p, list_end(client_dip(w).0), (origin.x - wr.left) as f32 / w.scale, zoomed, on_spot)
            });
            return LRESULT(match hit {
                Some(chrome::Hit::Top) => HTTOP,
                Some(chrome::Hit::Caption) => HTCAPTION,
                _ => HTCLIENT,
            } as isize);
        }
        WM_CLOSE => destroy(),
        WM_KEYDOWN if wparam.0 as u16 == VK_DELETE.0 => {
            // SAFETY: reads which window has the keyboard focus.
            if unsafe { GetFocus() } == hwnd {
                delete_selected();
            }
        }
        WM_LBUTTONDOWN => {
            // SAFETY: takes the focus from a control (a click on the drawn part, like macOS).
            let _ = unsafe { SetFocus(hwnd) };
            if let Some(spot) = spot_at(lparam) {
                click(hwnd, spot);
            }
            invalidate();
        }
        WM_RBUTTONUP => {
            if let Some(Spot::Side(side)) = spot_at(lparam) {
                group_menu(hwnd, side);
            }
        }
        WM_MOUSEMOVE => {
            let spot = spot_at(lparam);
            let (changed, arm) = with(|w| (std::mem::replace(&mut w.hover, spot.clone()) != spot, !std::mem::replace(&mut w.tracking, true))).unwrap_or((false, false));
            if arm {
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                // SAFETY: asks for WM_MOUSELEAVE on our own window; `t` is a local.
                let _ = unsafe { TrackMouseEvent(&mut t) };
            }
            if changed {
                invalidate();
            }
        }
        WM_MOUSELEAVE => {
            let changed = with(|w| {
                w.tracking = false;
                w.hover.take().is_some()
            });
            if changed == Some(true) {
                invalidate();
            }
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            let mut pt = POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 };
            // SAFETY: converts a screen point to our own client coordinates in a local.
            let _ = unsafe { ScreenToClient(hwnd, &mut pt) };
            with(|w| {
                let x = pt.x as f32 / w.scale;
                let i = if x < SIDEBAR { 0 } else if x < list_end(client_dip(w).0) { 1 } else { 2 };
                // Clamped to the content on the next paint.
                w.scroll[i] = (w.scroll[i] - delta * 48.0).max(0.0);
            });
            place();
            invalidate();
        }
        // SAFETY: default handling with the arguments we were given.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use island_core::todo::Group;

    const NOW: i64 = 1_795_921_200;
    const WIB: i64 = 7 * 3600;

    fn task(id: &str, done: bool, parent: Option<&str>) -> Task {
        Task {
            id: id.into(),
            group: TUGAS.into(),
            parent: parent.map(Into::into),
            title: id.into(),
            description: String::new(),
            due: None,
            priority: Priority::None,
            done_at: done.then_some(NOW),
            created_at: NOW,
            updated_at: NOW,
            deleted_at: None,
            repeat: todo::Repeat::None,
        }
    }

    fn board() -> Board {
        Board {
            groups: vec![Group { id: TUGAS.into(), kind: Kind::Task, parent: None, name: "Tugas".into(), sort: 0, builtin: true }],
            tasks: vec![task("a", false, None), task("b", true, None), task("c", true, None), task("s1", false, Some("a")), task("s2", false, Some("a")), task("s3", false, Some("a"))],
            ..Board::default()
        }
    }

    #[test]
    fn done_tasks_hide_behind_the_toggle() {
        let b = board();
        let (_, rows) = list(&b, &Side::Tasks(View::All), "", false, NOW, WIB);
        assert!(matches!(rows.as_slice(), [Line::Task(t), Line::ShowDone(2, false)] if t.id == "a"));
        let (_, rows) = list(&b, &Side::Tasks(View::All), "", true, NOW, WIB);
        assert_eq!(rows.len(), 4);
        let (title, rows) = list(&b, &Side::Tasks(View::All), "C", false, NOW, WIB);
        assert_eq!(title, "Hasil pencarian");
        assert!(matches!(rows.as_slice(), [Line::Task(t)] if t.id == "c"));
    }

    #[test]
    fn task_detail_fits_the_smallest_window() {
        let b = board();
        let d = Draft { item: Item::Task("a".into()), due: None, priority: Priority::None, group: TUGAS.into(), pinned: false };
        let (width, height) = MIN_SIZE;
        let det = detail(&b, Some(&d), width, height, 0.0);
        assert_eq!(det.mode, Mode::Task);
        assert_eq!(det.subs.len(), 3);
        let all = [det.title, det.date, det.time, det.group, det.sub_add, det.body].into_iter().chain(det.prio).chain(det.remind);
        for r in all {
            assert!(r.0 >= list_end(width) && r.2 <= width - PAD + 0.01, "{r:?} leaves the detail column");
        }
        assert!(det.body.3 - det.body.1 >= 100.0, "body {:?}", det.body);
        // Scrolled to the end, the body's bottom is in the window.
        let end = det.bottom + 20.0 - height;
        assert!((detail(&b, Some(&d), width, height, end).body.3 - (height - 20.0)).abs() < 0.01);
    }

    #[test]
    fn draft_of_a_deleted_group_follows_the_board() {
        let mut b = board();
        let mut d = Draft { item: Item::Task("a".into()), due: None, priority: Priority::None, group: "{kantor}".into(), pinned: false };
        // "Kantor" was deleted: the store moved the task to Tugas and the group is gone.
        follow_group(&mut d, &b);
        assert_eq!(d.group, TUGAS);
        // A live group chosen since the last save is kept.
        b.groups.push(Group { id: "{rumah}".into(), kind: Kind::Task, parent: None, name: "Rumah".into(), sort: 1, builtin: false });
        d.group = "{rumah}".into();
        follow_group(&mut d, &b);
        assert_eq!(d.group, "{rumah}");
    }
}
