//! Jam: an analog clock face with numerals, minute ticks and an orange second hand.

use super::Widget;
use crate::canvas::{Face, Font};
use crate::popover::ui::{Ui, WHITE};
use crate::system::Snapshot;
use island_core::sequoia::{LABEL, ORANGE, TERTIARY};
use island_core::widgets::{hand_angles, Kind, SMALL};
use std::time::Instant;

const CENTER: f32 = SMALL / 2.0;
/// The face's radius: inset 12 from the panel's edge.
const FACE: f32 = CENTER - 12.0;
const NUMERALS: f32 = FACE - 16.0;
const NUMERAL_FONT: Font = Font::Sized(Face::Display, true, 130);
/// Hand lengths and widths (DIP).
const HOUR: (f32, f32) = (34.0, 4.0);
const MINUTE: (f32, f32) = (52.0, 3.0);
const SECOND: (f32, f32) = (58.0, 1.5);
/// The second hand runs this far past the centre.
const TAIL: f32 = 12.0;

pub struct Clock;

/// The point `r` from the centre at `angle` (clockwise radians from 12 o'clock), panel DIP.
fn at(angle: f32, r: f32) -> (f32, f32) {
    (CENTER + r * angle.sin(), CENTER - r * angle.cos())
}

/// A hand from `from` to `to` with round ends.
fn hand(ui: &mut Ui, from: (f32, f32), to: (f32, f32), width: f32, rgb: island_core::bar::Rgb) {
    let (a, b, w) = (ui.point(from.0, from.1), ui.point(to.0, to.1), width * ui.scale);
    ui.canvas.line(a, b, rgb, ui.alpha, w);
    // Direct2D lines end flat; a dot on each end rounds them.
    ui.canvas.circle(a, w / 2.0, rgb, ui.alpha);
    ui.canvas.circle(b, w / 2.0, rgb, ui.alpha);
}

impl Widget for Clock {
    fn kind(&self) -> Kind {
        Kind::Clock
    }

    fn size(&self) -> (f32, f32) {
        (SMALL, SMALL)
    }

    fn draw(&mut self, ui: &mut Ui, _snap: &Snapshot, _now: Instant) {
        let s = ui.scale;
        let c = ui.point(CENTER, CENTER);
        ui.canvas.circle(c, FACE * s, WHITE, 0.08 * ui.alpha);
        ui.canvas.circle_outline(c, FACE * s, WHITE, 0.08 * ui.alpha, s);
        for i in 0..60 {
            if i % 5 == 0 {
                continue;
            }
            let angle = i as f32 * std::f32::consts::TAU / 60.0;
            let (a, b) = (at(angle, FACE - 4.0), at(angle, FACE - 8.0));
            ui.canvas.line(ui.point(a.0, a.1), ui.point(b.0, b.1), WHITE, TERTIARY * ui.alpha, s);
        }
        for n in 1..=12 {
            let (x, y) = at(n as f32 * std::f32::consts::TAU / 12.0, NUMERALS);
            ui.centered(&n.to_string(), NUMERAL_FONT, (x - 12.0, y - 10.0, x + 12.0, y + 10.0), WHITE, LABEL);
        }
        let (h, m, sec, _) = crate::clock::time();
        let (ha, ma, sa) = hand_angles(h, m, sec);
        let mid = (CENTER, CENTER);
        hand(ui, mid, at(ha, HOUR.0), HOUR.1, WHITE);
        hand(ui, mid, at(ma, MINUTE.0), MINUTE.1, WHITE);
        hand(ui, at(sa, -TAIL), at(sa, SECOND.0), SECOND.1, ORANGE);
        ui.canvas.circle(c, 4.5 * s, WHITE, ui.alpha);
        ui.canvas.circle(c, 2.0 * s, ORANGE, ui.alpha);
    }

    fn snapshot(&mut self, _snap: &Snapshot) -> bool {
        false
    }

    fn live_ms(&self, _snap: &Snapshot) -> Option<u32> {
        // Just past the next whole second, so the hand never lands a second late.
        Some(1000 - crate::clock::time().3 + 15)
    }
}
