//! Pengingat: the open to-do count and the next few to-dos (overdue, today, then undated). A click
//! on the header opens the To-do window.

use super::Widget;
use crate::canvas::{Face, Font};
use crate::popover::ui::{Ui, WHITE};
use crate::system::Snapshot;
use island_core::control_layout::{contains, Rect};
use island_core::sequoia::{GRAY, ORANGE, RED, SECONDARY};
use island_core::todo::{self, Board, Bucket};
use island_core::widgets::{Kind, PAD, SMALL};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const HEADER: Rect = (PAD, 10.0, SMALL - PAD, 44.0);
const COUNT: Font = Font::Sized(Face::Display, true, 240);
const ROWS: usize = 4;
const ROW_TOP: f32 = 50.0;
const ROW: f32 = 26.0;
const RING: f32 = 5.0;

#[derive(Default)]
pub struct Reminders {
    /// The board and store error last drawn: a redraw only when they change.
    seen: (Option<Arc<Board>>, bool),
}

impl Reminders {
    pub fn new() -> Reminders {
        Reminders::default()
    }
}

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl Widget for Reminders {
    fn kind(&self) -> Kind {
        Kind::Reminders
    }

    fn size(&self) -> (f32, f32) {
        (SMALL, SMALL)
    }

    fn draw(&mut self, ui: &mut Ui, snap: &Snapshot, _now: Instant) {
        let hr = ui.at((HEADER.0, HEADER.1 + 8.0, HEADER.2, HEADER.3));
        ui.canvas.text_in("Pengingat", Font::Value, hr, false, ORANGE, ui.alpha);
        let body = (PAD, ROW_TOP, SMALL - PAD, SMALL - PAD);
        if snap.store_error {
            return ui.centered("Gagal memuat", Font::Title, body, WHITE, SECONDARY);
        }
        let Some(b) = snap.board.as_ref() else { return };
        let (now, offset) = (unix_now(), crate::clock::local_offset());
        let rows = todo::popup_rows(b, now, offset);
        // The count is of the list below (overdue, today, undated), not of future to-dos too.
        let cr = ui.at(HEADER);
        ui.canvas.text_in(&todo::popup_count(b, now, offset).to_string(), COUNT, cr, true, ORANGE, ui.alpha);
        if rows.is_empty() {
            return ui.centered("Tidak ada pengingat", Font::Title, body, WHITE, SECONDARY);
        }
        let s = ui.scale;
        for (i, (bucket, t)) in rows.into_iter().take(ROWS).enumerate() {
            let top = ROW_TOP + i as f32 * ROW;
            let rgb = match bucket {
                Bucket::Overdue => RED,
                Bucket::Today => ORANGE,
                _ => GRAY,
            };
            let c = ui.point(PAD + RING, top + ROW / 2.0);
            ui.canvas.circle_outline(c, RING * s, rgb, ui.alpha, 1.5 * s);
            ui.label(&t.title, Font::Body, (PAD + 2.0 * RING + 8.0, top + 5.0, SMALL - PAD, top + ROW), false, 0.92);
        }
    }

    fn snapshot(&mut self, snap: &Snapshot) -> bool {
        let same = self.seen.1 == snap.store_error
            && match (&self.seen.0, &snap.board) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            };
        self.seen = (snap.board.clone(), snap.store_error);
        !same
    }

    fn live_ms(&self, _snap: &Snapshot) -> Option<u32> {
        // A to-do moves from today to overdue as time passes.
        Some(60_000)
    }

    fn todo_at(&self, (x, y): (f32, f32)) -> bool {
        contains(HEADER, x, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redraws_only_when_the_board_or_error_changes() {
        let mut r = Reminders::new();
        let snap = Snapshot { board: Some(Arc::new(Board::default())), ..Default::default() };
        assert!(r.snapshot(&snap));
        assert!(!r.snapshot(&snap), "the same board leaves the widget alone");
        assert!(r.snapshot(&Snapshot { store_error: true, ..snap.clone() }));
        assert!(r.snapshot(&Snapshot { board: Some(Arc::new(Board::default())), ..Default::default() }), "a new board redraws");
    }

    #[test]
    fn only_the_header_opens_the_todo_window() {
        let r = Reminders::new();
        assert!(r.todo_at((PAD + 10.0, 20.0)));
        assert!(!r.todo_at((PAD + 10.0, ROW_TOP + 10.0)));
    }
}
