//! Battery page: the percent, charging or time left, the battery's wear, and a link to battery settings.

use super::ui::{link_box, Hovers, Ui, WHITE};
use super::{Action, Page, PageId};
use crate::canvas::{Face, Font};
use crate::system::Snapshot;
use island_core::control_layout::{column, contains, Rect};
use island_core::status::{battery_health, time_left};
use std::time::Instant;

const WIDTH: f32 = 260.0;
const BIG: Font = Font::Sized(Face::Display, true, 300);

fn layout() -> (Vec<Rect>, f32) {
    column(WIDTH, &[20.0, 40.0, 18.0, 18.0, 30.0], 6.0)
}

pub struct Battery {
    hovers: Hovers<()>,
    /// "Kondisi 92% · 312 siklus", read once per open.
    health: Option<String>,
}

impl Battery {
    pub fn new() -> Battery {
        let health = crate::system::battery::capacity().and_then(|(design, full, cycles)| battery_health(design, full, cycles));
        Battery { hovers: Hovers::default(), health }
    }
}

/// "Mengisi daya", "Terisi penuh", the time left, or plain "Memakai baterai".
fn status(percent: u8, charging: bool, secs: Option<u32>) -> String {
    match (charging, secs) {
        (true, _) if percent >= 100 => "Terisi penuh".into(),
        (true, _) => "Mengisi daya".into(),
        (false, Some(s)) => time_left(s),
        (false, None) => "Memakai baterai".into(),
    }
}

impl Page for Battery {
    fn id(&self) -> PageId {
        PageId::Battery
    }

    fn width(&self) -> f32 {
        WIDTH
    }

    fn height(&self, _v: &Snapshot) -> f32 {
        layout().1
    }

    fn draw(&mut self, ui: &mut Ui, v: &Snapshot) {
        let (rows, _) = layout();
        ui.label("Baterai", Font::Text, rows[0], false, 0.95);
        match v.battery {
            Some((percent, charging)) => {
                ui.label(&format!("{percent}%"), BIG, rows[1], false, 1.0);
                let g = rows[1];
                let b = ui.at((g.2 - 36.0, g.1, g.2, g.3));
                ui.canvas.battery(b, percent, charging, WHITE, 0.9 * ui.alpha);
                ui.label(&status(percent, charging, v.battery_secs), Font::Body, rows[2], false, 0.65);
                if let Some(h) = &self.health {
                    ui.label(h, Font::Body, rows[3], false, 0.65);
                }
            }
            None => ui.label("Tidak ada baterai", Font::Body, rows[1], false, 0.6),
        }
        ui.link(rows[4], "Pengaturan baterai…", self.hovers.lit((), ui.now));
    }

    fn hover(&mut self, pt: Option<(f32, f32)>, _v: &Snapshot, now: Instant) -> bool {
        let on = pt.is_some_and(|(x, y)| contains(link_box(layout().0[4]), x, y));
        self.hovers.set(on.then_some(()), now)
    }

    fn down(&mut self, (x, y): (f32, f32), _v: &Snapshot, _now: Instant) -> bool {
        self.hovers.pressed = contains(link_box(layout().0[4]), x, y).then_some(());
        false
    }

    fn up(&mut self, (x, y): (f32, f32), _v: &Snapshot, _now: Instant) -> Action {
        let pressed = self.hovers.pressed.take().is_some();
        if pressed && contains(link_box(layout().0[4]), x, y) {
            Action::Uri("ms-settings:batterysaver")
        } else {
            Action::None
        }
    }

    fn busy(&mut self, now: Instant) -> bool {
        self.hovers.busy(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_texts() {
        assert_eq!(status(100, true, None), "Terisi penuh");
        assert_eq!(status(40, true, Some(100)), "Mengisi daya");
        assert_eq!(status(40, false, Some(42 * 60)), "Sisa ±42 mnt");
        assert_eq!(status(40, false, None), "Memakai baterai");
    }
}
