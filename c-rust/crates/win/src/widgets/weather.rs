//! Cuaca: the place, the temperature large, the sky's symbol and label, and today's high and low.

use super::Widget;
use crate::canvas::{Face, Font};
use crate::popover::ui::{Ui, WHITE};
use crate::system::{Snapshot, WeatherState};
use island_core::sequoia::{BLUE, LABEL, SECONDARY};
use island_core::weather::{degrees, label, symbol};
use island_core::widgets::{Kind, PAD, RADIUS, SMALL};
use std::time::Instant;

const TEMP: Font = Font::Sized(Face::Display, false, 380);
/// The daytime sky wash over the panel.
const DAY_WASH: f32 = 0.15;
const SYMBOL_SIZE: f32 = 18.0;

#[derive(Default)]
pub struct Weather {
    /// The state last drawn: a redraw only when it changes.
    seen: WeatherState,
}

impl Weather {
    pub fn new() -> Weather {
        Weather::default()
    }
}

impl Widget for Weather {
    fn kind(&self) -> Kind {
        Kind::Weather
    }

    fn size(&self) -> (f32, f32) {
        (SMALL, SMALL)
    }

    fn draw(&mut self, ui: &mut Ui, snap: &Snapshot, _now: Instant) {
        let right = SMALL - PAD;
        let w = match &snap.weather {
            WeatherState::Ready(w) => w,
            other => {
                let msg = match other {
                    WeatherState::Waiting => "Memuat cuaca…",
                    WeatherState::Failed(_) => "Cuaca tidak tersedia",
                    _ => "Cuaca nonaktif",
                };
                return ui.centered(msg, Font::Title, (PAD, PAD, right, SMALL - PAD), WHITE, SECONDARY);
            }
        };
        if w.is_day {
            let r = ui.at((0.0, 0.0, SMALL, SMALL));
            ui.canvas.rounded(r, RADIUS * ui.scale, BLUE, DAY_WASH * ui.alpha, None);
        }
        ui.label(&w.place, Font::Value, (PAD, PAD - 2.0, right, PAD + 16.0), false, 1.0);
        ui.label(&degrees(w.temp_c), TEMP, (PAD - 2.0, PAD + 14.0, right, PAD + 62.0), false, 1.0);
        let sr = ui.at((PAD, 98.0, PAD + 22.0, 120.0));
        ui.canvas.symbol(symbol(w.code, w.is_day), sr, SYMBOL_SIZE, WHITE, ui.alpha);
        ui.label(label(w.code), Font::Value, (PAD, 120.0, right, 136.0), false, 1.0);
        if let (Some(hi), Some(lo)) = (w.high_c, w.low_c) {
            ui.label(&format!("T:{} R:{}", degrees(hi), degrees(lo)), Font::Value, (PAD, 136.0, right, 152.0), false, LABEL);
        }
    }

    fn snapshot(&mut self, snap: &Snapshot) -> bool {
        if snap.weather == self.seen {
            return false;
        }
        self.seen = snap.weather.clone();
        true
    }

    fn live_ms(&self, _snap: &Snapshot) -> Option<u32> {
        // The worker refreshes the reading; the snapshot brings it.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redraws_only_when_the_weather_changes() {
        let mut w = Weather::new();
        let snap = Snapshot { weather: WeatherState::Waiting, ..Default::default() };
        assert!(w.snapshot(&snap));
        assert!(!w.snapshot(&snap), "other snapshot changes leave the widget alone");
        assert!(w.snapshot(&Snapshot { weather: WeatherState::Failed(String::new()), ..Default::default() }));
    }
}
