//! Sound page: volume slider with a mute button, the output list, and a link to sound settings.

use super::control::SoundWishes;
use super::ui::{link_box, Hovers, Ui, ACCENT, CHECK};
use super::{Action, Page, PageId};
use crate::canvas::Font;
use crate::system::{Command, Snapshot};
use island_core::control_layout::{column, contains, slider_value, Rect, SLIDER};
use island_core::status::volume_glyph;
use std::time::Instant;

const WIDTH: f32 = 300.0;
const ROW: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Spot {
    Mute,
    Volume,
    Output(usize),
    Link,
}

pub struct Sound {
    send: fn(Command),
    wishes: SoundWishes,
    hovers: Hovers<Spot>,
    dragging: bool,
}

/// Title, slider, "Output", one row per output, link.
fn layout(outputs: usize) -> (Vec<Rect>, f32) {
    let mut heights = vec![20.0, SLIDER, 18.0];
    heights.extend(std::iter::repeat_n(ROW, outputs));
    heights.push(30.0);
    column(WIDTH, &heights, 6.0)
}

impl Sound {
    pub fn new(send: fn(Command)) -> Sound {
        Sound { send, wishes: SoundWishes::default(), hovers: Hovers::default(), dragging: false }
    }

    fn view(&self, v: &Snapshot) -> Snapshot {
        let mut s = v.clone();
        self.wishes.apply(&mut s);
        s
    }

    fn spot_at(&self, v: &Snapshot, x: f32, y: f32) -> Option<Spot> {
        let (rows, _) = layout(v.outputs.len());
        let slider = rows[1];
        if v.volume.is_some() && contains(slider, x, y) {
            return Some(if x < slider.0 + SLIDER { Spot::Mute } else { Spot::Volume });
        }
        if contains(link_box(rows[rows.len() - 1]), x, y) {
            return Some(Spot::Link);
        }
        rows[3..rows.len() - 1].iter().position(|r| contains(*r, x, y)).map(Spot::Output)
    }

    fn set_volume(&mut self, v: &Snapshot, x: f32) {
        let value = slider_value(layout(v.outputs.len()).0[1], x);
        self.wishes.volume = Some((value, Instant::now()));
        (self.send)(Command::SetVolume(value));
    }
}

impl Page for Sound {
    fn id(&self) -> PageId {
        PageId::Sound
    }

    fn width(&self) -> f32 {
        WIDTH
    }

    fn height(&self, v: &Snapshot) -> f32 {
        layout(v.outputs.len()).1
    }

    fn draw(&mut self, ui: &mut Ui, v: &Snapshot) {
        let v = self.view(v);
        let now = ui.now;
        let (rows, _) = layout(v.outputs.len());
        ui.label("Suara", Font::Text, rows[0], false, 0.95);
        match v.volume {
            Some((level, muted)) => {
                let shown = if muted { 0.0 } else { level };
                ui.slider(rows[1], shown, &volume_glyph(level, muted).to_string(), self.hovers.lit(Spot::Mute, now).min(1.0));
            }
            None => ui.label("Tidak ada output suara", Font::Body, rows[1], false, 0.6),
        }
        ui.label("Output", Font::Body, rows[2], false, 0.55);
        for (i, r) in rows[3..rows.len() - 1].iter().enumerate() {
            ui.hover_box(*r, self.hovers.lit(Spot::Output(i), now));
            let (_, name, default) = &v.outputs[i];
            ui.label(name, Font::Body, (r.0 + 10.0, r.1, r.2 - 30.0, r.3), false, 0.9);
            if *default {
                let cr = ui.at((r.2 - 28.0, r.1, r.2 - 8.0, r.3));
                ui.canvas.text_in(CHECK, Font::Icon, cr, true, ACCENT, ui.alpha);
            }
        }
        ui.link(rows[rows.len() - 1], "Pengaturan suara…", self.hovers.lit(Spot::Link, now));
    }

    fn hover(&mut self, pt: Option<(f32, f32)>, v: &Snapshot, now: Instant) -> bool {
        let spot = pt.and_then(|(x, y)| self.spot_at(v, x, y));
        self.hovers.set(spot, now)
    }

    fn down(&mut self, (x, y): (f32, f32), v: &Snapshot, _now: Instant) -> bool {
        let spot = self.spot_at(v, x, y);
        self.hovers.pressed = spot;
        self.dragging = spot == Some(Spot::Volume);
        if self.dragging {
            self.set_volume(v, x);
        }
        self.dragging
    }

    fn drag(&mut self, (x, _): (f32, f32), v: &Snapshot) {
        if self.dragging {
            self.set_volume(v, x);
        }
    }

    fn up(&mut self, (x, y): (f32, f32), v: &Snapshot, _now: Instant) -> Action {
        let pressed = self.hovers.pressed.take();
        if std::mem::take(&mut self.dragging) {
            return Action::None;
        }
        let spot = self.spot_at(v, x, y);
        if spot != pressed {
            return Action::None;
        }
        match spot {
            Some(Spot::Mute) => {
                if let Some((_, muted)) = self.view(v).volume {
                    self.wishes.muted = Some((!muted, Instant::now()));
                    (self.send)(Command::ToggleMute);
                }
            }
            Some(Spot::Output(i)) => {
                if let Some(id) = v.outputs.get(i).map(|o| o.0.clone()) {
                    self.wishes.output = Some((id.clone(), Instant::now()));
                    (self.send)(Command::SetOutput(id));
                }
            }
            Some(Spot::Link) => return Action::Uri("ms-settings:sound"),
            Some(Spot::Volume) | None => {}
        }
        Action::None
    }

    fn busy(&mut self, now: Instant) -> bool {
        self.hovers.busy(now)
    }
}
