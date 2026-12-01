//! Control Center page, a grid of rounded modules (macOS Tahoe style): Wi-Fi and Bluetooth,
//! the weather, brightness and volume sliders with the sound output list, Fokus (pomodoro),
//! "Sedang Diputar" while something plays, and round battery, CPU, RAM and settings buttons.
//!
//! Values the user just set win over the workers' snapshot for a moment ("wishes"), so a slider
//! or toggle never jumps back while Windows catches up.

use super::ui::{Hovers, Ui, ACCENT, CHECK, CHEVRON_LEFT, CHEVRON_RIGHT, WHITE};
use super::{Action, Page};
use crate::canvas::Font;
use crate::system::{Command, Snapshot, WeatherState};
use island_core::control_layout::{contains, device_list, slider_value, Layout, Rect, CELL, INSET, MODULE_RADIUS, PANEL_RADIUS, SLIDER, WIDTH};
use island_core::status::{percent_text, short_device_name, volume_glyph, wifi_glyph};
use std::sync::Arc;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use island_core::weather;
use std::time::{Duration, Instant};

const WISH_SLIDER: Duration = Duration::from_millis(1500);
const WISH_RADIO: Duration = Duration::from_secs(4);
// Segoe Fluent Icons.
const BLUETOOTH: &str = "\u{E702}";
const BRIGHTNESS: &str = "\u{E706}";
const GEAR: &str = "\u{E713}";
const MOON: &str = "\u{E708}";
const NOTE: &str = "\u{EC4F}";
const PLAY: &str = "\u{E768}";
const PAUSE: &str = "\u{E769}";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Spot {
    WifiCircle,
    WifiTile,
    BtCircle,
    BtTile,
    Dnd,
    /// The Fokus module: starts or stops a session.
    Fokus,
    Brightness,
    Mute,
    Volume,
    Devices,
    Battery,
    Usage,
    Settings,
    /// The Now Playing module (brings the player forward) and its play/pause button.
    Media,
    MediaToggle,
    Back,
    Output(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Slider {
    Volume,
    Brightness,
}

/// A value the user just set, preferred over the snapshot until `ttl` passes.
struct Wish<T: Copy>(Option<(T, Instant)>);

impl<T: Copy> Wish<T> {
    fn set(&mut self, v: T) {
        self.0 = Some((v, Instant::now()));
    }
    fn get(&self, ttl: Duration) -> Option<T> {
        self.0.filter(|(_, t)| t.elapsed() < ttl).map(|(v, _)| v)
    }
}

/// The sound wishes, shared with the Sound page.
#[derive(Default)]
pub struct SoundWishes {
    pub volume: Option<(f32, Instant)>,
    pub muted: Option<(bool, Instant)>,
    pub output: Option<(String, Instant)>,
}

impl SoundWishes {
    pub fn apply(&self, s: &mut Snapshot) {
        let fresh = |t: &Instant| t.elapsed() < WISH_SLIDER;
        if let Some((level, muted)) = s.volume.as_mut() {
            if let Some((v, _)) = self.volume.as_ref().filter(|(_, t)| fresh(t)) {
                *level = *v;
                *muted &= *v <= 0.0;
            }
            if let Some((m, _)) = self.muted.as_ref().filter(|(_, t)| fresh(t)) {
                *muted = *m;
            }
        }
        if let Some((id, _)) = self.output.as_ref().filter(|(_, t)| t.elapsed() < WISH_RADIO) {
            for o in s.outputs.iter_mut() {
                o.2 = o.0 == *id;
            }
        }
    }
}

pub struct Control {
    send: fn(Command),
    wifi: Wish<bool>,
    bluetooth: Wish<bool>,
    dnd: Wish<bool>,
    brightness: Wish<u8>,
    sound: SoundWishes,
    /// Showing the sound output list instead of the sections.
    devices: bool,
    hovers: Hovers<Spot>,
    drag: Option<Slider>,
    playing: Wish<bool>,
    /// The Now Playing cover for the snapshot's bytes, as a bitmap of the popover canvas.
    cover: Option<(Arc<Vec<u8>>, Option<ID2D1Bitmap>)>,
}

impl Control {
    pub fn new(send: fn(Command)) -> Control {
        Control {
            send,
            wifi: Wish(None),
            bluetooth: Wish(None),
            dnd: Wish(None),
            brightness: Wish(None),
            sound: SoundWishes::default(),
            devices: false,
            hovers: Hovers::default(),
            drag: None,
            playing: Wish(None),
            cover: None,
        }
    }

    /// The snapshot with the user's fresh wishes on top.
    fn view(&self, v: &Snapshot) -> Snapshot {
        let mut s = v.clone();
        if let (Some(w), Some(on)) = (s.wifi.as_mut(), self.wifi.get(WISH_RADIO)) {
            w.on = on;
            w.connected &= on;
        }
        if let (Some(_), Some(on)) = (s.bluetooth, self.bluetooth.get(WISH_RADIO)) {
            s.bluetooth = Some(on);
        }
        if let (Some(m), Some(on)) = (s.media.as_mut(), self.playing.get(WISH_RADIO)) {
            m.playing = on;
        }
        if let (Some(_), Some(on)) = (s.dnd, self.dnd.get(WISH_RADIO)) {
            s.dnd = Some(on);
        }
        if let (Some(_), Some(b)) = (s.brightness, self.brightness.get(WISH_SLIDER)) {
            s.brightness = Some(b);
        }
        self.sound.apply(&mut s);
        s
    }

    fn lit(&self, spot: Spot, now: Instant) -> f32 {
        self.hovers.lit(spot, now).min(1.0)
    }

    fn spot_at(&self, v: &Snapshot, x: f32, y: f32) -> Option<Spot> {
        if self.devices {
            let (header, rows, _) = device_list(v.outputs.len());
            if contains(header, x, y) {
                return Some(Spot::Back);
            }
            return rows.iter().position(|r| contains(*r, x, y)).map(Spot::Output);
        }
        let l = Layout::new(v.battery.is_some(), v.media.is_some());
        let circle = |r: Rect| (r.0, r.1, r.0 + INSET + 44.0, r.3);
        let checks = [
            (circle(l.wifi), Spot::WifiCircle, v.wifi.is_some()),
            (l.wifi, Spot::WifiTile, true),
            (circle(l.bluetooth), Spot::BtCircle, v.bluetooth.is_some()),
            (l.bluetooth, Spot::BtTile, true),
            (l.focus, Spot::Dnd, v.dnd.is_some()),
            (l.display_slider, Spot::Brightness, v.brightness.is_some()),
            ((l.sound_slider.0, l.sound_slider.1, l.sound_slider.0 + SLIDER, l.sound_slider.3), Spot::Mute, v.volume.is_some()),
            (l.sound_slider, Spot::Volume, v.volume.is_some()),
            (l.device_row, Spot::Devices, true),
            (l.pomodoro, Spot::Fokus, true),
            (l.battery.unwrap_or_default(), Spot::Battery, l.battery.is_some()),
            (l.cpu, Spot::Usage, true),
            (l.ram, Spot::Usage, true),
            (l.settings, Spot::Settings, true),
            (l.media.as_ref().map(|m| m.button).unwrap_or_default(), Spot::MediaToggle, v.media.as_ref().is_some_and(|m| m.can_toggle)),
            (l.media.as_ref().map(|m| m.module).unwrap_or_default(), Spot::Media, l.media.is_some()),
        ];
        checks.iter().find(|(r, _, ok)| *ok && contains(*r, x, y)).map(|(_, s, _)| *s)
    }

    fn drag_to(&mut self, v: &Snapshot, which: Slider, x: f32) {
        let l = Layout::new(v.battery.is_some(), v.media.is_some());
        let r = if which == Slider::Volume { l.sound_slider } else { l.display_slider };
        let value = slider_value(r, x);
        match which {
            Slider::Volume => {
                self.sound.volume = Some((value, Instant::now()));
                (self.send)(Command::SetVolume(value));
            }
            Slider::Brightness => {
                let b = (value * 100.0).round() as u8;
                self.brightness.set(b);
                (self.send)(Command::SetBrightness(b));
            }
        }
    }

    /// One row of the connectivity module: a round toggle, then title and state.
    fn radio_row(&self, ui: &mut Ui, r: Rect, hover: (f32, f32), glyph: &str, on: Option<bool>, title: &str, sub: &str) {
        if hover.0 > 0.001 {
            let inner = (r.0 + 6.0, r.1 + 6.0, r.2 - 6.0, r.3 - 6.0);
            let rr = ui.at(inner);
            ui.canvas.rounded(rr, (MODULE_RADIUS - 6.0) * ui.scale, WHITE, 0.06 * hover.0 * ui.alpha, None);
        }
        let (cx, cy, rad) = (r.0 + INSET + 18.0, (r.1 + r.3) / 2.0, 18.0);
        let center = ui.point(cx, cy);
        let fill = if on == Some(true) { (ACCENT, 1.0) } else { (WHITE, 0.14 + 0.08 * hover.1) };
        ui.canvas.circle(center, rad * ui.scale, fill.0, fill.1 * ui.alpha);
        ui.centered(glyph, Font::Icon, (cx - rad, cy - rad, cx + rad, cy + rad), WHITE, if on.is_some() { 1.0 } else { 0.4 });
        ui.two_lines((cx + rad + 10.0, r.1, r.2 - 10.0, r.3), title, sub);
    }

    /// "Sedang Diputar": the cover, title and artist, and play/pause.
    fn draw_media(&mut self, ui: &mut Ui, v: &Snapshot, l: &Layout) {
        let (Some(np), Some(m)) = (l.media.as_ref(), v.media.as_ref()) else { return };
        let now = ui.now;
        ui.module(np.module, MODULE_RADIUS, self.lit(Spot::Media, now));
        if let Some(bytes) = m.cover.as_ref().filter(|b| !matches!(&self.cover, Some((c, _)) if Arc::ptr_eq(c, b))) {
            let bitmap = crate::cover::decode(bytes).and_then(|c| ui.canvas.bitmap(c.width, c.height, &c.bgra));
            self.cover = Some((bytes.clone(), bitmap));
        }
        let cr = ui.at(np.cover);
        match self.cover.as_ref().filter(|_| m.cover.is_some()).and_then(|(_, b)| b.as_ref()) {
            Some(b) => ui.canvas.image_rounded(b, cr, 8.0 * ui.scale, ui.alpha),
            None => {
                ui.canvas.rounded(cr, 8.0 * ui.scale, WHITE, 0.1 * ui.alpha, None);
                ui.centered(NOTE, Font::Icon, np.cover, WHITE, 0.6);
            }
        }
        let text = (np.cover.2 + 12.0, np.module.1, np.button.0 - 8.0, np.module.3);
        let by = if m.artist.is_empty() { &m.app } else { &m.artist };
        ui.two_lines(text, &m.title, by);
        let b = np.button;
        let held = self.hovers.lit(Spot::MediaToggle, now).min(2.0);
        ui.canvas.circle(ui.point((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0), (b.2 - b.0) / 2.0 * ui.scale, WHITE, (0.12 + 0.07 * held) * ui.alpha);
        ui.centered(if m.playing { PAUSE } else { PLAY }, Font::Icon, b, WHITE, if m.can_toggle { 0.95 } else { 0.35 });
    }

    /// Fokus: a round stopwatch (lit while running), the phase, and the time left at the right.
    fn draw_fokus(&self, ui: &mut Ui, l: &Layout) {
        use island_core::focus::{countdown, phase_label};
        let p = l.pomodoro;
        ui.module(p, MODULE_RADIUS, self.lit(Spot::Fokus, ui.now));
        let state = crate::focus::state();
        let (cx, cy, rad) = (p.0 + INSET + 18.0, (p.1 + p.3) / 2.0, 18.0);
        let fill = if state.is_some() { (ACCENT, 1.0) } else { (WHITE, 0.14) };
        ui.canvas.circle(ui.point(cx, cy), rad * ui.scale, fill.0, fill.1 * ui.alpha);
        ui.centered(crate::bar_window::FOCUS_GLYPH, Font::Icon, (cx - rad, cy - rad, cx + rad, cy + rad), WHITE, 1.0);
        let text = (cx + rad + 10.0, p.1, p.2 - 110.0, p.3);
        let right = (p.2 - 110.0, p.1, p.2 - INSET, p.3);
        match state {
            Some((phase, left)) => {
                ui.two_lines(text, phase_label(phase), "Klik untuk berhenti");
                ui.label(&countdown(left), Font::Sized(crate::canvas::Face::Display, true, 220), right, true, 0.95);
            }
            None => {
                ui.two_lines((text.0, p.1, p.2 - 64.0, p.3), "Fokus", "25 mnt fokus, 5 mnt istirahat");
                ui.label("Mulai", Font::Body, right, true, 0.6);
            }
        }
    }

    /// A round 1x1 module.
    fn round(&self, ui: &mut Ui, r: Rect, hover: f32) {
        ui.module(r, CELL / 2.0, hover);
    }

    fn draw_sections(&mut self, ui: &mut Ui, v: &Snapshot) {
        let now = ui.now;
        let l = Layout::new(v.battery.is_some(), v.media.is_some());
        let (wifi_on, wifi_glyph_s, wifi_sub) = match &v.wifi {
            Some(w) if w.connected => (Some(true), wifi_glyph(true, w.signal).to_string(), w.ssid.clone()),
            Some(w) if w.on => (Some(true), wifi_glyph(false, 0).to_string(), "Tidak terhubung".to_owned()),
            Some(_) => (Some(false), wifi_glyph(false, 0).to_string(), "Mati".to_owned()),
            None => (None, wifi_glyph(false, 0).to_string(), "Tidak ada adaptor".to_owned()),
        };
        let bt_sub = match v.bluetooth {
            Some(true) => "Nyala",
            Some(false) => "Mati",
            None => "Tidak tersedia",
        };
        ui.module(l.connectivity, MODULE_RADIUS, 0.0);
        self.radio_row(ui, l.wifi, (self.lit(Spot::WifiTile, now), self.lit(Spot::WifiCircle, now)), &wifi_glyph_s, wifi_on, "Wi-Fi", &wifi_sub);
        self.radio_row(ui, l.bluetooth, (self.lit(Spot::BtTile, now), self.lit(Spot::BtCircle, now)), BLUETOOTH, v.bluetooth, "Bluetooth", bt_sub);

        // Do Not Disturb: the whole module toggles it; the lit circle says it's on (macOS Focus).
        let dnd_lit = self.lit(Spot::Dnd, now);
        ui.module(l.focus, MODULE_RADIUS, dnd_lit.min(1.0));
        let f = l.focus;
        let (cx, cy, rad) = (f.0 + INSET + 18.0, (f.1 + f.3) / 2.0, 18.0);
        let fill = if v.dnd == Some(true) { (ACCENT, 1.0) } else { (WHITE, 0.14) };
        ui.canvas.circle(ui.point(cx, cy), rad * ui.scale, fill.0, fill.1 * ui.alpha);
        ui.centered(MOON, Font::Icon, (cx - rad, cy - rad, cx + rad, cy + rad), WHITE, if v.dnd.is_some() { 1.0 } else { 0.4 });
        let text = (cx + rad + 10.0, f.2 - 10.0);
        ui.label("Jangan", Font::Text, (text.0, cy - 17.0, text.1, cy), false, 0.95);
        ui.label("Ganggu", Font::Text, (text.0, cy, text.1, cy + 17.0), false, 0.95);

        // Weather, compact: the emoji, the temperature, then the condition and the place.
        let r = l.weather;
        ui.module(r, MODULE_RADIUS, 0.0);
        let (icon, temp, cond, place) = match &v.weather {
            WeatherState::Ready(w) => (weather::emoji(w.code, w.is_day), weather::degrees(w.temp_c), weather::label(w.code).to_owned(), w.place.clone()),
            WeatherState::Waiting => ("⏳", String::new(), "Cuaca".to_owned(), "Memuat…".to_owned()),
            WeatherState::Failed(e) => ("🌐", String::new(), "Cuaca".to_owned(), e.clone()),
            WeatherState::Off => ("🌤️", String::new(), "Cuaca".to_owned(), "Dimatikan".to_owned()),
        };
        let (ex, ey) = (r.0 + INSET + 14.0, (r.1 + r.3) / 2.0);
        let center = ui.point(ex, ey);
        let panel = ui.canvas.push_scale(center, 1.6);
        ui.centered(icon, Font::Emoji, (ex - 12.0, ey - 12.0, ex + 12.0, ey + 12.0), WHITE, 1.0);
        ui.canvas.set_transform(&panel);
        let (left, right, mid) = (r.0 + INSET + 40.0, r.2 - 10.0, (r.1 + r.3) / 2.0);
        let big = if temp.is_empty() { cond.clone() } else { temp };
        let small = if big == cond { place } else { cond };
        ui.label(&big, Font::Sized(crate::canvas::Face::Display, true, 180), (left, mid - 21.0, right, mid + 2.0), false, 0.95);
        ui.label(&small, Font::Small, (left, mid + 2.0, right, mid + 17.0), false, 0.6);

        ui.module(l.display, MODULE_RADIUS, 0.0);
        ui.label("Layar", Font::Text, (l.display.0 + INSET, l.display.1 + 4.0, l.display.2 - INSET, l.display.1 + 26.0), false, 0.95);
        match v.brightness {
            Some(b) => ui.slider(l.display_slider, b as f32 / 100.0, BRIGHTNESS, 0.0),
            None => ui.label("Kecerahan diatur oleh monitor", Font::Body, l.display_slider, false, 0.6),
        }

        ui.module(l.sound, MODULE_RADIUS, 0.0);
        ui.label("Suara", Font::Text, (l.sound.0 + INSET, l.sound.1 + 4.0, l.sound.2 - INSET, l.sound.1 + 26.0), false, 0.95);
        match v.volume {
            Some((level, muted)) => {
                let shown = if muted { 0.0 } else { level };
                ui.slider(l.sound_slider, shown, &volume_glyph(level, muted).to_string(), self.lit(Spot::Mute, now));
            }
            None => ui.label("Tidak ada output suara", Font::Body, l.sound_slider, false, 0.6),
        }
        let d = l.device_row;
        ui.hover_box(d, self.hovers.lit(Spot::Devices, now));
        let name = v.outputs.iter().find(|o| o.2).map_or("Output suara", |o| short_device_name(&o.1)).to_owned();
        ui.label(&name, Font::Body, (d.0 + 6.0, d.1, d.2 - 20.0, d.3), true, 0.6);
        ui.label(CHEVRON_RIGHT, Font::Sized(crate::canvas::Face::Icons, false, 100), (d.2 - 18.0, d.1, d.2 - 4.0, d.3), true, 0.6);

        self.draw_fokus(ui, &l);
        self.draw_media(ui, v, &l);

        // The round row.
        if let (Some(r), Some((percent, charging))) = (l.battery, v.battery) {
            self.round(ui, r, self.lit(Spot::Battery, now));
            let cy = (r.1 + r.3) / 2.0;
            let (cx, s) = ((r.0 + r.2) / 2.0, ui.scale);
            let b = ui.at((cx - 11.0, cy - 20.0, cx + 11.0, cy));
            ui.canvas.battery((b.0.round(), b.1, (b.0.round() + 22.0 * s).round(), b.3), percent, charging, WHITE, 0.95 * ui.alpha);
            ui.centered(&format!("{percent}%"), Font::Body, (r.0, cy + 1.0, r.2, cy + 17.0), WHITE, 0.8);
        }
        let usage = self.lit(Spot::Usage, now);
        for (caption, value, r) in [("CPU", v.cpu, l.cpu), ("RAM", v.ram, l.ram)] {
            self.round(ui, r, usage);
            let c = ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0);
            ui.ring(c, CELL / 2.0 - 7.0, value.unwrap_or(0.0), 3.0);
            ui.centered(&value.map(percent_text).unwrap_or_else(|| "–".to_owned()), Font::Body, (r.0, c.1 - 11.0, r.2, c.1 + 4.0), WHITE, 0.95);
            ui.centered(caption, Font::Small, (r.0, c.1 + 4.0, r.2, c.1 + 14.0), WHITE, 0.6);
        }
        self.round(ui, l.settings, self.lit(Spot::Settings, now));
        ui.centered(GEAR, Font::Icon, l.settings, WHITE, 0.9);
    }

    fn draw_devices(&mut self, ui: &mut Ui, v: &Snapshot) {
        let now = ui.now;
        let (header, rows, _) = device_list(v.outputs.len());
        ui.hover_box(header, self.hovers.lit(Spot::Back, now));
        ui.label(CHEVRON_LEFT, Font::Icon, (header.0 + 8.0, header.1, header.0 + 28.0, header.3), false, 0.8);
        ui.label("Output suara", Font::Text, (header.0 + 34.0, header.1, header.2, header.3), false, 0.95);
        for (i, r) in rows.iter().enumerate() {
            ui.hover_box(*r, self.hovers.lit(Spot::Output(i), now));
            let (_, name, default) = &v.outputs[i];
            ui.label(name, Font::Body, (r.0 + 12.0, r.1, r.2 - 34.0, r.3), false, 0.9);
            if *default {
                let cr = ui.at((r.2 - 30.0, r.1, r.2 - 10.0, r.3));
                ui.canvas.text_in(CHECK, Font::Icon, cr, true, ACCENT, ui.alpha);
            }
        }
    }
}

impl Page for Control {
    fn id(&self) -> super::PageId {
        super::PageId::Control
    }

    fn width(&self) -> f32 {
        WIDTH
    }

    fn radius(&self) -> f32 {
        if self.devices { super::RADIUS } else { PANEL_RADIUS }
    }

    fn height(&self, v: &Snapshot) -> f32 {
        if self.devices {
            device_list(v.outputs.len()).2
        } else {
            Layout::new(v.battery.is_some(), v.media.is_some()).height
        }
    }

    fn draw(&mut self, ui: &mut Ui, v: &Snapshot) {
        let v = self.view(v);
        if self.devices {
            self.draw_devices(ui, &v);
        } else {
            self.draw_sections(ui, &v);
        }
    }

    fn hover(&mut self, pt: Option<(f32, f32)>, v: &Snapshot, now: Instant) -> bool {
        let spot = pt.and_then(|(x, y)| self.spot_at(&self.view(v), x, y));
        self.hovers.set(spot, now)
    }

    fn down(&mut self, (x, y): (f32, f32), v: &Snapshot, _now: Instant) -> bool {
        let v = self.view(v);
        let spot = self.spot_at(&v, x, y);
        self.hovers.pressed = spot;
        let which = match spot {
            Some(Spot::Volume) => Slider::Volume,
            Some(Spot::Brightness) => Slider::Brightness,
            _ => return false,
        };
        self.drag = Some(which);
        self.drag_to(&v, which, x);
        true
    }

    fn drag(&mut self, (x, _): (f32, f32), v: &Snapshot) {
        if let Some(which) = self.drag {
            self.drag_to(&self.view(v), which, x);
        }
    }

    fn up(&mut self, (x, y): (f32, f32), v: &Snapshot, now: Instant) -> Action {
        self.hovers.pressed = None;
        if self.drag.take().is_some() {
            return Action::None;
        }
        let v = self.view(v);
        let Some(spot) = self.spot_at(&v, x, y) else { return Action::None };
        match spot {
            Spot::WifiCircle => {
                let on = !v.wifi.as_ref().is_some_and(|w| w.on);
                self.wifi.set(on);
                (self.send)(Command::SetWifi(on));
            }
            Spot::BtCircle => {
                let on = v.bluetooth != Some(true);
                self.bluetooth.set(on);
                (self.send)(Command::SetBluetooth(on));
            }
            Spot::Dnd => {
                let on = v.dnd != Some(true);
                self.dnd.set(on);
                (self.send)(Command::SetDnd(on));
            }
            Spot::Fokus => crate::focus::toggle(v.dnd, self.send),
            Spot::WifiTile => return Action::Uri("ms-settings:network-wifi"),
            Spot::BtTile => return Action::Uri("ms-settings:bluetooth"),
            Spot::Battery => return Action::Uri("ms-settings:batterysaver"),
            Spot::Settings => return Action::QuickSettings,
            Spot::Usage => return Action::Run("taskmgr.exe"),
            Spot::Media => return v.media.as_ref().map_or(Action::None, |m| Action::Activate(m.aumid.clone())),
            Spot::MediaToggle => {
                if let Some(m) = v.media.as_ref() {
                    self.playing.set(!m.playing);
                    (self.send)(Command::MediaToggle);
                }
            }
            Spot::Mute => {
                if let Some((_, muted)) = v.volume {
                    self.sound.muted = Some((!muted, Instant::now()));
                    (self.send)(Command::ToggleMute);
                }
            }
            Spot::Devices | Spot::Back => {
                self.devices = spot == Spot::Devices;
                self.hovers.clear();
                let under = self.spot_at(&v, x, y);
                self.hovers.set(under, now);
            }
            Spot::Output(i) => {
                if let Some(id) = v.outputs.get(i).map(|o| o.0.clone()) {
                    self.sound.output = Some((id.clone(), Instant::now()));
                    (self.send)(Command::SetOutput(id));
                }
            }
            Spot::Brightness | Spot::Volume => {}
        }
        Action::None
    }

    fn busy(&mut self, now: Instant) -> bool {
        self.hovers.busy(now)
    }

    /// The Fokus countdown, once a second while it runs.
    fn live_ms(&self, _v: &Snapshot) -> Option<u32> {
        crate::focus::state().map(|_| 1000)
    }

    /// The cover bitmap belongs to the canvas dropped once the popover hides.
    fn closed(&mut self) {
        self.cover = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_lets_go_of_the_cover_bitmap() {
        let mut c = Control::new(|_| {});
        c.cover = Some((Arc::new(Vec::new()), None));
        c.closed();
        assert!(c.cover.is_none(), "a hidden popover keeps no bitmap of its dropped canvas");
    }
}
