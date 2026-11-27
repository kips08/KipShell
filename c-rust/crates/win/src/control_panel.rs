//! The control center under the bar's status, weather and CPU/RAM items: Wi-Fi and Bluetooth
//! tiles, brightness and volume sliders, the sound output list, battery, CPU/RAM graphs and the
//! weather. It grows out of the clicked bar item and shrinks back into it (the mod's morph), and
//! closes on focus loss, Esc, or a second click on its item.
//!
//! Values the user just set win over the workers' snapshot for a moment ("wishes"), so a slider
//! or toggle never jumps back while Windows catches up.

use crate::canvas::{Canvas, Font};
use crate::power;
use crate::system::{Command, Snapshot, WeatherState};
use island_core::bar::{Rgb, Spring};
use island_core::control_layout::{
    content_alpha, contains, device_list, morph, panel_left, slider_value, Layout, Rect, PAD, SLIDER, WIDTH,
};
use island_core::motion::{settle, HOVER_SECONDS};
use island_core::status::{battery_glyph, percent_text, volume_glyph, wifi_glyph};
use island_core::weather;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer,
    ShowWindow, SW_HIDE, SW_SHOWNA, SW_SHOWNORMAL, WA_INACTIVE, WM_ACTIVATE, WM_CAPTURECHANGED, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

/// Not exported by the windows crate without the UI_Controls feature.
const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER: usize = 1;
const FRAME_MS: u32 = 16;
// The mod's panel motion: x grows a little faster than y; closing is one spring.
const OPEN_X: f32 = 0.396;
const OPEN_Y: f32 = 0.468;
const CLOSE: f32 = 0.336;
const RADIUS: f32 = 16.0;
const CARD_RADIUS: f32 = 14.0;
const BELOW_BAR: f32 = 8.0;
const SCREEN_EDGE: f32 = 8.0;
const BG: Rgb = Rgb(28, 28, 32);
const WHITE: Rgb = Rgb(255, 255, 255);
const ACCENT: Rgb = Rgb(10, 133, 255);
const GRAPH: Rgb = Rgb(89, 158, 255);
const INK: Rgb = Rgb(40, 40, 46);
const WISH_SLIDER: Duration = Duration::from_millis(1500);
const WISH_RADIO: Duration = Duration::from_secs(4);
const HISTORY: f32 = 60.0;
// Segoe Fluent Icons.
const BLUETOOTH: &str = "\u{E702}";
const BRIGHTNESS: &str = "\u{E706}";
const CHEVRON_RIGHT: &str = "\u{E76C}";
const CHEVRON_LEFT: &str = "\u{E76B}";
const CHECK: &str = "\u{E73E}";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Spot {
    WifiCircle,
    WifiTile,
    BtCircle,
    BtTile,
    Brightness,
    Mute,
    Volume,
    Devices,
    Battery,
    Footer,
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

struct Panel {
    hwnd: HWND,
    canvas: Canvas,
    scale: f32,
    /// The bar item it grows from, and the panel's top-left corner (screen px).
    slot: Rect,
    corner: (f32, f32),
    /// Panel origin inside the window last frame (px), for hit testing.
    inner: (f32, f32),
    px: Spring,
    py: Spring,
    open: bool,
    shown: bool,
    timer: bool,
    snap: Snapshot,
    wifi: Wish<bool>,
    bluetooth: Wish<bool>,
    volume: Wish<f32>,
    muted: Wish<bool>,
    brightness: Wish<u8>,
    /// Showing the sound output list instead of the sections.
    devices: bool,
    hover: Option<Spot>,
    tracking: bool,
    pills: HashMap<Spot, Spring>,
    drag: Option<Slider>,
    send: fn(Command),
    on_close: fn(),
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Panel) -> T) -> Option<T> {
    PANEL.with(|p| p.try_borrow_mut().ok()?.as_mut().map(f))
}

/// The snapshot with the user's fresh wishes on top.
fn view(p: &Panel) -> Snapshot {
    let mut s = p.snap.clone();
    if let (Some(w), Some(on)) = (s.wifi.as_mut(), p.wifi.get(WISH_RADIO)) {
        w.on = on;
        w.connected &= on;
    }
    if let (Some(_), Some(on)) = (s.bluetooth, p.bluetooth.get(WISH_RADIO)) {
        s.bluetooth = Some(on);
    }
    if let Some((level, muted)) = s.volume.as_mut() {
        if let Some(v) = p.volume.get(WISH_SLIDER) {
            *level = v;
            *muted &= v <= 0.0;
        }
        if let Some(m) = p.muted.get(WISH_SLIDER) {
            *muted = m;
        }
    }
    if let (Some(_), Some(b)) = (s.brightness, p.brightness.get(WISH_SLIDER)) {
        s.brightness = Some(b);
    }
    s
}

fn height(p: &Panel, v: &Snapshot) -> f32 {
    if p.devices {
        device_list(v.outputs.len()).2
    } else {
        Layout::new(v.battery.is_some()).height
    }
}

fn lit(p: &HashMap<Spot, Spring>, spot: Spot) -> f32 {
    p.get(&spot).map_or(0.0, |s| s.value.clamp(0.0, 1.0))
}

fn render(p: &mut Panel) {
    let s = p.scale;
    let v = view(p);
    let panel = (p.corner.0, p.corner.1, p.corner.0 + WIDTH * s, p.corner.1 + height(p, &v) * s);
    let (gx, gy) = (p.px.value.clamp(0.0, 1.0), p.py.value.clamp(0.0, 1.0));
    let shape = morph(p.slot, panel, gx, gy);
    let win = (p.slot.0.min(panel.0).floor(), p.slot.1.min(panel.1).floor(), p.slot.2.max(panel.2).ceil(), p.slot.3.max(panel.3).ceil());
    if p.canvas.begin((win.2 - win.0) as i32, (win.3 - win.1) as i32, s).is_err() {
        return;
    }
    let sh = (shape.0 - win.0, shape.1 - win.1, shape.2 - win.0, shape.3 - win.1);
    let radius = (RADIUS * s).min((sh.3 - sh.1) / 2.0).min((sh.2 - sh.0) / 2.0);
    // Starts as faint as the bar's pill, turns solid as it grows.
    p.canvas.rounded(sh, radius, BG, 0.3 + 0.7 * gy, Some((WHITE, 0.12 * gy)));
    p.inner = (panel.0 - win.0, panel.1 - win.1);
    let a = content_alpha(gy);
    if a > 0.0 {
        p.canvas.clip(sh);
        if p.devices {
            draw_devices(p, &v, a);
        } else {
            draw_sections(p, &v, a);
        }
        p.canvas.unclip();
    }
    let _ = p.canvas.present(p.hwnd, win.0 as i32, win.1 as i32, 1.0);
}

/// Panel DIP rect → window px.
fn at(p: &Panel, r: Rect) -> Rect {
    let s = p.scale;
    (p.inner.0 + r.0 * s, p.inner.1 + r.1 * s, p.inner.0 + r.2 * s, p.inner.1 + r.3 * s)
}

fn card(p: &mut Panel, r: Rect, hover: f32, a: f32) {
    let rr = at(p, r);
    p.canvas.rounded(rr, CARD_RADIUS * p.scale, WHITE, (0.07 + 0.05 * hover) * a, None);
}

fn label(p: &mut Panel, s: &str, font: Font, r: Rect, right: bool, alpha: f32) {
    let rr = at(p, r);
    p.canvas.text_in(s, font, rr, right, WHITE, alpha);
}

/// Title and subtitle beside a tile's circle, or under a section's top edge.
fn two_lines(p: &mut Panel, r: Rect, title: &str, sub: &str, a: f32) {
    let mid = (r.1 + r.3) / 2.0;
    label(p, title, Font::Text, (r.0, mid - 17.0, r.2, mid), false, 0.95 * a);
    label(p, sub, Font::Value, (r.0, mid, r.2, mid + 16.0), false, 0.6 * a);
}

fn tile(p: &mut Panel, r: Rect, spots: (Spot, Spot), glyph: &str, on: Option<bool>, title: &str, sub: &str, a: f32) {
    card(p, r, lit(&p.pills, spots.0), a);
    let (cx, cy, rad) = (r.0 + PAD + 18.0, (r.1 + r.3) / 2.0, 18.0);
    let s = p.scale;
    let center = (p.inner.0 + cx * s, p.inner.1 + cy * s);
    let fill = if on == Some(true) { (ACCENT, 1.0) } else { (WHITE, 0.14 + 0.08 * lit(&p.pills, spots.1)) };
    p.canvas.circle(center, rad * s, fill.0, fill.1 * a);
    let gr = at(p, (cx - rad, cy - rad, cx + rad, cy + rad));
    p.canvas.centered(glyph, Font::Icon, gr, WHITE, a * if on.is_some() { 1.0 } else { 0.4 });
    two_lines(p, (cx + rad + 10.0, r.1, r.2 - PAD, r.3), title, sub, a);
}

/// A filled bar from the left (no knob), the glyph in its left end.
fn slider(p: &mut Panel, r: Rect, value: f32, glyph: &str, glyph_hover: f32, a: f32) {
    let h = r.3 - r.1;
    let s = p.scale;
    let rr = at(p, r);
    p.canvas.rounded(rr, h / 2.0 * s, WHITE, 0.12 * a, None);
    let end = r.0 + h + value.clamp(0.0, 1.0) * (r.2 - r.0 - h);
    let fr = at(p, (r.0, r.1, end, r.3));
    p.canvas.rounded(fr, h / 2.0 * s, WHITE, 0.92 * a, None);
    let gr = at(p, (r.0, r.1, r.0 + h, r.3));
    if glyph_hover > 0.001 {
        p.canvas.circle(((gr.0 + gr.2) / 2.0, (gr.1 + gr.3) / 2.0), (h / 2.0 - 2.0) * s, INK, 0.12 * glyph_hover * a);
    }
    p.canvas.centered(glyph, Font::Icon, gr, INK, 0.85 * a);
}

fn draw_sections(p: &mut Panel, v: &Snapshot, a: f32) {
    let l = Layout::new(v.battery.is_some());

    let (wifi_on, wifi_glyph_s, wifi_sub) = match &v.wifi {
        Some(w) if w.connected => (Some(true), wifi_glyph(true, w.signal).to_string(), w.ssid.clone()),
        Some(w) if w.on => (Some(true), wifi_glyph(false, 0).to_string(), "Tidak terhubung".to_owned()),
        Some(_) => (Some(false), wifi_glyph(false, 0).to_string(), "Mati".to_owned()),
        None => (None, wifi_glyph(false, 0).to_string(), "Tidak ada adaptor".to_owned()),
    };
    tile(p, l.wifi, (Spot::WifiTile, Spot::WifiCircle), &wifi_glyph_s, wifi_on, "Wi-Fi", &wifi_sub, a);
    let bt_sub = match v.bluetooth {
        Some(true) => "Nyala",
        Some(false) => "Mati",
        None => "Tidak tersedia",
    };
    tile(p, l.bluetooth, (Spot::BtTile, Spot::BtCircle), BLUETOOTH, v.bluetooth, "Bluetooth", bt_sub, a);

    card(p, l.display, 0.0, a);
    label(p, "Layar", Font::Text, (l.display.0 + PAD, l.display.1 + 8.0, l.display.2 - PAD, l.display.1 + 28.0), false, 0.95 * a);
    match v.brightness {
        Some(b) => slider(p, l.display_slider, b as f32 / 100.0, BRIGHTNESS, 0.0, a),
        None => label(p, "Kecerahan diatur oleh monitor", Font::Value, l.display_slider, false, 0.6 * a),
    }

    card(p, l.sound, 0.0, a);
    label(p, "Suara", Font::Text, (l.sound.0 + PAD, l.sound.1 + 8.0, l.sound.2 - PAD, l.sound.1 + 28.0), false, 0.95 * a);
    match v.volume {
        Some((level, muted)) => {
            let shown = if muted { 0.0 } else { level };
            let hover = lit(&p.pills, Spot::Mute);
            slider(p, l.sound_slider, shown, &volume_glyph(level, muted).to_string(), hover, a);
        }
        None => label(p, "Tidak ada output suara", Font::Value, l.sound_slider, false, 0.6 * a),
    }
    let d = l.device_row;
    let hover = lit(&p.pills, Spot::Devices);
    let dr = at(p, d);
    p.canvas.rounded(dr, 8.0 * p.scale, WHITE, (0.04 + 0.08 * hover) * a, None);
    let name = v.outputs.iter().find(|o| o.2).map_or("Output suara", |o| o.1.as_str()).to_owned();
    label(p, &name, Font::Value, (d.0 + 10.0, d.1, d.2 - 30.0, d.3), false, 0.85 * a);
    label(p, CHEVRON_RIGHT, Font::Icon, (d.2 - 28.0, d.1, d.2 - 8.0, d.3), true, 0.6 * a);

    if let (Some(r), Some((percent, charging))) = (l.battery, v.battery) {
        card(p, r, lit(&p.pills, Spot::Battery), a);
        label(p, "Baterai", Font::Text, (r.0 + PAD, r.1, r.2 - PAD, r.3), false, 0.95 * a);
        let text = if charging { format!("{percent}% · Mengisi daya") } else { format!("{percent}%") };
        label(p, &text, Font::Value, (r.0 + PAD, r.1, r.2 - PAD - 28.0, r.3), true, 0.75 * a);
        label(p, &battery_glyph(percent, charging).to_string(), Font::Icon, (r.2 - PAD - 24.0, r.1, r.2 - PAD, r.3), true, 0.95 * a);
    }

    card(p, l.usage, 0.0, a);
    for (caption, value, history, g) in [("CPU", v.cpu, &v.cpu_history, l.cpu_graph), ("RAM", v.ram, &v.ram_history, l.ram_graph)] {
        let top = (g.0, l.usage.1 + 8.0, g.2, l.usage.1 + 26.0);
        label(p, caption, Font::Text, top, false, 0.95 * a);
        label(p, &value.map(percent_text).unwrap_or_else(|| "–".to_owned()), Font::Value, top, true, 0.75 * a);
        graph(p, g, history, a);
    }

    card(p, l.weather, 0.0, a);
    let r = l.weather;
    let (icon, title, sub) = match &v.weather {
        WeatherState::Ready(w) => (weather::emoji(w.code, w.is_day), format!("{} · {}", weather::degrees(w.temp_c), weather::label(w.code)), w.place.clone()),
        WeatherState::Waiting => ("⏳", "Cuaca".to_owned(), "Memuat…".to_owned()),
        WeatherState::Failed(e) => ("🌐", "Cuaca".to_owned(), e.clone()),
        WeatherState::Off => ("🌤️", "Cuaca".to_owned(), "Dimatikan (bar.weather)".to_owned()),
    };
    let (cx, cy) = (r.0 + PAD + 20.0, (r.1 + r.3) / 2.0);
    let s = p.scale;
    let center = (p.inner.0 + cx * s, p.inner.1 + cy * s);
    let er = at(p, (cx - 12.0, cy - 12.0, cx + 12.0, cy + 12.0));
    p.canvas.scale_around(center, 1.9);
    p.canvas.centered(icon, Font::Emoji, er, WHITE, a);
    p.canvas.scale_around(center, 1.0);
    two_lines(p, (cx + 32.0, r.1, r.2 - PAD, r.3), &title, &sub, a);

    let f = l.footer;
    let hover = lit(&p.pills, Spot::Footer);
    let fr = at(p, f);
    p.canvas.rounded(fr, 8.0 * p.scale, WHITE, 0.08 * hover * a, None);
    p.canvas.centered("Pengaturan Windows lainnya", Font::Value, fr, WHITE, 0.75 * a);
}

/// The last minute of values, newest at the right edge.
fn graph(p: &mut Panel, g: Rect, history: &[f32], a: f32) {
    let s = p.scale;
    let gr = at(p, g);
    p.canvas.rounded(gr, 8.0 * s, WHITE, 0.05 * a, None);
    let inset = 4.0 * s;
    let (w, h) = (gr.2 - gr.0, gr.3 - gr.1 - 2.0 * inset);
    let step = w / (HISTORY - 1.0);
    let n = history.len();
    let point = |i: usize, v: f32| (gr.2 - (n - 1 - i) as f32 * step, gr.3 - inset - v.clamp(0.0, 1.0) * h);
    for i in 1..n {
        p.canvas.line(point(i - 1, history[i - 1]), point(i, history[i]), GRAPH, a, 1.5 * s);
    }
}

fn draw_devices(p: &mut Panel, v: &Snapshot, a: f32) {
    let (header, rows, _) = device_list(v.outputs.len());
    let hover = lit(&p.pills, Spot::Back);
    let hr = at(p, header);
    p.canvas.rounded(hr, 8.0 * p.scale, WHITE, 0.08 * hover * a, None);
    label(p, CHEVRON_LEFT, Font::Icon, (header.0 + 8.0, header.1, header.0 + 28.0, header.3), false, 0.8 * a);
    label(p, "Output suara", Font::Text, (header.0 + 34.0, header.1, header.2, header.3), false, 0.95 * a);
    for (i, r) in rows.iter().enumerate() {
        let hover = lit(&p.pills, Spot::Output(i));
        let rr = at(p, *r);
        p.canvas.rounded(rr, 8.0 * p.scale, WHITE, (0.04 + 0.08 * hover) * a, None);
        let (_, name, default) = &v.outputs[i];
        label(p, name, Font::Value, (r.0 + 12.0, r.1, r.2 - 34.0, r.3), false, 0.9 * a);
        if *default {
            let cr = at(p, (r.2 - 30.0, r.1, r.2 - 10.0, r.3));
            p.canvas.text_in(CHECK, Font::Icon, cr, true, ACCENT, a);
        }
    }
}

/// What is under window point (x, y) px, once the contents are showing.
fn spot_at(p: &Panel, x: f32, y: f32) -> Option<Spot> {
    if content_alpha(p.py.value) < 0.5 || !p.open {
        return None;
    }
    let (x, y) = ((x - p.inner.0) / p.scale, (y - p.inner.1) / p.scale);
    let v = view(p);
    if p.devices {
        let (header, rows, _) = device_list(v.outputs.len());
        if contains(header, x, y) {
            return Some(Spot::Back);
        }
        return rows.iter().position(|r| contains(*r, x, y)).map(Spot::Output);
    }
    let l = Layout::new(v.battery.is_some());
    let circle = |r: Rect| (r.0, r.1, r.0 + PAD + 40.0, r.3);
    let checks = [
        (circle(l.wifi), Spot::WifiCircle, v.wifi.is_some()),
        (l.wifi, Spot::WifiTile, true),
        (circle(l.bluetooth), Spot::BtCircle, v.bluetooth.is_some()),
        (l.bluetooth, Spot::BtTile, true),
        (l.display_slider, Spot::Brightness, v.brightness.is_some()),
        ((l.sound_slider.0, l.sound_slider.1, l.sound_slider.0 + SLIDER, l.sound_slider.3), Spot::Mute, v.volume.is_some()),
        (l.sound_slider, Spot::Volume, v.volume.is_some()),
        (l.device_row, Spot::Devices, true),
        (l.battery.unwrap_or_default(), Spot::Battery, l.battery.is_some()),
        (l.footer, Spot::Footer, true),
    ];
    checks.iter().find(|(r, _, ok)| *ok && contains(*r, x, y)).map(|(_, s, _)| *s)
}

fn slider_rect(p: &Panel, which: Slider) -> Rect {
    let l = Layout::new(view(p).battery.is_some());
    match which {
        Slider::Volume => l.sound_slider,
        Slider::Brightness => l.display_slider,
    }
}

/// Sets the dragged slider from window x px.
fn drag_to(p: &mut Panel, which: Slider, x: f32) {
    let value = slider_value(slider_rect(p, which), (x - p.inner.0) / p.scale);
    match which {
        Slider::Volume => {
            p.volume.set(value);
            (p.send)(Command::SetVolume(value));
        }
        Slider::Brightness => {
            let b = (value * 100.0).round() as u8;
            p.brightness.set(b);
            (p.send)(Command::SetBrightness(b));
        }
    }
    render(p);
}

fn ensure_timer(p: &mut Panel) {
    if !p.timer {
        p.timer = true;
        // SAFETY: a timer on our own window.
        unsafe { SetTimer(p.hwnd, TIMER, FRAME_MS, None) };
    }
}

/// Starts shrinking back into the bar item; the item's pill fades out meanwhile.
fn close(p: &mut Panel) {
    if p.open {
        p.open = false;
        p.drag = None;
        p.hover = None;
        ensure_timer(p);
        // Both only queue (a channel send, a posted message): fine with the borrow held.
        (p.send)(Command::PanelOpen(false));
        (p.on_close)();
    }
}

/// One animation frame; stops the timer once nothing moves.
fn tick(p: &mut Panel) {
    let dt = FRAME_MS as f32 / 1000.0;
    let (target, sx, sy) = if p.open { (1.0, OPEN_X, OPEN_Y) } else { (0.0, CLOSE, CLOSE) };
    let mut moving = settle(&mut p.px, target, sx, dt) | settle(&mut p.py, target, sy, dt);
    let hover = p.hover;
    if let Some(h) = hover {
        p.pills.entry(h).or_default();
    }
    p.pills.retain(|k, s| {
        let on = hover == Some(*k);
        let m = settle(s, if on { 1.0 } else { 0.0 }, HOVER_SECONDS, dt);
        moving |= m;
        m || on
    });
    // Gone once the shape is under 1 % of its growth; the spring's own rest test takes ~0.2 s longer.
    let closed = !p.open && p.px.value < 0.01 && p.py.value < 0.01;
    if closed {
        moving = false;
        (p.px, p.py) = (Spring::default(), Spring::default());
        p.shown = false;
        p.devices = false;
        p.pills.clear();
        // SAFETY: hides our own window.
        let _ = unsafe { ShowWindow(p.hwnd, SW_HIDE) };
    } else {
        render(p);
    }
    if !moving {
        p.timer = false;
        // SAFETY: stops the timer on our own window.
        let _ = unsafe { KillTimer(p.hwnd, TIMER) };
    }
}

fn open_uri(uri: &str) {
    // SAFETY: asks the shell to open a fixed ms-settings URI.
    unsafe { ShellExecuteW(HWND::default(), w!("open"), &HSTRING::from(uri), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
}

/// Acts on a click; returns a URI to open, or true in `.1` to open Quick Settings, both after
/// the borrow is released (they can pump messages).
fn click(p: &mut Panel, spot: Spot) -> (Option<&'static str>, bool) {
    let v = view(p);
    match spot {
        Spot::WifiCircle => {
            let on = !v.wifi.as_ref().is_some_and(|w| w.on);
            p.wifi.set(on);
            (p.send)(Command::SetWifi(on));
        }
        Spot::BtCircle => {
            let on = v.bluetooth != Some(true);
            p.bluetooth.set(on);
            (p.send)(Command::SetBluetooth(on));
        }
        Spot::WifiTile => {
            close(p);
            return (Some("ms-settings:network-wifi"), false);
        }
        Spot::BtTile => {
            close(p);
            return (Some("ms-settings:bluetooth"), false);
        }
        Spot::Battery => {
            close(p);
            return (Some("ms-settings:batterysaver"), false);
        }
        Spot::Footer => {
            close(p);
            return (None, true);
        }
        Spot::Mute => {
            if let Some((_, muted)) = v.volume {
                p.muted.set(!muted);
                (p.send)(Command::ToggleMute);
            }
        }
        Spot::Devices => {
            p.devices = true;
            p.hover = None;
        }
        Spot::Back => {
            p.devices = false;
            p.hover = None;
        }
        Spot::Output(i) => {
            if let Some(id) = p.snap.outputs.get(i).map(|o| o.0.clone()) {
                for (n, o) in p.snap.outputs.iter_mut().enumerate() {
                    o.2 = n == i;
                }
                (p.send)(Command::SetOutput(id));
            }
        }
        Spot::Brightness | Spot::Volume => {}
    }
    render(p);
    (None, false)
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(|| handle(hwnd, msg, wparam, lparam)).unwrap_or_else(|_| {
        // SAFETY: ends this thread's message loop with the panic code (the taskbar gets restored).
        unsafe { PostQuitMessage(crate::bar_window::PANIC_EXIT_CODE) };
        LRESULT(0)
    })
}

fn point(lparam: LPARAM) -> (f32, f32) {
    ((lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32)
}

fn handle(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wparam.0 == TIMER => {
            with(tick);
        }
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            with(close);
        }
        WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
            with(close);
        }
        WM_MOUSEMOVE => {
            let (x, y) = point(lparam);
            let arm = with(|p| {
                if let Some(which) = p.drag {
                    drag_to(p, which, x);
                } else {
                    let spot = spot_at(p, x, y);
                    if spot != p.hover {
                        p.hover = spot;
                        ensure_timer(p);
                    }
                }
                !std::mem::replace(&mut p.tracking, true)
            });
            if arm == Some(true) {
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                // SAFETY: asks for WM_MOUSELEAVE on our own window; `t` is a local.
                let _ = unsafe { TrackMouseEvent(&mut t) };
            }
        }
        WM_MOUSELEAVE => {
            with(|p| {
                p.tracking = false;
                if p.hover.take().is_some() {
                    ensure_timer(p);
                }
            });
        }
        WM_LBUTTONDOWN => {
            let (x, y) = point(lparam);
            let grab = with(|p| {
                let which = match spot_at(p, x, y) {
                    Some(Spot::Volume) => Slider::Volume,
                    Some(Spot::Brightness) => Slider::Brightness,
                    _ => return false,
                };
                p.drag = Some(which);
                drag_to(p, which, x);
                true
            });
            if grab == Some(true) {
                // SAFETY: keeps mouse input on our window while the slider is dragged.
                unsafe { SetCapture(hwnd) };
            }
        }
        WM_LBUTTONUP => {
            let (x, y) = point(lparam);
            let dragged = with(|p| p.drag.take().is_some()) == Some(true);
            // SAFETY: reads and ends the capture taken on button down; also when Esc or focus
            // loss already ended the drag, or the bar (same thread) would lose its mouse input.
            if unsafe { GetCapture() } == hwnd {
                let _ = unsafe { ReleaseCapture() };
            }
            let clicked = if dragged { None } else { with(|p| spot_at(p, x, y).map(|s| click(p, s))).flatten() };
            if let Some((uri, quick)) = clicked {
                if let Some(uri) = uri {
                    open_uri(uri);
                }
                if quick {
                    power::open_quick_settings();
                }
            }
        }
        WM_CAPTURECHANGED => {
            with(|p| p.drag = None);
        }
        // SAFETY: default handling with the arguments we were given.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

fn create(send: fn(Command), on_close: fn()) -> windows::core::Result<()> {
    let canvas = Canvas::new()?;
    // SAFETY: class registration and window creation on this thread with static strings.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(PCWSTR::null())?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("IslandDockControlPanel"),
            hCursor: crate::scene::arrow_cursor(),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("IslandDockControlPanel"),
            w!("Island Dock"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            HWND::default(),
            None,
            instance,
            None,
        )?
    };
    PANEL.with(|p| {
        *p.borrow_mut() = Some(Panel {
            hwnd,
            canvas,
            scale: 1.0,
            slot: (0.0, 0.0, 0.0, 0.0),
            corner: (0.0, 0.0),
            inner: (0.0, 0.0),
            px: Spring::default(),
            py: Spring::default(),
            open: false,
            shown: false,
            timer: false,
            snap: Snapshot::default(),
            wifi: Wish(None),
            bluetooth: Wish(None),
            volume: Wish(None),
            muted: Wish(None),
            brightness: Wish(None),
            devices: false,
            hover: None,
            tracking: false,
            pills: HashMap::new(),
            drag: None,
            send,
            on_close,
        })
    });
    Ok(())
}

/// Opens the panel out of `slot` (the bar item, screen px) below `bar_bottom`, kept inside
/// `screen` (left, right px); closes it if it is open. Returns whether it is now opening.
pub fn toggle(slot: Rect, bar_bottom: f32, screen: (f32, f32), scale: f32, snap: Snapshot, send: fn(Command), on_close: fn()) -> bool {
    if PANEL.with(|p| p.borrow().is_none()) && create(send, on_close).is_err() {
        return false;
    }
    let opened = with(|p| {
        if p.open {
            close(p);
            return None;
        }
        if !p.shown {
            // From the item itself; reopening mid-close continues from where the shape is.
            (p.px, p.py) = (Spring::default(), Spring::default());
        }
        let w = WIDTH * scale;
        let left = panel_left((slot.0 + slot.2) / 2.0, w, screen, SCREEN_EDGE * scale);
        (p.slot, p.corner, p.scale, p.snap) = (slot, (left.round(), (bar_bottom + BELOW_BAR * scale).round()), scale, snap);
        (p.open, p.shown, p.hover, p.devices) = (true, true, None, false);
        render(p);
        ensure_timer(p);
        Some(p.hwnd)
    });
    match opened.flatten() {
        Some(hwnd) => {
            send(Command::PanelOpen(true));
            // SAFETY: shows our own window and gives it focus, so a click elsewhere closes it.
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNA);
                let _ = SetForegroundWindow(hwnd);
            }
            true
        }
        None => false,
    }
}

/// A new snapshot from the workers.
pub fn update(snap: Snapshot) {
    with(|p| {
        p.snap = snap;
        if p.shown && !p.timer {
            render(p);
        }
    });
}

/// Closes the window and drops its canvas now, before exit (see `tray_overflow::destroy`).
pub fn destroy() {
    if let Some(hwnd) = with(|p| p.hwnd) {
        // SAFETY: destroys our own window on its own thread; no borrow held.
        let _ = unsafe { DestroyWindow(hwnd) };
    }
    PANEL.with(|p| p.borrow_mut().take());
}
