//! To-do page: today's to-dos (overdue, today, then undated; at most eight), a one-line quick
//! add, and the way into the Notes & To-do window. Typed text stays here and is never logged.

use super::ui::{clipboard_text, link_box, Hovers, Ui, ACCENT, CHECK, WHITE};
use super::{Action, Page, PageId};
use crate::canvas::{Face, Font};
use crate::store::{CATATAN, TUGAS};
use crate::system::{Command, Snapshot};
use island_core::bar::Rgb;
use island_core::control_layout::{Rect, PAD};
use island_core::motion::{caret_on, ease_out_cubic, BLINK_MS};
use island_core::todo::{self, Bucket, Edit, Quick, Task, TITLE_MAX};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::HWND;

const WIDTH: f32 = 320.0;
const TITLE: f32 = 24.0;
const INPUT: f32 = 32.0;
const HEADER: f32 = 24.0;
const ROW: f32 = 30.0;
const MESSAGE: f32 = 40.0;
/// Shown while `data.db` cannot be opened and the store keeps trying (the Notes window; the popover splits it in two lines).
pub const STORE_ERROR: &str = "Data catatan belum bisa dibuka — mencoba lagi…";
const LINK: f32 = 30.0;
const GAP: f32 = 6.0;
const OVERDUE: Rgb = Rgb(255, 99, 99);
/// The check circle fills in this long, then the row stays a moment before it goes.
const FILL: f32 = 0.2;
const HOLD: f32 = 0.15;
const RING: f32 = 8.0;
const CHECK_W: f32 = 32.0;
/// The parsed deadline and priority inside the quick-add box.
const CHIP: Font = Font::Sized(Face::Text, false, 105);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Spot {
    Check(usize),
    Row(usize),
    Open,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Item {
    Header(Bucket),
    /// Index into the popup rows.
    Row(usize),
}

struct Layout {
    title: Rect,
    input: Option<Rect>,
    items: Vec<(Rect, Item)>,
    /// The empty state, or "not ready" while the board hasn't loaded.
    message: Option<Rect>,
    open: Rect,
    height: f32,
}

fn next(y: &mut f32, h: f32, gap: f32) -> Rect {
    let r = (PAD, *y, WIDTH - PAD, *y + h);
    *y += h + gap;
    r
}

/// `buckets`: each popup row's section, in order; None while the board isn't loaded.
fn layout(buckets: Option<&[Bucket]>) -> Layout {
    let mut y = PAD;
    let title = next(&mut y, TITLE, GAP);
    let (mut input, mut items, mut message) = (None, Vec::new(), None);
    match buckets {
        None => message = Some(next(&mut y, MESSAGE, GAP)),
        Some(bs) => {
            input = Some(next(&mut y, INPUT, GAP));
            if bs.is_empty() {
                message = Some(next(&mut y, MESSAGE, GAP));
            }
            for (i, b) in bs.iter().enumerate() {
                if i == 0 || bs[i - 1] != *b {
                    items.push((next(&mut y, HEADER, 0.0), Item::Header(*b)));
                }
                items.push((next(&mut y, ROW, 0.0), Item::Row(i)));
            }
            if !bs.is_empty() {
                y += GAP;
            }
        }
    }
    let open = next(&mut y, LINK, 0.0);
    Layout { title, input, items, message, open, height: y + PAD }
}

fn section(b: Bucket) -> &'static str {
    match b {
        Bucket::Overdue => "Terlambat",
        Bucket::Today => "Hari ini",
        Bucket::Upcoming => "Akan datang",
        Bucket::Undated => "Tanpa tanggal",
    }
}

fn check_rect(r: Rect) -> Rect {
    (r.0, r.1, r.0 + CHECK_W, r.3)
}

fn inside(pt: (f32, f32), r: Rect) -> bool {
    pt.0 >= r.0 && pt.0 < r.2 && pt.1 >= r.1 && pt.1 < r.3
}

fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn rows(v: &Snapshot) -> Option<Vec<(Bucket, &Task)>> {
    v.board.as_ref().map(|b| todo::popup_rows(b, now_secs(), crate::clock::local_offset()))
}

fn page_layout(v: &Snapshot) -> Layout {
    let buckets: Option<Vec<Bucket>> = rows(v).map(|r| r.iter().map(|(b, _)| *b).collect());
    layout(buckets.as_deref())
}

/// A fresh braced id for a new task or note.
pub(crate) fn new_id() -> Option<String> {
    let g = windows::core::GUID::new().ok()?;
    let mut b = [0u8; 16];
    b[..4].copy_from_slice(&g.data1.to_le_bytes());
    b[4..6].copy_from_slice(&g.data2.to_le_bytes());
    b[6..8].copy_from_slice(&g.data3.to_le_bytes());
    b[8..].copy_from_slice(&g.data4);
    Some(island_core::tray_pins::guid_string(&b))
}

pub struct Todo {
    send: fn(Command),
    text: String,
    hovers: Hovers<Spot>,
    /// Ticked rows: task id, when, and whether `SetDone` went out.
    ticked: Vec<(String, Instant, bool)>,
    /// Last keystroke, for the caret's blink.
    typed: Instant,
}

impl Todo {
    pub fn new(send: fn(Command)) -> Todo {
        Todo { send, text: String::new(), hovers: Hovers::default(), ticked: Vec::new(), typed: Instant::now() }
    }

    fn spot_at(&self, l: &Layout, pt: (f32, f32)) -> Option<Spot> {
        if inside(pt, link_box(l.open)) {
            return Some(Spot::Open);
        }
        l.items.iter().find_map(|(r, item)| match item {
            Item::Row(i) if inside(pt, check_rect(*r)) => Some(Spot::Check(*i)),
            Item::Row(i) if inside(pt, *r) => Some(Spot::Row(*i)),
            _ => None,
        })
    }

    /// Sends `SetDone` for ticks whose animation is over (all of them when `all`).
    fn flush(&mut self, now: Instant, all: bool) {
        for (id, at, sent) in &mut self.ticked {
            if !*sent && (all || (now - *at).as_secs_f32() >= FILL + HOLD) {
                *sent = true;
                (self.send)(Command::Todo(Edit::SetDone { id: id.clone(), done: true }));
            }
        }
    }

    fn submit(&mut self) {
        let Some(id) = new_id() else { return };
        let edit = match todo::parse_quick(&self.text) {
            Quick::Task(typed) => {
                let p = todo::parse_task(&typed, now_secs(), crate::clock::local_offset(), crate::store::due_min());
                Edit::AddTask { id, group: TUGAS.into(), parent: None, title: p.title, due: p.due, priority: p.priority }
            }
            Quick::Note(title) => Edit::AddNote { id, group: CATATAN.into(), title, body: String::new() },
            Quick::Nothing => return,
        };
        (self.send)(Command::Todo(edit));
        self.text.clear();
    }

    fn push(&mut self, c: char) -> bool {
        if self.text.chars().count() >= TITLE_MAX {
            return false;
        }
        self.text.push(c);
        true
    }

    /// 0..1: how far a row's check circle has filled.
    fn fill(&self, id: &str, now: Instant) -> f32 {
        self.ticked.iter().find(|(t, ..)| t == id).map_or(0.0, |(_, at, _)| ease_out_cubic(((now - *at).as_secs_f32() / FILL).min(1.0)))
    }

    fn draw_input(&self, ui: &mut Ui, input: Rect) {
        let ir = ui.at(input);
        ui.canvas.rounded(ir, 6.0 * ui.scale, WHITE, 0.1 * ui.alpha, Some((ACCENT, 0.8 * ui.alpha)));
        ui.canvas.focus_ring(ir, 6.0 * ui.scale, ACCENT, ui.alpha);
        let text_r = (input.0 + 10.0, input.1, input.2 - 14.0, input.3);
        let caret_lit = caret_on(ui.now.saturating_duration_since(self.typed));
        if self.text.is_empty() {
            ui.label("Tambah to-do…", Font::Body, text_r, false, 0.55);
            if caret_lit {
                ui.label("|", Font::Body, (text_r.0 - 3.0, text_r.1, text_r.2, text_r.3), false, 0.95);
            }
            return;
        }
        // What the line will set ("Besok 14.00 · Prioritas tinggi") sits at the field's right end.
        let mut text_r = text_r;
        if let Quick::Task(typed) = todo::parse_quick(&self.text) {
            let (now, offset) = (now_secs(), crate::clock::local_offset());
            if let Some(chip) = todo::quick_chip(&todo::parse_task(&typed, now, offset, crate::store::due_min()), now, offset) {
                let w = ui.canvas.measure(&chip, CHIP) / ui.scale;
                let chip_r = ui.at((text_r.2 - w, input.1, text_r.2, input.3));
                ui.canvas.text_in(&chip, CHIP, chip_r, true, ACCENT, ui.alpha);
                text_r.2 = (text_r.2 - w - 8.0).max(text_r.0 + 40.0);
            }
        }
        // The end of what was typed stays in view, the caret after it.
        let room = (text_r.2 - text_r.0) * ui.scale;
        let mut shown = self.text.as_str();
        while ui.canvas.measure(shown, Font::Body) > room {
            let mut it = shown.chars();
            it.next();
            shown = it.as_str();
        }
        ui.label(shown, Font::Body, text_r, false, 0.95);
        let caret = (text_r.0 + ui.canvas.measure(shown, Font::Body) / ui.scale).min(text_r.2);
        if caret_lit {
            ui.label("|", Font::Body, (caret, text_r.1, text_r.2 + 12.0, text_r.3), false, 0.95);
        }
    }

    fn draw_row(&self, ui: &mut Ui, r: Rect, i: usize, bucket: Bucket, t: &Task, (now, offset): (i64, i64)) {
        let at = ui.now;
        ui.hover_box(r, self.hovers.lit(Spot::Row(i), at));
        let (cx, cy) = (r.0 + 8.0 + RING, (r.1 + r.3) / 2.0);
        let center = ui.point(cx, cy);
        let s = ui.scale;
        let ring = ui.at((cx - RING, cy - RING, cx + RING, cy + RING));
        let lit = self.hovers.lit(Spot::Check(i), at).min(1.0);
        ui.canvas.rounded(ring, RING * s, WHITE, 0.08 * lit * ui.alpha, Some((WHITE, (0.55 + 0.3 * lit) * ui.alpha)));
        let fill = self.fill(&t.id, at);
        if fill > 0.0 {
            ui.canvas.circle(center, RING * s * fill, ACCENT, ui.alpha);
            ui.centered(CHECK, Font::Sized(Face::Icons, false, 100), (cx - RING, cy - RING, cx + RING, cy + RING), WHITE, fill);
        }
        let due = t.due.map(|d| todo::short_due(d, now, offset)).map(|d| if t.repeat == todo::Repeat::None { d } else { format!("{d} {}", todo::REPEAT_MARK) });
        let due_w = due.as_ref().map_or(0.0, |d| ui.canvas.measure(d, Font::Body) / s + 10.0);
        let title_a = if fill > 0.0 { 0.5 } else { 0.92 };
        ui.label(&t.title, Font::Body, (r.0 + CHECK_W, r.1, r.2 - 8.0 - due_w, r.3), false, title_a);
        if let Some(d) = due {
            let (rgb, a) = if bucket == Bucket::Overdue { (OVERDUE, 1.0) } else { (WHITE, crate::glass::text_alpha(0.6)) };
            let dr = ui.at((r.2 - 8.0 - due_w, r.1, r.2 - 8.0, r.3));
            ui.canvas.text_in(&d, Font::Body, dr, true, rgb, a * ui.alpha);
        }
    }
}

impl Page for Todo {
    fn id(&self) -> PageId {
        PageId::Todo
    }

    fn width(&self) -> f32 {
        WIDTH
    }

    fn height(&self, v: &Snapshot) -> f32 {
        page_layout(v).height
    }

    fn draw(&mut self, ui: &mut Ui, v: &Snapshot) {
        let l = page_layout(v);
        let rows = rows(v);
        ui.label("To-do hari ini", Font::Text, l.title, false, 0.95);
        if let Some(input) = l.input {
            self.draw_input(ui, input);
        }
        let clock = (now_secs(), crate::clock::local_offset());
        for (r, item) in &l.items {
            match *item {
                Item::Header(b) => ui.label(section(b), Font::Body, (r.0 + 6.0, r.1 + 4.0, r.2, r.3), false, 0.65),
                Item::Row(i) => {
                    if let Some((b, t)) = rows.as_ref().and_then(|rs| rs.get(i)) {
                        self.draw_row(ui, *r, i, *b, t, clock);
                    }
                }
            }
        }
        if let Some(m) = l.message {
            match (rows.is_some(), v.store_error) {
                (true, _) => ui.empty(m, "\u{E930}", "Tidak ada to-do hari ini"),
                // Two lines: the full sentence does not fit 320 DIP, and "mencoba lagi" must show.
                (false, true) => {
                    let mid = (m.1 + m.3) / 2.0;
                    ui.centered("Data catatan belum bisa dibuka", Font::Body, (m.0, m.1, m.2, mid), WHITE, 0.55);
                    ui.centered("Mencoba lagi…", Font::Body, (m.0, mid, m.2, m.3), WHITE, 0.4);
                }
                (false, false) => ui.centered("Notes & To-do belum siap", Font::Body, m, WHITE, 0.55),
            }
        }
        ui.link(l.open, "Buka Notes & To-do", self.hovers.lit(Spot::Open, ui.now));
    }

    fn hover(&mut self, pt: Option<(f32, f32)>, v: &Snapshot, now: Instant) -> bool {
        let spot = pt.and_then(|pt| self.spot_at(&page_layout(v), pt));
        self.hovers.set(spot, now)
    }

    fn down(&mut self, pt: (f32, f32), v: &Snapshot, _now: Instant) -> bool {
        self.hovers.pressed = self.spot_at(&page_layout(v), pt);
        false
    }

    fn up(&mut self, pt: (f32, f32), v: &Snapshot, now: Instant) -> Action {
        let spot = self.spot_at(&page_layout(v), pt);
        if spot != self.hovers.pressed.take() {
            return Action::None;
        }
        let id = |i: usize| rows(v).and_then(|rs| rs.get(i).map(|(_, t)| t.id.clone()));
        match spot {
            Some(Spot::Open) => Action::OpenTodo(None),
            Some(Spot::Row(i)) => id(i).map_or(Action::None, |id| Action::OpenTodo(Some(id))),
            Some(Spot::Check(i)) => {
                if let Some(id) = id(i).filter(|id| !self.ticked.iter().any(|(t, ..)| t == id)) {
                    self.ticked.push((id, now, false));
                }
                Action::None
            }
            None => Action::None,
        }
    }

    fn key(&mut self, vk: u32, v: &Snapshot, now: Instant) -> bool {
        self.typed = now;
        match vk {
            0x0D if v.board.is_some() => {
                self.submit();
                true
            }
            // Esc clears the box first, closes the popover on a second press.
            0x1B if !self.text.is_empty() => {
                self.text.clear();
                true
            }
            _ => false,
        }
    }

    fn char(&mut self, c: char, now: Instant) -> bool {
        self.typed = now;
        match c {
            '\u{8}' => self.text.pop().is_some(),
            '\u{16}' => {
                if let Some(t) = clipboard_text(HWND::default()) {
                    for ch in t.chars() {
                        if !self.push(ch) {
                            break;
                        }
                    }
                }
                true
            }
            c if !c.is_control() => self.push(c),
            _ => false,
        }
    }

    fn busy(&mut self, now: Instant) -> bool {
        self.flush(now, false);
        let hovering = self.hovers.busy(now);
        hovering || self.ticked.iter().any(|(_, _, sent)| !sent)
    }

    fn snapshot(&mut self, v: &Snapshot) -> bool {
        // A sent tick stays filled until the board shows the task done (or gone).
        let undone = |id: &str| v.board.as_ref().is_some_and(|b| b.tasks.iter().any(|t| t.id == id && t.done_at.is_none()));
        self.ticked.retain(|(id, _, sent)| !sent || undone(id));
        true
    }

    fn closed(&mut self) {
        self.flush(Instant::now(), true);
    }

    /// The quick-add caret blinks while the box shows.
    fn live_ms(&self, v: &Snapshot) -> Option<u32> {
        v.board.is_some().then_some(BLINK_MS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::sync::Arc;
    use std::time::Duration;

    thread_local! {
        static SENT: RefCell<Vec<Command>> = const { RefCell::new(Vec::new()) };
    }

    fn capture(c: Command) {
        SENT.with(|s| s.borrow_mut().push(c));
    }

    fn sent() -> Vec<Command> {
        SENT.with(|s| s.borrow_mut().drain(..).collect())
    }

    fn task(id: &str, due: Option<i64>) -> Task {
        Task {
            id: id.into(),
            group: TUGAS.into(),
            parent: None,
            title: "Contoh".into(),
            description: String::new(),
            due,
            priority: todo::Priority::None,
            done_at: None,
            created_at: 1,
            updated_at: 1,
            deleted_at: None,
            repeat: todo::Repeat::None,
        }
    }

    fn snap(tasks: Vec<Task>) -> Snapshot {
        Snapshot { board: Some(Arc::new(todo::Board { tasks, ..Default::default() })), ..Snapshot::default() }
    }

    fn mid(r: Rect) -> (f32, f32) {
        ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0)
    }

    fn row_rect(l: &Layout, n: usize) -> Rect {
        l.items.iter().find(|(_, i)| *i == Item::Row(n)).unwrap().0
    }

    #[test]
    fn one_header_per_section() {
        use Bucket::*;
        let l = layout(Some(&[Overdue, Overdue, Today, Undated]));
        let kinds: Vec<Item> = l.items.iter().map(|(_, i)| *i).collect();
        let want = [Item::Header(Overdue), Item::Row(0), Item::Row(1), Item::Header(Today), Item::Row(2), Item::Header(Undated), Item::Row(3)];
        assert_eq!(kinds, want);
        assert!(l.input.is_some() && l.message.is_none());
    }

    #[test]
    fn eight_rows_in_three_sections_do_not_overlap() {
        use Bucket::*;
        let l = layout(Some(&[Overdue, Overdue, Overdue, Today, Today, Today, Undated, Undated]));
        let mut last = l.input.unwrap().3;
        for (r, _) in &l.items {
            assert!(r.1 >= last && r.3 > r.1, "{r:?} overlaps {last}");
            last = r.3;
        }
        assert!(l.open.1 >= last && l.open.3 <= l.height - PAD + 0.01);
        assert!(l.height < 500.0);
    }

    #[test]
    fn empty_and_not_ready() {
        let empty = layout(Some(&[]));
        assert!(empty.input.is_some() && empty.message.is_some() && empty.items.is_empty());
        let none = layout(None);
        assert!(none.input.is_none() && none.message.is_some());
    }

    #[test]
    fn tick_sends_done_once_after_the_fill() {
        let id = "{00000000-0000-0000-0000-0000000000AA}";
        let v = snap(vec![task(id, None)]);
        let mut p = Todo::new(capture);
        let at = mid(check_rect(row_rect(&page_layout(&v), 0)));
        let t0 = Instant::now();
        p.down(at, &v, t0);
        assert!(matches!(p.up(at, &v, t0), Action::None));
        assert!(p.busy(t0) && sent().is_empty());
        p.busy(t0 + Duration::from_millis(400));
        p.busy(t0 + Duration::from_millis(500));
        assert_eq!(sent(), vec![Command::Todo(Edit::SetDone { id: id.into(), done: true })]);
        p.closed();
        assert!(sent().is_empty());
    }

    #[test]
    fn row_and_button_open_the_window() {
        let id = "{00000000-0000-0000-0000-0000000000BB}";
        let v = snap(vec![task(id, Some(now_secs() - 60))]);
        let mut p = Todo::new(capture);
        let l = page_layout(&v);
        let at = mid(row_rect(&l, 0));
        p.down(at, &v, Instant::now());
        assert!(matches!(p.up(at, &v, Instant::now()), Action::OpenTodo(Some(ref x)) if x == id));
        let at = mid(l.open);
        p.down(at, &v, Instant::now());
        assert!(matches!(p.up(at, &v, Instant::now()), Action::OpenTodo(None)));
    }

    #[test]
    fn enter_adds_a_task_and_hash_a_note() {
        let v = snap(vec![]);
        let mut p = Todo::new(capture);
        let now = Instant::now();
        "Beli susu".chars().for_each(|c| assert!(p.char(c, now)));
        assert!(p.key(0x0D, &v, now));
        "#ide".chars().for_each(|c| assert!(p.char(c, now)));
        assert!(p.key(0x0D, &v, now));
        match &sent()[..] {
            [Command::Todo(Edit::AddTask { id, group, title, due: None, parent: None, .. }), Command::Todo(Edit::AddNote { id: n, group: g, title: nt, .. })] => {
                assert!(todo::is_id(id) && todo::is_id(n) && id != n);
                assert_eq!((group.as_str(), title.as_str(), g.as_str(), nt.as_str()), (TUGAS, "Beli susu", CATATAN, "ide"));
            }
            other => panic!("unexpected {} commands", other.len()),
        }
        assert!(p.text.is_empty());
    }

    #[test]
    fn quick_add_reads_the_deadline_and_priority() {
        let v = snap(vec![]);
        let mut p = Todo::new(capture);
        let now = Instant::now();
        "beli susu besok 14.00 !tinggi".chars().for_each(|c| assert!(p.char(c, now)));
        assert!(p.key(0x0D, &v, now));
        match &sent()[..] {
            [Command::Todo(Edit::AddTask { title, due: Some(due), priority: todo::Priority::High, .. })] => {
                assert_eq!(title, "beli susu");
                let (.., hh, mm) = todo::local_parts(*due, crate::clock::local_offset());
                assert_eq!((hh, mm), (14, 0));
                assert!(*due > now_secs());
            }
            other => panic!("unexpected {} commands", other.len()),
        }
    }
}
