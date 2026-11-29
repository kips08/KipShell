//! To-do page: today's to-dos and a quick add (placeholder; Task 6 fills it).

use super::ui::Ui;
use super::{Action, Page, PageId};
use crate::canvas::Font;
use crate::system::Snapshot;
use island_core::control_layout::{column, Rect};
use std::time::Instant;

const WIDTH: f32 = 300.0;

fn layout() -> (Vec<Rect>, f32) {
    column(WIDTH, &[24.0], 6.0)
}

pub struct Todo;

impl Page for Todo {
    fn id(&self) -> PageId {
        PageId::Todo
    }

    fn width(&self) -> f32 {
        WIDTH
    }

    fn height(&self, _v: &Snapshot) -> f32 {
        layout().1
    }

    fn draw(&mut self, ui: &mut Ui, _v: &Snapshot) {
        ui.label("To-do hari ini", Font::Text, layout().0[0], false, 0.95);
    }

    fn hover(&mut self, _pt: Option<(f32, f32)>, _v: &Snapshot, _now: Instant) -> bool {
        false
    }

    fn up(&mut self, _pt: (f32, f32), _v: &Snapshot, _now: Instant) -> Action {
        Action::None
    }

    fn busy(&mut self, _now: Instant) -> bool {
        false
    }
}
