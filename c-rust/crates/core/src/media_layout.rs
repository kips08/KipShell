//! Where things sit in the media panel (DIPs from its top-left), from the mod's media panel:
//! 400 wide, padding 16, a 96 px cover, the progress bar 18 under it, buttons 28 under that.

use crate::control_layout::Rect;

pub const WIDTH: f32 = 400.0;
pub const PAD: f32 = 16.0;
const COVER: f32 = 96.0;
const BAR_GAP: f32 = 18.0;
const BUTTONS_GAP: f32 = 28.0;
const SMALL: f32 = 44.0;
const BIG: f32 = 52.0;
const BUTTON_GAP: f32 = 18.0;
const LIST_GAP: f32 = 12.0;
pub const LIST: f32 = 330.0;

pub struct Player {
    pub cover: Rect,
    pub title: Rect,
    pub artist: Rect,
    pub app: Rect,
    /// The progress track (4 px); its hit area is padded 8 above and below.
    pub bar: Rect,
    pub times: Rect,
    pub prev: Rect,
    pub play: Rect,
    pub next: Rect,
    /// Top-right: switches to the lyrics.
    pub lyrics: Rect,
    pub height: f32,
}

impl Player {
    pub fn new() -> Player {
        let cover = (PAD, PAD, PAD + COVER, PAD + COVER);
        let (tx, ty) = (cover.2 + 14.0, cover.1 + 14.0);
        let right = WIDTH - PAD - 30.0;
        let bar_y = cover.3 + BAR_GAP;
        let bar = (PAD, bar_y, WIDTH - PAD, bar_y + 4.0);
        let cy = bar.3 + BUTTONS_GAP + BIG / 2.0;
        let mid = WIDTH / 2.0;
        let circle = |cx: f32, d: f32| (cx - d / 2.0, cy - d / 2.0, cx + d / 2.0, cy + d / 2.0);
        let side = BIG / 2.0 + BUTTON_GAP + SMALL / 2.0;
        Player {
            cover,
            title: (tx, ty, right, ty + 20.0),
            artist: (tx, ty + 20.0, right, ty + 40.0),
            app: (tx, ty + 40.0, right, ty + 60.0),
            bar,
            times: (PAD, bar.3 + 4.0, WIDTH - PAD, bar.3 + 20.0),
            prev: circle(mid - side, SMALL),
            play: circle(mid, BIG),
            next: circle(mid + side, SMALL),
            lyrics: (WIDTH - PAD - 28.0, PAD, WIDTH - PAD, PAD + 28.0),
            height: cy + BIG / 2.0 + PAD,
        }
    }
}

impl Default for Player {
    fn default() -> Player {
        Player::new()
    }
}

pub struct Lyrics {
    /// Title and artist; a click goes back to the player.
    pub header: Rect,
    pub list: Rect,
    pub footer: Rect,
    pub height: f32,
}

impl Lyrics {
    pub fn new() -> Lyrics {
        let header = (PAD, PAD, WIDTH - PAD, PAD + 38.0);
        let list = (PAD, header.3 + LIST_GAP, WIDTH - PAD, header.3 + LIST_GAP + LIST);
        let footer = (PAD, list.3 + 8.0, WIDTH - PAD, list.3 + 26.0);
        Lyrics { header, list, footer, height: footer.3 + PAD - 4.0 }
    }
}

impl Default for Lyrics {
    fn default() -> Lyrics {
        Lyrics::new()
    }
}

/// Lines of `heights` stacked with `gap` between: each line's top, and the total height.
pub fn stack(heights: &[f32], gap: f32) -> (Vec<f32>, f32) {
    let mut tops = Vec::with_capacity(heights.len());
    let mut y = 0.0;
    for (i, h) in heights.iter().enumerate() {
        if i > 0 {
            y += gap;
        }
        tops.push(y);
        y += h;
    }
    (tops, y)
}

/// The scroll offset that centres a line (`top`, `height`) in a list `view` tall, kept in range.
pub fn follow(top: f32, height: f32, view: f32, total: f32) -> f32 {
    clamp_scroll(top + height / 2.0 - view / 2.0, view, total)
}

pub fn clamp_scroll(offset: f32, view: f32, total: f32) -> f32 {
    offset.clamp(0.0, (total - view).max(0.0))
}

/// The track position under `x` on `bar`, in seconds of `duration`.
pub fn seek_at(bar: Rect, x: f32, duration: f64) -> f64 {
    let k = ((x - bar.0) / (bar.2 - bar.0)).clamp(0.0, 1.0) as f64;
    k * duration.max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_buttons_are_centred_and_the_panel_ends_below_them() {
        let p = Player::new();
        assert_eq!((p.play.0 + p.play.2) / 2.0, WIDTH / 2.0);
        assert_eq!(p.prev.2 + BUTTON_GAP, p.play.0);
        assert_eq!(p.play.2 + BUTTON_GAP, p.next.0);
        assert_eq!(p.bar.1, p.cover.3 + 18.0);
        assert_eq!(p.play.1, p.bar.3 + 28.0);
        assert_eq!(p.height, p.play.3 + PAD);
    }

    #[test]
    fn lyrics_list_is_330_under_the_header() {
        let l = Lyrics::new();
        assert_eq!(l.list.3 - l.list.1, LIST);
        assert_eq!(l.list.1, l.header.3 + 12.0);
        assert!(l.footer.1 > l.list.3 && l.height > l.footer.3);
    }

    #[test]
    fn stack_puts_gaps_between_lines_only() {
        assert_eq!(stack(&[21.0, 26.0, 21.0], 10.0), (vec![0.0, 31.0, 67.0], 88.0));
        assert_eq!(stack(&[], 10.0), (vec![], 0.0));
    }

    #[test]
    fn follow_centres_the_line_but_never_scrolls_past_the_ends() {
        assert_eq!(follow(400.0, 20.0, 300.0, 1000.0), 260.0);
        assert_eq!(follow(10.0, 20.0, 300.0, 1000.0), 0.0);
        assert_eq!(follow(990.0, 20.0, 300.0, 1000.0), 700.0);
        assert_eq!(follow(50.0, 20.0, 300.0, 200.0), 0.0);
    }

    #[test]
    fn seek_at_maps_the_bar_to_the_track() {
        let bar = (16.0, 0.0, 384.0, 4.0);
        assert_eq!(seek_at(bar, 200.0, 368.0), 184.0);
        assert_eq!(seek_at(bar, 0.0, 368.0), 0.0);
        assert_eq!(seek_at(bar, 999.0, 368.0), 368.0);
    }
}
