//! Notes page: the pinned notes (at most six) and the way into the Notes window. Note text is
//! drawn here only, never logged.

use super::ui::{link_box, Hovers, Ui, WHITE};
use super::{Action, Page, PageId};
use crate::canvas::{Face, Font};
use crate::notes_window::first_line;
use crate::system::Snapshot;
use island_core::bar::Rgb;
use island_core::control_layout::{Rect, PAD};
use island_core::todo::{self, Board, Note};
use std::time::Instant;

const WIDTH: f32 = 320.0;
const TITLE: f32 = 24.0;
const ROW: f32 = 44.0;
const MESSAGE: f32 = 40.0;
const LINK: f32 = 30.0;
const GAP: f32 = 6.0;
const MAX: usize = 6;
const PIN_W: f32 = 32.0;
/// The Notes window's filled pin and its orange, in the glyph column where the to-do rows have their check.
const PIN: &str = "\u{E840}";
const PIN_COLOR: Rgb = Rgb(255, 159, 10);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Spot {
    Row(usize),
    Open,
}

struct Layout {
    title: Rect,
    rows: Vec<Rect>,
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

/// `count`: pinned notes shown; None while the board isn't loaded.
fn layout(count: Option<usize>) -> Layout {
    let mut y = PAD;
    let title = next(&mut y, TITLE, GAP);
    let (mut rows, mut message) = (Vec::new(), None);
    match count {
        None | Some(0) => message = Some(next(&mut y, MESSAGE, GAP)),
        Some(n) => {
            rows = (0..n).map(|_| next(&mut y, ROW, 0.0)).collect();
            y += GAP;
        }
    }
    let open = next(&mut y, LINK, 0.0);
    Layout { title, rows, message, open, height: y + PAD }
}

/// The pinned live notes, most recently changed first, at most `MAX`.
fn pinned(b: &Board) -> Vec<&Note> {
    todo::notes_in(b, None, "").into_iter().take_while(|n| n.pinned).take(MAX).collect()
}

fn notes(v: &Snapshot) -> Option<Vec<&Note>> {
    v.board.as_deref().map(pinned)
}

fn page_layout(v: &Snapshot) -> Layout {
    layout(notes(v).map(|n| n.len()))
}

fn inside(pt: (f32, f32), r: Rect) -> bool {
    pt.0 >= r.0 && pt.0 < r.2 && pt.1 >= r.1 && pt.1 < r.3
}

#[derive(Default)]
pub struct Notes {
    hovers: Hovers<Spot>,
}

impl Notes {
    fn spot_at(&self, l: &Layout, pt: (f32, f32)) -> Option<Spot> {
        if inside(pt, link_box(l.open)) {
            return Some(Spot::Open);
        }
        l.rows.iter().position(|r| inside(pt, *r)).map(Spot::Row)
    }

    fn draw_row(&self, ui: &mut Ui, r: Rect, i: usize, n: &Note) {
        ui.hover_box(r, self.hovers.lit(Spot::Row(i), ui.now));
        let mid = (r.1 + r.3) / 2.0;
        ui.centered(PIN, Font::Sized(Face::Icons, false, 100), (r.0, r.1, r.0 + PIN_W, r.3), PIN_COLOR, 1.0);
        let title = if n.title.is_empty() { "Catatan baru" } else { n.title.as_str() };
        let x = (r.0 + PIN_W, r.2 - 8.0);
        ui.label(title, Font::Body, (x.0, mid - 17.0, x.1, mid), false, 0.92);
        ui.label(first_line(&n.body), Font::Body, (x.0, mid, x.1, mid + 16.0), false, 0.55);
    }
}

impl Page for Notes {
    fn id(&self) -> PageId {
        PageId::Notes
    }

    fn width(&self) -> f32 {
        WIDTH
    }

    fn height(&self, v: &Snapshot) -> f32 {
        page_layout(v).height
    }

    fn draw(&mut self, ui: &mut Ui, v: &Snapshot) {
        let l = page_layout(v);
        let notes = notes(v);
        ui.label("Catatan", Font::Text, l.title, false, 0.95);
        if let Some(ns) = &notes {
            for (i, (r, n)) in l.rows.iter().zip(ns).enumerate() {
                self.draw_row(ui, *r, i, n);
            }
        }
        if let Some(m) = l.message {
            match (notes.is_some(), v.store_error) {
                (true, _) => ui.empty(m, PIN, "Belum ada catatan yang disematkan"),
                // Two lines, as on the to-do page: the full sentence does not fit 320 DIP.
                (false, true) => {
                    let mid = (m.1 + m.3) / 2.0;
                    ui.centered("Data catatan belum bisa dibuka", Font::Body, (m.0, m.1, m.2, mid), WHITE, 0.55);
                    ui.centered("Mencoba lagi…", Font::Body, (m.0, mid, m.2, m.3), WHITE, 0.4);
                }
                (false, false) => ui.centered("Catatan belum siap", Font::Body, m, WHITE, 0.55),
            }
        }
        ui.link(l.open, "Buka Catatan", self.hovers.lit(Spot::Open, ui.now));
    }

    fn hover(&mut self, pt: Option<(f32, f32)>, v: &Snapshot, now: Instant) -> bool {
        let spot = pt.and_then(|pt| self.spot_at(&page_layout(v), pt));
        self.hovers.set(spot, now)
    }

    fn down(&mut self, pt: (f32, f32), v: &Snapshot, _now: Instant) -> bool {
        self.hovers.pressed = self.spot_at(&page_layout(v), pt);
        false
    }

    fn up(&mut self, pt: (f32, f32), v: &Snapshot, _now: Instant) -> Action {
        let spot = self.spot_at(&page_layout(v), pt);
        if spot != self.hovers.pressed.take() {
            return Action::None;
        }
        match spot {
            Some(Spot::Open) => Action::OpenNotes,
            // The Notes window's focus finds a note by its id and shows it in the notes.
            Some(Spot::Row(i)) => notes(v).and_then(|ns| ns.get(i).map(|n| n.id.clone())).map_or(Action::None, |id| Action::OpenTodo(Some(id))),
            None => Action::None,
        }
    }

    fn busy(&mut self, now: Instant) -> bool {
        self.hovers.busy(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn note(id: &str, pinned: bool, updated_at: i64, deleted: bool) -> Note {
        Note {
            id: id.into(),
            group: crate::store::CATATAN.into(),
            title: String::new(),
            body: String::new(),
            pinned,
            created_at: 1,
            updated_at,
            deleted_at: deleted.then_some(5),
        }
    }

    fn snap(notes: Vec<Note>) -> Snapshot {
        Snapshot { board: Some(Arc::new(Board { notes, ..Default::default() })), ..Snapshot::default() }
    }

    fn mid(r: Rect) -> (f32, f32) {
        ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0)
    }

    #[test]
    fn only_live_pinned_notes_newest_first_at_most_six() {
        let mut ns = vec![note("a", false, 9, false), note("b", true, 2, false), note("c", true, 3, true), note("d", true, 4, false)];
        let b = Board { notes: ns.clone(), ..Default::default() };
        let ids: Vec<&str> = pinned(&b).iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["d", "b"]);
        ns = (0..9).map(|i| note(&i.to_string(), true, i, false)).collect();
        assert_eq!(pinned(&Board { notes: ns, ..Default::default() }).len(), MAX);
    }

    #[test]
    fn rows_do_not_overlap_and_empty_shows_a_message() {
        let l = layout(Some(MAX));
        let mut last = l.title.3;
        for r in &l.rows {
            assert!(r.1 >= last && r.3 > r.1, "{r:?} overlaps {last}");
            last = r.3;
        }
        assert!(l.message.is_none() && l.open.1 >= last && l.open.3 <= l.height - PAD + 0.01);
        assert!(l.height < 500.0);
        for l in [layout(Some(0)), layout(None)] {
            assert!(l.rows.is_empty() && l.message.is_some());
        }
    }

    #[test]
    fn row_and_link_open_the_window() {
        let id = "{00000000-0000-0000-0000-0000000000CC}";
        let v = snap(vec![note(id, true, 1, false)]);
        let mut p = Notes::default();
        let l = page_layout(&v);
        let at = mid(l.rows[0]);
        p.down(at, &v, Instant::now());
        assert!(matches!(p.up(at, &v, Instant::now()), Action::OpenTodo(Some(ref x)) if x == id));
        let at = mid(l.open);
        p.down(at, &v, Instant::now());
        assert!(matches!(p.up(at, &v, Instant::now()), Action::OpenNotes));
    }
}
