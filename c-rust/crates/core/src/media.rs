//! Media timing and text for the bar and the media panel (values from the mod's media group).

use crate::bar::Rgb;

/// Where playback is now: the last reported `position` plus the time since, while playing.
/// A report older than an hour (or from the future) is not extrapolated. Clamped to the track.
pub fn position_now(position: f64, updated_ago: f64, playing: bool, duration: f64) -> f64 {
    let p = if playing && updated_ago > 0.0 && updated_ago < 3600.0 { position + updated_ago } else { position };
    if duration > 0.0 { p.clamp(0.0, duration) } else { p.max(0.0) }
}

/// `m:ss`, or `h:mm:ss` from an hour.
pub fn clock(secs: f64) -> String {
    let s = secs.max(0.0).floor() as u64;
    let (h, m, sec) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{sec:02}") } else { format!("{m}:{sec:02}") }
}

/// Time left as `-m:ss`.
pub fn remaining(position: f64, duration: f64) -> String {
    format!("-{}", clock(duration - position))
}

/// The bar's text: the title, or "title · artist" when the title alone is short.
pub fn bar_title(title: &str, artist: &str, short: bool) -> String {
    if short && !artist.is_empty() { format!("{title} · {artist}") } else { title.to_owned() }
}

/// A readable app name from a session's app id, for when Windows has no display name:
/// `Spotify.exe` → `Spotify`, `Microsoft.ZuneMusic_8w…!Microsoft.ZuneMusic` → `ZuneMusic`.
pub fn app_name(aumid: &str) -> String {
    let s = aumid.rsplit(['!', '\\', '/']).next().unwrap_or("");
    // `get` (not slicing): the last 4 bytes may split a character in a non-ASCII id.
    let exe = s.len() > 4 && s.get(s.len() - 4..).is_some_and(|e| e.eq_ignore_ascii_case(".exe"));
    let s = if exe { &s[..s.len() - 4] } else { s };
    let s = s.rsplit('.').next().unwrap_or("");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The cover's average colour with its brightest channel lifted to full: the panel's tint.
pub fn tint(r: u8, g: u8, b: u8) -> Rgb {
    let max = r.max(g).max(b) as u32;
    if max == 0 {
        return Rgb(255, 255, 255);
    }
    let lift = |v: u8| (v as u32 * 255 / max) as u8;
    Rgb(lift(r), lift(g), lift(b))
}

/// The one-shot lyric timer: just after the next line is due, at least 30 ms, at most 2 s.
pub fn lyric_timer_ms(until_next: f64) -> u32 {
    (until_next * 1000.0 + 30.0).clamp(30.0, 2000.0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tint_lifts_the_brightest_channel_to_full() {
        assert_eq!(tint(100, 50, 20), Rgb(255, 127, 51));
        assert_eq!(tint(0, 0, 0), Rgb(255, 255, 255));
    }

    #[test]
    fn lyric_timer_waits_just_past_the_line_within_bounds() {
        assert_eq!(lyric_timer_ms(1.0), 1030);
        assert_eq!(lyric_timer_ms(0.0), 30);
        assert_eq!(lyric_timer_ms(-1.0), 30);
        assert_eq!(lyric_timer_ms(10.0), 2000);
    }

    #[test]
    fn app_name_reads_a_name_from_the_app_id() {
        assert_eq!(app_name("Spotify.exe"), "Spotify");
        assert_eq!(app_name("chrome.EXE"), "Chrome");
        assert_eq!(app_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "ZuneMusic");
        assert_eq!(app_name(r"C:\Program Files\VLC\vlc.exe"), "Vlc");
        assert_eq!(app_name(""), "");
        assert_eq!(app_name("QQ音乐"), "QQ音乐");
        assert_eq!(app_name("音乐.exe"), "音乐");
    }

    #[test]
    fn position_runs_on_only_while_playing_and_stays_on_the_track() {
        assert_eq!(position_now(10.0, 5.0, true, 200.0), 15.0);
        assert_eq!(position_now(10.0, 5.0, false, 200.0), 10.0);
        assert_eq!(position_now(198.0, 5.0, true, 200.0), 200.0);
        assert_eq!(position_now(10.0, 4000.0, true, 0.0), 10.0, "stale report");
        assert_eq!(position_now(10.0, -1.0, true, 200.0), 10.0, "report from the future");
        assert_eq!(position_now(10.0, 5.0, true, 0.0), 15.0, "unknown length: no clamp");
    }

    #[test]
    fn clock_shows_minutes_then_hours() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(65.4), "1:05");
        assert_eq!(clock(3599.9), "59:59");
        assert_eq!(clock(3600.0), "1:00:00");
        assert_eq!(clock(-3.0), "0:00");
        assert_eq!(remaining(65.0, 200.0), "-2:15");
        assert_eq!(remaining(250.0, 200.0), "-0:00");
    }

    #[test]
    fn short_titles_take_the_artist() {
        assert_eq!(bar_title("Hello", "Adele", true), "Hello · Adele");
        assert_eq!(bar_title("Hello", "Adele", false), "Hello");
        assert_eq!(bar_title("Hello", "", true), "Hello");
    }
}
