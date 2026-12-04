//! Where things sit in the media panel (DIPs from its top-left): 400 wide, its content in
//! Control Center style cards 10 in from the panel edge. The player has an info card (96 px
//! cover, title) and a controls card (progress bar, buttons); the lyrics a header over a list card.

use crate::control_layout::Rect;

pub const WIDTH: f32 = 400.0;
/// The cards' distance from the panel edge.
pub const EDGE: f32 = 10.0;
/// Content inset inside a card.
pub const INNER: f32 = 14.0;
/// Content's distance from the panel edge.
pub const PAD: f32 = EDGE + INNER;
pub const CARD_GAP: f32 = 10.0;
const COVER: f32 = 96.0;
const BAR_TOP: f32 = 20.0;
const BUTTONS_GAP: f32 = 24.0;
const SMALL: f32 = 44.0;
const BIG: f32 = 52.0;
const BUTTON_GAP: f32 = 18.0;
pub const LIST: f32 = 330.0;

pub struct Player {
    /// Cover, title, artist, app and the lyrics button.
    pub info_card: Rect,
    /// Progress bar, times and the buttons.
    pub controls_card: Rect,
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
        let info_card = (EDGE, EDGE, WIDTH - EDGE, cover.3 + INNER);
        let (tx, ty) = (cover.2 + 14.0, cover.1 + 14.0);
        let right = WIDTH - PAD - 30.0;
        let top = info_card.3 + CARD_GAP;
        let bar_y = top + BAR_TOP;
        let bar = (PAD, bar_y, WIDTH - PAD, bar_y + 4.0);
        let cy = bar.3 + BUTTONS_GAP + BIG / 2.0;
        let mid = WIDTH / 2.0;
        let circle = |cx: f32, d: f32| (cx - d / 2.0, cy - d / 2.0, cx + d / 2.0, cy + d / 2.0);
        let side = BIG / 2.0 + BUTTON_GAP + SMALL / 2.0;
        let controls_card = (EDGE, top, WIDTH - EDGE, cy + BIG / 2.0 + 12.0);
        Player {
            info_card,
            controls_card,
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
            height: controls_card.3 + EDGE,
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
    /// The card around the list.
    pub card: Rect,
    pub list: Rect,
    pub footer: Rect,
    pub height: f32,
}

impl Lyrics {
    pub fn new() -> Lyrics {
        let header = (PAD, EDGE + 8.0, WIDTH - PAD, EDGE + 46.0);
        let card = (EDGE, header.3 + CARD_GAP, WIDTH - EDGE, header.3 + CARD_GAP + LIST + 16.0);
        // Lines inset 8 more inside the list, so their text lines up with the header.
        let list = (EDGE + 6.0, card.1 + 8.0, WIDTH - EDGE - 6.0, card.1 + 8.0 + LIST);
        let footer = (PAD, card.3 + 8.0, WIDTH - PAD, card.3 + 26.0);
        Lyrics { header, card, list, footer, height: footer.3 + EDGE }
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
        assert_eq!(p.play.1, p.bar.3 + BUTTONS_GAP);
        assert_eq!(p.height, p.controls_card.3 + EDGE);
    }

    #[test]
    fn player_content_sits_inside_its_two_cards() {
        let p = Player::new();
        let inside = |r: Rect, c: Rect| r.0 >= c.0 + INNER && r.2 <= c.2 - INNER && r.1 >= c.1 + 8.0 && r.3 <= c.3 - 8.0;
        assert_eq!((p.info_card.0, p.info_card.1, p.info_card.2), (EDGE, EDGE, WIDTH - EDGE));
        assert!(inside(p.cover, p.info_card) && inside(p.title, p.info_card) && inside(p.lyrics, p.info_card));
        assert_eq!(p.controls_card.1, p.info_card.3 + CARD_GAP);
        for r in [p.bar, p.times, p.prev, p.play, p.next] {
            assert!(inside(r, p.controls_card), "{r:?} outside {:?}", p.controls_card);
        }
    }

    #[test]
    fn lyrics_list_is_330_inside_its_card_under_the_header() {
        let l = Lyrics::new();
        assert_eq!(l.list.3 - l.list.1, LIST);
        assert!(l.card.1 > l.header.3 && l.list.1 > l.card.1 && l.list.3 < l.card.3);
        assert!(l.list.0 > l.card.0 && l.list.2 < l.card.2);
        assert!(l.footer.1 > l.card.3 && l.height > l.footer.3);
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
