//! CPU/RAM page: one minute of each as a graph with the value now, and Task Manager.

use super::ui::{link_box, Hovers, Ui};
use super::{Action, Page, PageId};
use crate::canvas::Font;
use crate::system::Snapshot;
use island_core::control_layout::{column, contains, Rect};
use island_core::status::percent_text;
use std::time::Instant;

const WIDTH: f32 = 300.0;

/// CPU label, CPU graph, RAM label, RAM graph, link.
fn layout() -> (Vec<Rect>, f32) {
    column(WIDTH, &[20.0, 56.0, 20.0, 56.0, 30.0], 6.0)
}

#[derive(Default)]
pub struct Usage {
    hovers: Hovers<()>,
}

impl Page for Usage {
    fn id(&self) -> PageId {
        PageId::Usage
    }

    fn width(&self) -> f32 {
        WIDTH
    }

    fn height(&self, _v: &Snapshot) -> f32 {
        layout().1
    }

    fn draw(&mut self, ui: &mut Ui, v: &Snapshot) {
        let (rows, _) = layout();
        for (n, (caption, value, history)) in [("CPU", v.cpu, &v.cpu_history), ("RAM", v.ram, &v.ram_history)].into_iter().enumerate() {
            let label = rows[2 * n];
            ui.label(caption, Font::Text, label, false, 0.95);
            ui.label(&value.map(percent_text).unwrap_or_else(|| "–".to_owned()), Font::Body, label, true, 0.75);
            ui.graph(rows[2 * n + 1], history);
        }
        ui.link(rows[4], "Buka Task Manager", self.hovers.lit((), ui.now));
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
            Action::Run("taskmgr.exe")
        } else {
            Action::None
        }
    }

    fn busy(&mut self, now: Instant) -> bool {
        self.hovers.busy(now)
    }
}
