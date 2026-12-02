//! The KipShell menu under the bar's leftmost logo (macOS's Apple menu): a header, then groups of
//! rows, each with its glyph in a small tinted square.

use super::ui::{Hovers, Ui, ACCENT, WHITE};
use super::{Action, Page, PageId};
use crate::canvas::{Face, Font};
use crate::power::Power;
use crate::system::Snapshot;
use island_core::bar::Rgb;
use island_core::control_layout::{contains, Rect};
use std::time::Instant;

const WIDTH: f32 = 248.0;
const INSET: f32 = 6.0;
const HEADER: f32 = 58.0;
const LOGO_TILE: Rgb = Rgb(0x1e, 0x29, 0x3b);
const LOGO_MOON: Rgb = Rgb(0xfd, 0xe6, 0x8a);
const ROW: f32 = 30.0;
/// The space a separator takes between two groups.
const GAP: f32 = 11.0;
const BOTTOM: f32 = 6.0;
const TILE: f32 = 22.0;
const GLYPH: Font = Font::Sized(Face::Icons, false, 115);

#[derive(Clone, Copy)]
enum Do {
    Settings,
    Notes,
    Uri(&'static str),
    Power(Power),
}

struct Row {
    glyph: &'static str,
    label: &'static str,
    tint: Rgb,
    act: Do,
}

const fn row(glyph: &'static str, label: &'static str, tint: Rgb, act: Do) -> Row {
    Row { glyph, label, tint, act }
}

// macOS system colours.
const GRAY: Rgb = Rgb(142, 142, 147);
const ORANGE: Rgb = Rgb(255, 159, 10);
const BLUE: Rgb = Rgb(10, 132, 255);
const GREEN: Rgb = Rgb(48, 209, 88);
const INDIGO: Rgb = Rgb(94, 92, 230);
const PURPLE: Rgb = Rgb(191, 90, 242);
const TEAL: Rgb = Rgb(64, 200, 224);
const RED: Rgb = Rgb(255, 69, 58);

/// The groups, top to bottom (Segoe Fluent Icons glyphs).
const GROUPS: [&[Row]; 3] = [
    &[
        row("\u{E713}", "Pengaturan KipShell…", GRAY, Do::Settings),
        row("\u{E73A}", "Notes & To-do", ORANGE, Do::Notes),
    ],
    &[
        row("\u{E770}", "Pengaturan Windows…", BLUE, Do::Uri("ms-settings:")),
        row("\u{E9D9}", "Pengelola Tugas", GREEN, Do::Uri("taskmgr.exe")),
    ],
    &[
        row("\u{E72E}", "Kunci Layar", INDIGO, Do::Power(Power::Lock)),
        row("\u{E708}", "Tidur", PURPLE, Do::Power(Power::Sleep)),
        row("\u{E72C}", "Mulai Ulang…", TEAL, Do::Power(Power::Restart)),
        row("\u{E7E8}", "Matikan…", RED, Do::Power(Power::ShutDown)),
        row("\u{E748}", "Keluar…", GRAY, Do::Power(Power::SignOut)),
    ],
];

fn rows() -> impl Iterator<Item = &'static Row> {
    GROUPS.iter().flat_map(|g| g.iter())
}

/// Each row's rect in order, the separators' y, and the page's height.
fn layout() -> (Vec<Rect>, Vec<f32>, f32) {
    let (mut rects, mut lines, mut y) = (Vec::new(), vec![HEADER - GAP / 2.0], HEADER);
    for (i, g) in GROUPS.iter().enumerate() {
        if i > 0 {
            lines.push(y + GAP / 2.0);
            y += GAP;
        }
        for _ in g.iter() {
            rects.push((INSET, y, WIDTH - INSET, y + ROW));
            y += ROW;
        }
    }
    (rects, lines, y + BOTTOM)
}

fn row_at(x: f32, y: f32) -> Option<usize> {
    layout().0.iter().position(|r| contains(*r, x, y))
}

#[derive(Default)]
pub struct Menu {
    hovers: Hovers<usize>,
}

impl Page for Menu {
    fn id(&self) -> PageId {
        PageId::Menu
    }

    fn width(&self) -> f32 {
        WIDTH
    }

    fn height(&self, _v: &Snapshot) -> f32 {
        layout().2
    }

    fn draw(&mut self, ui: &mut Ui, _v: &Snapshot) {
        let (rects, lines, _) = layout();
        let (s, a) = (ui.scale, ui.alpha);
        // Header: the KipShell logo (assets/logo/kipshell-icon.svg, a bar and a crescent forming a K),
        // its name and a caption. The SVG's 140-unit box maps onto the 34 DIP tile.
        let mr = ui.at((14.0, 12.0, 48.0, 46.0));
        let k = (mr.2 - mr.0) / 140.0;
        let p = |x: f32, y: f32| (mr.0 + x * k, mr.1 + y * k);
        ui.canvas.rounded(mr, 34.0 * k, LOGO_TILE, a, None);
        let (b0, b1) = (p(34.5, 26.0), p(52.5, 114.0));
        ui.canvas.rounded((b0.0, b0.1, b1.0, b1.1), 9.0 * k, WHITE, a, None);
        ui.canvas.circle(p(86.5, 70.0), 36.0 * k, LOGO_MOON, a);
        ui.canvas.circle(p(109.5, 70.0), 31.0 * k, LOGO_TILE, a);
        ui.label("KipShell", Font::Text, (58.0, 13.0, WIDTH - 14.0, 30.0), false, 0.95);
        let caption = concat!("Bar & dock bergaya macOS · v", env!("CARGO_PKG_VERSION"));
        ui.label(caption, Font::Small, (58.0, 30.0, WIDTH - 14.0, 45.0), false, 0.55);
        for y in lines {
            let (p, q) = (ui.point(14.0, y), ui.point(WIDTH - 14.0, y));
            ui.canvas.line(p, q, WHITE, 0.12 * a, s.max(1.0));
        }
        for (i, (r, row)) in rects.iter().zip(rows()).enumerate() {
            // The selection: macOS's accent fill, full while pressed.
            let lit = self.hovers.lit(i, ui.now);
            if lit > 0.001 {
                let k = if lit > 1.0 { 1.0 } else { 0.85 * lit };
                ui.canvas.rounded(ui.at(*r), 7.0 * s, ACCENT, k * a, None);
            }
            let mid = (r.1 + r.3) / 2.0;
            let tile = (r.0 + 8.0, mid - TILE / 2.0, r.0 + 8.0 + TILE, mid + TILE / 2.0);
            ui.canvas.rounded(ui.at(tile), 6.0 * s, row.tint, a, None);
            ui.centered(row.glyph, GLYPH, tile, WHITE, 1.0);
            ui.label(row.label, Font::Title, (tile.2 + 10.0, r.1, r.2 - 8.0, r.3), false, 0.95);
        }
    }

    fn hover(&mut self, pt: Option<(f32, f32)>, _v: &Snapshot, now: Instant) -> bool {
        self.hovers.set(pt.and_then(|(x, y)| row_at(x, y)), now)
    }

    fn down(&mut self, (x, y): (f32, f32), _v: &Snapshot, _now: Instant) -> bool {
        self.hovers.pressed = row_at(x, y);
        false
    }

    fn up(&mut self, (x, y): (f32, f32), _v: &Snapshot, _now: Instant) -> Action {
        let pressed = self.hovers.pressed.take();
        let Some(i) = pressed.filter(|i| row_at(x, y) == Some(*i)) else { return Action::None };
        match rows().nth(i).map(|r| r.act) {
            Some(Do::Settings) => Action::Settings,
            Some(Do::Notes) => Action::OpenTodo(None),
            Some(Do::Uri(u)) => Action::Uri(u),
            Some(Do::Power(p)) => Action::Power(p),
            None => Action::None,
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
    fn rows_do_not_overlap_and_fit_the_page() {
        let (rects, lines, height) = layout();
        assert_eq!(rects.len(), rows().count());
        assert_eq!(lines.len(), GROUPS.len());
        for w in rects.windows(2) {
            assert!(w[0].3 <= w[1].1);
        }
        assert!(rects.last().unwrap().3 < height);
        assert!(rects[0].1 >= HEADER);
    }

    #[test]
    fn a_click_runs_the_row_under_it() {
        let mut m = Menu::default();
        let (rects, ..) = layout();
        let now = Instant::now();
        let v = Snapshot::default();
        let mid = |r: Rect| ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0);
        m.down(mid(rects[0]), &v, now);
        assert!(matches!(m.up(mid(rects[0]), &v, now), Action::Settings));
        let shut_down = rows().position(|r| matches!(r.act, Do::Power(Power::ShutDown))).unwrap();
        m.down(mid(rects[shut_down]), &v, now);
        assert!(matches!(m.up(mid(rects[shut_down]), &v, now), Action::Power(Power::ShutDown)));
        // Released over another row: nothing.
        m.down(mid(rects[0]), &v, now);
        assert!(matches!(m.up(mid(rects[1]), &v, now), Action::None));
    }
}
