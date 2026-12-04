//! Kalender: this month's name in red caps over a Monday-first grid, today in a red circle.

use super::Widget;
use crate::canvas::Font;
use crate::popover::ui::{Ui, WHITE};
use crate::system::Snapshot;
use island_core::calendar::{grid, MONTHS};
use island_core::control_layout::Rect;
use island_core::sequoia::{LABEL, RED, SECONDARY, TERTIARY};
use island_core::widgets::{Kind, SMALL};
use std::time::Instant;

const EDGE: f32 = 14.0;
const HEADER: Rect = (EDGE + 4.0, 12.0, SMALL - EDGE, 30.0);
const INITIALS: [&str; 7] = ["S", "S", "R", "K", "J", "S", "M"];
const INITIALS_Y: (f32, f32) = (32.0, 46.0);
const GRID_TOP: f32 = 48.0;
const ROW: f32 = (SMALL - 10.0 - GRID_TOP) / 6.0;
const TODAY_RADIUS: f32 = 8.5;

pub struct Calendar;

/// Column `c` (0 = Monday) between `top` and `bottom`.
fn cell(c: usize, top: f32, bottom: f32) -> Rect {
    let w = (SMALL - 2.0 * EDGE) / 7.0;
    (EDGE + c as f32 * w, top, EDGE + (c + 1) as f32 * w, bottom)
}

/// Milliseconds from the local time to the next midnight.
fn to_midnight((h, m, s, ms): (u32, u32, u32, u32)) -> u32 {
    86_400_000 - (((h * 60 + m) * 60 + s) * 1000 + ms).min(86_399_999)
}

impl Widget for Calendar {
    fn kind(&self) -> Kind {
        Kind::Calendar
    }

    fn size(&self) -> (f32, f32) {
        (SMALL, SMALL)
    }

    fn draw(&mut self, ui: &mut Ui, _snap: &Snapshot, _now: Instant) {
        let (y, m, d) = crate::clock::today();
        let hr = ui.at(HEADER);
        ui.canvas.text_in(&MONTHS[m as usize - 1].to_uppercase(), Font::Value, hr, false, RED, ui.alpha);
        for (c, initial) in INITIALS.iter().enumerate() {
            ui.centered(initial, Font::Small, cell(c, INITIALS_Y.0, INITIALS_Y.1), WHITE, SECONDARY);
        }
        let s = ui.scale;
        for (i, (day, current)) in grid(y, m).into_iter().enumerate() {
            let top = GRID_TOP + (i / 7) as f32 * ROW;
            let r = cell(i % 7, top, top + ROW);
            let today = current && day == d;
            if today {
                let p = ui.at(r);
                ui.canvas.circle(((p.0 + p.2) / 2.0, (p.1 + p.3) / 2.0), TODAY_RADIUS * s, RED, ui.alpha);
            }
            let alpha = if today { 1.0 } else if current { LABEL } else { TERTIARY };
            ui.centered(&day.to_string(), Font::Small, r, WHITE, alpha);
        }
    }

    fn snapshot(&mut self, _snap: &Snapshot) -> bool {
        false
    }

    fn live_ms(&self, _snap: &Snapshot) -> Option<u32> {
        // A little past midnight, so `today` has already moved on.
        Some(to_midnight(crate::clock::time()) + 500)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_midnight_counts_the_rest_of_the_day() {
        assert_eq!(to_midnight((0, 0, 0, 0)), 86_400_000);
        assert_eq!(to_midnight((23, 59, 59, 0)), 1000);
        assert_eq!(to_midnight((12, 0, 0, 0)), 43_200_000);
    }

    #[test]
    fn six_rows_fit_the_panel() {
        assert!(GRID_TOP + 6.0 * ROW <= SMALL - 10.0 + 0.01);
        assert!(ROW >= 2.0 * TODAY_RADIUS, "today's circle stays inside its row");
    }
}
