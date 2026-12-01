//! Wi-Fi page: the radio switch, the network in use, the networks around (scanned only while
//! this page is open), and connecting, with a password field for a new network or a saved one
//! whose password no longer works.

use super::ui::{clipboard_text, link_box, Hovers, Ui, ACCENT, CHECK, WHITE};
use super::{Action, Page, PageId};
use crate::canvas::Font;
use crate::system::{Command, ConnectState, ListError, Network, Secret, Snapshot};
use island_core::control_layout::{contains, wifi_list, Rect, PAD, WIFI_WIDTH as WIDTH};
use island_core::motion::{caret_on, ease_out_cubic, Tween, BLINK_MS, TEXT_CHANGE};
use island_core::status::wifi_glyph;
use island_core::wifi::{password_ok, Security};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;

const WISH_RADIO: Duration = Duration::from_secs(4);
const WHEEL_STEP: f32 = 64.0;
const LOCK: &str = "\u{E72E}";
const SHOW: &str = "\u{E890}";
const HIDE: &str = "\u{ED1A}";

/// One row of the list: a network, or a message (with a link to open when clicked).
enum Entry {
    Net(Network),
    Message(&'static str, Option<&'static str>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Spot {
    Switch,
    Row(usize),
    Show,
    Cancel,
    Connect,
    Link,
}

struct Field {
    ssid: String,
    text: Secret,
    show: bool,
    /// Last keystroke, for the caret's blink.
    typed: Instant,
}

pub struct Wifi {
    send: fn(Command),
    radio: Option<(bool, Instant)>,
    field: Option<Field>,
    scroll: Tween,
    hovers: Hovers<Spot>,
    /// The last connect result seen (None until the first snapshot), so only a new
    /// "wrong password" opens the field, once.
    seen: Option<Option<(String, ConnectState)>>,
}

struct Layout {
    header: Rect,
    current: Option<Rect>,
    caption: Rect,
    list: Rect,
    rows: Vec<Rect>,
    field: Option<Rect>,
    content: f32,
    link: Rect,
    height: f32,
}

fn radio_on(v: &Snapshot) -> bool {
    v.wifi.as_ref().is_some_and(|w| w.on)
}

/// The network in use, and the rows of the list below it.
fn entries(v: &Snapshot) -> (Option<Network>, Vec<Entry>) {
    if !radio_on(v) {
        return (None, vec![Entry::Message("Wi-Fi mati", None)]);
    }
    match &v.networks {
        None => (None, vec![Entry::Message("Mencari…", None)]),
        Some(Err(ListError::Denied)) => (None, vec![Entry::Message("Nyalakan akses lokasi untuk melihat jaringan", Some("ms-settings:privacy-location"))]),
        Some(Err(ListError::Other)) => (None, vec![Entry::Message("Tidak bisa membaca daftar jaringan", None)]),
        Some(Ok(list)) => {
            let current = list.iter().find(|n| n.connected).cloned();
            let others: Vec<Entry> = list.iter().filter(|n| !n.connected).cloned().map(Entry::Net).collect();
            if others.is_empty() {
                (current, vec![Entry::Message("Tidak ada jaringan lain", None)])
            } else {
                (current, others)
            }
        }
    }
}

fn status_text(state: ConnectState) -> Option<&'static str> {
    match state {
        ConnectState::Connecting => Some("Menyambung…"),
        ConnectState::WrongPassword => Some("Password salah"),
        ConnectState::Failed => Some("Tidak bisa tersambung"),
        ConnectState::Connected => None,
    }
}

impl Wifi {
    pub fn new(send: fn(Command)) -> Wifi {
        send(Command::WifiList(true));
        Wifi { send, radio: None, field: None, scroll: Tween::rest(0.0), hovers: Hovers::default(), seen: None }
    }

    /// The snapshot with a fresh radio switch on top.
    fn view(&self, v: &Snapshot) -> Snapshot {
        let mut s = v.clone();
        if let (Some(w), Some((on, _))) = (s.wifi.as_mut(), self.radio.filter(|(_, t)| t.elapsed() < WISH_RADIO)) {
            w.on = on;
            w.connected &= on;
        }
        s
    }

    fn layout(&self, v: &Snapshot, now: Instant) -> (Layout, Option<Network>, Vec<Entry>) {
        let (current, list) = entries(v);
        let header = (PAD, PAD, WIDTH - PAD, PAD + 24.0);
        let mut y = header.3 + 8.0;
        let current_r = current.as_ref().map(|_| {
            let r = (PAD, y, WIDTH - PAD, y + 36.0);
            y = r.3 + 8.0;
            r
        });
        let caption = (PAD, y, WIDTH - PAD, y + 18.0);
        let top = caption.3 + 4.0;
        let expanded = self.field.as_ref().and_then(|f| list.iter().position(|e| matches!(e, Entry::Net(n) if n.ssid == f.ssid)));
        let (rows, field, view, content) = wifi_list(list.len(), expanded, self.scroll.value(now), top);
        let link_top = top + view + 8.0;
        let link = (PAD, link_top, WIDTH - PAD, link_top + 30.0);
        let l = Layout { header, current: current_r, caption, list: (PAD, top, WIDTH - PAD, top + view), rows, field, content, link, height: link.3 + PAD };
        (l, current, list)
    }

    fn spot_at(&self, v: &Snapshot, x: f32, y: f32, now: Instant) -> Option<Spot> {
        let (l, _, list) = self.layout(v, now);
        let h = l.header;
        if v.wifi.is_some() && contains((h.2 - 44.0, h.1, h.2, h.3), x, y) {
            return Some(Spot::Switch);
        }
        if contains(link_box(l.link), x, y) {
            return Some(Spot::Link);
        }
        if !contains(l.list, x, y) {
            return None;
        }
        if let (Some(f), Some(field)) = (l.field, &self.field) {
            if contains(f, x, y) {
                let (input, cancel, connect) = field_parts(f);
                if contains((input.2 - 30.0, input.1, input.2, input.3), x, y) {
                    return Some(Spot::Show);
                }
                if contains(cancel, x, y) {
                    return Some(Spot::Cancel);
                }
                let ok = list.iter().any(|e| matches!(e, Entry::Net(n) if n.ssid == field.ssid && password_ok(n.security, field.text.as_str())));
                return (ok && contains(connect, x, y)).then_some(Spot::Connect);
            }
        }
        l.rows.iter().position(|r| contains(*r, x, y)).map(Spot::Row)
    }

    fn connect(&mut self, ssid: &str) {
        if let Some(f) = self.field.take() {
            (self.send)(Command::WifiConnect(ssid.to_string(), Some(Arc::new(f.text))));
        }
    }

    fn submit(&mut self, v: &Snapshot) {
        let Some(f) = &self.field else { return };
        let ok = entries(v).1.iter().any(|e| matches!(e, Entry::Net(n) if n.ssid == f.ssid && password_ok(n.security, f.text.as_str())));
        if ok {
            let ssid = f.ssid.clone();
            self.connect(&ssid);
        }
    }

    fn open_field(&mut self, ssid: &str) {
        self.field = Some(Field { ssid: ssid.to_string(), text: Secret::empty(), show: false, typed: Instant::now() });
    }
}

/// What Windows takes in a WPA passphrase: printable ASCII (32..=126).
fn passphrase_char(c: char) -> bool {
    (' '..='~').contains(&c)
}

/// The password box, the Cancel button and the Connect button inside the field area.
fn field_parts(f: Rect) -> (Rect, Rect, Rect) {
    let input = (f.0 + 8.0, f.1 + 6.0, f.2 - 8.0, f.1 + 36.0);
    let mid = (f.0 + f.2) / 2.0;
    (input, (f.0 + 8.0, f.1 + 42.0, mid - 4.0, f.1 + 68.0), (mid + 4.0, f.1 + 42.0, f.2 - 8.0, f.1 + 68.0))
}

impl Page for Wifi {
    fn id(&self) -> PageId {
        PageId::Wifi
    }

    fn width(&self) -> f32 {
        WIDTH
    }

    fn height(&self, v: &Snapshot) -> f32 {
        self.layout(&self.view(v), Instant::now()).0.height
    }

    fn draw(&mut self, ui: &mut Ui, v: &Snapshot) {
        let v = self.view(v);
        let now = ui.now;
        let (l, current, list) = self.layout(&v, now);
        let connect = v.connect.clone();

        let h = l.header;
        ui.label("Wi-Fi", Font::Text, h, false, 0.95);
        if v.wifi.is_some() {
            let on = radio_on(&v);
            let sw = (h.2 - 40.0, h.1 + 2.0, h.2, h.3 - 2.0);
            let sr = ui.at(sw);
            let lit = self.hovers.lit(Spot::Switch, now).min(1.0);
            ui.canvas.rounded(sr, 10.0 * ui.scale, if on { ACCENT } else { WHITE }, (if on { 1.0 } else { 0.2 + 0.1 * lit }) * ui.alpha, None);
            let mid = (sw.1 + sw.3) / 2.0;
            let c = ui.point(if on { sw.2 - 10.0 } else { sw.0 + 10.0 }, mid);
            ui.canvas.circle(c, 8.0 * ui.scale, WHITE, ui.alpha);
        }

        if let (Some(r), Some(n)) = (l.current, &current) {
            ui.card(r, 0.0);
            ui.label(&wifi_glyph(true, n.signal).to_string(), Font::Icon, (r.0 + 10.0, r.1, r.0 + 30.0, r.3), false, 0.95);
            ui.label(&n.ssid, Font::Text, (r.0 + 38.0, r.1, r.2 - 54.0, r.3), false, 0.95);
            let cr = ui.at((r.2 - 28.0, r.1, r.2 - 8.0, r.3));
            ui.canvas.text_in(CHECK, Font::Icon, cr, true, ACCENT, ui.alpha);
            if n.security != Security::Open {
                ui.label(LOCK, Font::Icon, (r.2 - 50.0, r.1, r.2 - 30.0, r.3), true, 0.5);
            }
        }

        ui.label("Jaringan lain", Font::Body, l.caption, false, 0.55);
        let clip = ui.at(l.list);
        ui.canvas.clip(clip);
        for (i, (r, e)) in l.rows.iter().zip(&list).enumerate() {
            if r.3 < l.list.1 || r.1 > l.list.3 {
                continue;
            }
            match e {
                Entry::Message(text, uri) => {
                    if uri.is_some() {
                        ui.hover_box(*r, self.hovers.lit(Spot::Row(i), now));
                    }
                    ui.label(text, Font::Body, (r.0 + 10.0, r.1, r.2 - 10.0, r.3), false, if uri.is_some() { 0.85 } else { 0.55 });
                }
                Entry::Net(n) => {
                    ui.hover_box(*r, self.hovers.lit(Spot::Row(i), now));
                    ui.label(&wifi_glyph(true, n.signal).to_string(), Font::Icon, (r.0 + 10.0, r.1, r.0 + 30.0, r.3), false, 0.85);
                    let status = connect.as_ref().filter(|(s, _)| *s == n.ssid).and_then(|(_, st)| status_text(*st));
                    let right = if status.is_some() { 120.0 } else { 30.0 };
                    ui.label(&n.ssid, Font::Body, (r.0 + 38.0, r.1, r.2 - right, r.3), false, 0.9);
                    match status {
                        Some(t) => ui.label(t, Font::Small, (r.2 - 116.0, r.1, r.2 - 8.0, r.3), true, 0.65),
                        None if n.security != Security::Open => ui.label(LOCK, Font::Icon, (r.2 - 28.0, r.1, r.2 - 8.0, r.3), true, 0.5),
                        None => {}
                    }
                }
            }
        }
        if let (Some(f), Some(field)) = (l.field, &self.field) {
            let (input, cancel, connect_r) = field_parts(f);
            let ir = ui.at(input);
            ui.canvas.rounded(ir, 6.0 * ui.scale, WHITE, 0.1 * ui.alpha, Some((ACCENT, 0.8 * ui.alpha)));
            ui.canvas.focus_ring(ir, 6.0 * ui.scale, ACCENT, ui.alpha);
            // Shown, the password is drawn straight from the Secret (no copy); hidden, as dots.
            let dots;
            let shown = if field.show {
                field.text.as_str()
            } else {
                dots = "•".repeat(field.text.chars());
                dots.as_str()
            };
            let text_r = (input.0 + 10.0, input.1, input.2 - 34.0, input.3);
            if shown.is_empty() {
                ui.label("Password", Font::Body, text_r, false, 0.4);
            } else {
                ui.label(shown, Font::Body, text_r, false, 0.95);
            }
            if caret_on(now.saturating_duration_since(field.typed)) {
                let caret = (text_r.0 + ui.canvas.measure(shown, Font::Body) / ui.scale).min(text_r.2) - if shown.is_empty() { 3.0 } else { 0.0 };
                ui.label("|", Font::Body, (caret, text_r.1, text_r.2 + 8.0, text_r.3), false, 0.95);
            }
            let eye = (input.2 - 30.0, input.1, input.2, input.3);
            ui.hover_box(eye, self.hovers.lit(Spot::Show, now));
            ui.centered(if field.show { HIDE } else { SHOW }, Font::Icon, eye, WHITE, 0.8);
            ui.hover_box(cancel, self.hovers.lit(Spot::Cancel, now).max(0.4));
            ui.centered("Batal", Font::Body, cancel, WHITE, 0.9);
            let ok = list.iter().any(|e| matches!(e, Entry::Net(n) if n.ssid == field.ssid && password_ok(n.security, field.text.as_str())));
            let cr = ui.at(connect_r);
            let lit = self.hovers.lit(Spot::Connect, now).min(1.0);
            ui.canvas.rounded(cr, 5.0 * ui.scale, ACCENT, (if ok { 0.85 + 0.15 * lit } else { 0.3 }) * ui.alpha, None);
            ui.centered("Sambung", Font::Body, connect_r, WHITE, if ok { 1.0 } else { 0.5 });
        }
        ui.canvas.unclip();
        ui.link(l.link, "Pengaturan Wi-Fi…", self.hovers.lit(Spot::Link, now));
    }

    fn hover(&mut self, pt: Option<(f32, f32)>, v: &Snapshot, now: Instant) -> bool {
        let v = self.view(v);
        let spot = pt.and_then(|(x, y)| self.spot_at(&v, x, y, now));
        self.hovers.set(spot, now)
    }

    fn down(&mut self, (x, y): (f32, f32), v: &Snapshot, now: Instant) -> bool {
        self.hovers.pressed = self.spot_at(&self.view(v), x, y, now);
        false
    }

    fn up(&mut self, (x, y): (f32, f32), v: &Snapshot, now: Instant) -> Action {
        let v = self.view(v);
        let pressed = self.hovers.pressed.take();
        let spot = self.spot_at(&v, x, y, now);
        if spot != pressed {
            return Action::None;
        }
        match spot {
            Some(Spot::Switch) => {
                let on = !radio_on(&v);
                self.radio = Some((on, Instant::now()));
                (self.send)(Command::SetWifi(on));
            }
            Some(Spot::Link) => return Action::Uri("ms-settings:network-wifi"),
            Some(Spot::Show) => {
                if let Some(f) = self.field.as_mut() {
                    f.show = !f.show;
                }
            }
            Some(Spot::Cancel) => self.field = None,
            Some(Spot::Connect) => self.submit(&v),
            Some(Spot::Row(i)) => match entries(&v).1.into_iter().nth(i) {
                Some(Entry::Message(_, Some(uri))) => return Action::Uri(uri),
                Some(Entry::Net(n)) => match (n.security, &n.profile) {
                    (Security::Enterprise, _) => return Action::Uri("ms-availablenetworks:"),
                    (Security::Open, _) | (_, Some(_)) => {
                        self.field = None;
                        (self.send)(Command::WifiConnect(n.ssid.clone(), None));
                    }
                    (Security::Personal, None) => {
                        if self.field.as_ref().is_some_and(|f| f.ssid == n.ssid) {
                            self.field = None;
                        } else {
                            self.open_field(&n.ssid);
                        }
                    }
                },
                _ => {}
            },
            None => {}
        }
        Action::None
    }

    fn wheel(&mut self, _pt: (f32, f32), notches: f32, v: &Snapshot, now: Instant) -> bool {
        let (l, ..) = self.layout(&self.view(v), now);
        let max = (l.content - (l.list.3 - l.list.1)).max(0.0);
        let target = (self.scroll.target() - notches * WHEEL_STEP).clamp(0.0, max);
        self.scroll.to(target, TEXT_CHANGE, ease_out_cubic, now);
        self.hovers.set(None, now);
        true
    }

    fn key(&mut self, vk: u32, v: &Snapshot, _now: Instant) -> bool {
        match vk {
            // Esc closes the field first, the popover on a second press.
            0x1B => self.field.take().is_some(),
            0x0D if self.field.is_some() => {
                self.submit(&self.view(v));
                true
            }
            _ => false,
        }
    }

    fn char(&mut self, c: char, now: Instant) -> bool {
        let Some(f) = self.field.as_mut() else { return false };
        f.typed = now;
        match c {
            '\u{8}' => f.text.pop(),
            '\u{16}' => {
                if let Some(t) = clipboard_text(HWND::default()) {
                    for ch in t.chars().filter(|c| passphrase_char(*c)) {
                        if !f.text.push(ch) {
                            break;
                        }
                    }
                    let mut bytes = t.into_bytes();
                    bytes.fill(0);
                    std::hint::black_box(&bytes);
                }
            }
            c if passphrase_char(c) => {
                f.text.push(c);
            }
            _ => return false,
        }
        true
    }

    fn busy(&mut self, now: Instant) -> bool {
        let hovering = self.hovers.busy(now);
        hovering || !self.scroll.done(now)
    }

    /// The password caret blinks while the field is open.
    fn live_ms(&self, _v: &Snapshot) -> Option<u32> {
        self.field.is_some().then_some(BLINK_MS)
    }

    fn snapshot(&mut self, v: &Snapshot) -> bool {
        // A saved network whose password no longer works: ask for the new one, once per result.
        let first = self.seen.is_none();
        if self.seen.as_ref() != Some(&v.connect) {
            self.seen = Some(v.connect.clone());
            if let (false, Some((ssid, ConnectState::WrongPassword))) = (first, &v.connect) {
                self.open_field(ssid);
            }
        }
        // The network being typed for left the list: drop the field (it would be invisible).
        if let (Some(f), Some(Ok(list))) = (&self.field, &v.networks) {
            if !list.iter().any(|n| n.ssid == f.ssid) {
                self.field = None;
            }
        }
        // A shorter list: never stay scrolled past its end.
        let now = Instant::now();
        let (l, ..) = self.layout(&self.view(v), now);
        let max = (l.content - (l.list.3 - l.list.1)).max(0.0);
        if self.scroll.target() > max {
            self.scroll.to(max, TEXT_CHANGE, ease_out_cubic, now);
        }
        true
    }

    fn closed(&mut self) {
        self.field = None;
        (self.send)(Command::WifiList(false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::Wifi as Radio;

    fn on() -> Snapshot {
        Snapshot { wifi: Some(Radio { on: true, connected: false, ssid: String::new(), signal: 0 }), ..Snapshot::default() }
    }

    fn page() -> Wifi {
        Wifi::new(|_| {})
    }

    #[test]
    fn location_row_when_denied() {
        let mut v = on();
        v.networks = Some(Err(ListError::Denied));
        let (current, list) = entries(&v);
        assert!(current.is_none());
        assert!(matches!(list.as_slice(), [Entry::Message(_, Some("ms-settings:privacy-location"))]));
        assert_eq!(page().layout(&v, Instant::now()).0.rows.len(), 1);
    }

    #[test]
    fn wrong_password_opens_field_once() {
        let mut p = page();
        let mut v = on();
        p.snapshot(&v);
        v.connect = Some(("Rumah".into(), ConnectState::WrongPassword));
        p.snapshot(&v);
        assert_eq!(p.field.as_ref().map(|f| f.ssid.as_str()), Some("Rumah"));
        p.field = None;
        p.snapshot(&v);
        assert!(p.field.is_none(), "the same result must not reopen the field");
    }

    #[test]
    fn an_old_result_does_not_reopen_the_field() {
        let mut p = page();
        let mut v = on();
        v.connect = Some(("Rumah".into(), ConnectState::WrongPassword));
        p.snapshot(&v);
        assert!(p.field.is_none(), "a result from before this page opened");
    }

    fn nets(n: usize) -> Snapshot {
        let mut v = on();
        let list = (0..n)
            .map(|i| Network { ssid: format!("N{i}"), signal: 50, security: Security::Personal, sae: false, profile: None, connected: false })
            .collect();
        v.networks = Some(Ok(list));
        v
    }

    #[test]
    fn scroll_follows_a_shrinking_list() {
        let mut p = page();
        let big = nets(20);
        p.snapshot(&big);
        p.wheel((0.0, 0.0), -10.0, &big, Instant::now());
        assert!(p.scroll.target() > 0.0);
        p.snapshot(&nets(2));
        assert_eq!(p.scroll.target(), 0.0);
    }

    #[test]
    fn field_closes_when_its_network_leaves() {
        let mut p = page();
        p.snapshot(&nets(3));
        p.open_field("N2");
        p.snapshot(&nets(2));
        assert!(p.field.is_none());
    }

    #[test]
    fn only_printable_ascii_goes_into_the_password() {
        let mut p = page();
        p.open_field("N0");
        p.char('é', Instant::now());
        p.char('a', Instant::now());
        p.char('\u{7F}', Instant::now());
        assert_eq!(p.field.as_ref().unwrap().text.as_str(), "a");
    }

    #[test]
    fn esc_collapses_field_then_closes() {
        let mut p = page();
        p.open_field("Rumah");
        assert!(p.char('a', Instant::now()));
        assert!(p.key(0x1B, &on(), Instant::now()));
        assert!(p.field.is_none());
        assert!(!p.key(0x1B, &on(), Instant::now()));
    }
}
