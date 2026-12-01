//! Weather page: conditions now (emoji, temperature, label, place), then feels-like, humidity,
//! wind and today's high/low when Open-Meteo gave them, and when it was read.

use super::ui::{Ui, WHITE};
use super::{Action, Page, PageId};
use crate::canvas::{Face, Font};
use crate::system::{Snapshot, WeatherState};
use island_core::control_layout::{column, Rect, PAD};
use island_core::weather::{degrees, emoji, label, Weather};
use std::time::Instant;

const WIDTH: f32 = 300.0;
const ROW: f32 = 22.0;
const TEMP: Font = Font::Sized(Face::Display, true, 260);

/// The detail rows that have a value: (caption, value).
fn details(w: &Weather) -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    if let Some(f) = w.feels_c {
        rows.push(("Terasa", degrees(f)));
    }
    if let Some(h) = w.humidity {
        rows.push(("Kelembapan", format!("{h}%")));
    }
    if let Some(k) = w.wind_kmh {
        rows.push(("Angin", format!("{} km/j", k.round() as i32)));
    }
    if let (Some(hi), Some(lo)) = (w.high_c, w.low_c) {
        rows.push(("Tertinggi / terendah", format!("{} / {}", degrees(hi), degrees(lo))));
    }
    rows
}

fn layout(v: &Snapshot) -> (Vec<Rect>, f32) {
    let n = match &v.weather {
        WeatherState::Ready(w) => details(w).len() + 1,
        _ => 0,
    };
    let mut heights = vec![56.0];
    heights.extend(std::iter::repeat_n(ROW, n));
    column(WIDTH, &heights, 4.0)
}

#[derive(Default)]
pub struct WeatherPage;

impl Page for WeatherPage {
    fn id(&self) -> PageId {
        PageId::Weather
    }

    fn width(&self) -> f32 {
        WIDTH
    }

    fn height(&self, v: &Snapshot) -> f32 {
        layout(v).1
    }

    fn draw(&mut self, ui: &mut Ui, v: &Snapshot) {
        let (rows, _) = layout(v);
        let head = rows[0];
        let (icon, title, sub) = match &v.weather {
            WeatherState::Ready(w) => (emoji(w.code, w.is_day), degrees(w.temp_c), format!("{} · {}", label(w.code), w.place)),
            WeatherState::Waiting => ("⏳", "Cuaca".to_owned(), "Memuat…".to_owned()),
            WeatherState::Failed(e) => ("🌐", "Cuaca".to_owned(), e.clone()),
            WeatherState::Off => ("🌤️", "Cuaca".to_owned(), "Dimatikan (bar.weather)".to_owned()),
        };
        let (cx, cy) = (head.0 + 24.0, (head.1 + head.3) / 2.0);
        let center = ui.point(cx, cy);
        let panel = ui.canvas.push_scale(center, 2.2);
        ui.centered(icon, Font::Emoji, (cx - 12.0, cy - 12.0, cx + 12.0, cy + 12.0), WHITE, 1.0);
        ui.canvas.set_transform(&panel);
        let text_left = head.0 + 60.0;
        ui.label(&title, TEMP, (text_left, head.1, head.2, head.1 + 34.0), false, 1.0);
        ui.label(&sub, Font::Value, (text_left, head.1 + 34.0, head.2, head.3), false, 0.65);
        if let WeatherState::Ready(w) = &v.weather {
            for ((caption, value), r) in details(w).iter().zip(&rows[1..]) {
                ui.label(caption, Font::Value, *r, false, 0.6);
                ui.label(value, Font::Value, *r, true, 0.9);
            }
            if let Some(r) = rows.last().filter(|_| rows.len() > 1) {
                let text = if w.updated.is_empty() { String::new() } else { format!("Diperbarui {}", w.updated) };
                ui.label(&text, Font::Small, (r.0, r.1 + 4.0, r.2, r.3 + PAD / 2.0), false, 0.4);
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_details_are_hidden() {
        let mut w = Weather { temp_c: 27.0, code: 2, is_day: true, place: "Bogor".into(), feels_c: Some(30.0), humidity: None, wind_kmh: Some(11.6), high_c: Some(31.0), low_c: None, updated: "09.45".into() };
        assert_eq!(details(&w).iter().map(|d| d.0).collect::<Vec<_>>(), ["Terasa", "Angin"]);
        w.low_c = Some(24.0);
        assert_eq!(details(&w).last().unwrap().1, "31° / 24°");
        assert_eq!(details(&w)[1].1, "12 km/j");
    }
}
