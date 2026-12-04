//! LRCLIB lyrics: which songs to look up, the request URLs, picking a result, LRC parsing and
//! the line being sung.

pub use crate::lyrics_match::{clean_artist, fold, get_url, loose_url, matches, parse_get, parse_search, search_url, skip};

/// One lyric line; `at` is seconds into the song, -1 for unsynced (plain) lyrics.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub at: f64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub lines: Vec<Line>,
    pub synced: bool,
    pub instrumental: bool,
}

const MAX_LINES: usize = 2000;
const MAX_CHARS: usize = 500;
/// Lines show slightly early (lead + rounding slack).
const LEAD: f64 = 0.25 + 0.05;

/// `[mm:ss.xx]text` lines; several stamps per line, empty lines kept (instrumental gaps).
pub fn parse_lrc(lrc: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for raw in lrc.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some(inner) = rest.strip_prefix('[') {
            let Some(end) = inner.find(']') else { break };
            let Some(at) = stamp(&inner[..end]) else { break };
            stamps.push(at);
            rest = &inner[end + 1..];
        }
        let text: String = rest.trim().chars().take(MAX_CHARS).collect();
        lines.extend(stamps.into_iter().map(|at| Line { at, text: text.clone() }));
    }
    // Stable: lines sharing a stamp keep their order.
    lines.sort_by(|a, b| a.at.total_cmp(&b.at));
    lines.truncate(MAX_LINES);
    lines
}

/// `mm:ss.xx` → seconds; None for tags like `ar:Queen`.
fn stamp(s: &str) -> Option<f64> {
    let (m, sec) = s.split_once(':')?;
    let (m, sec) = (m.trim().parse::<u32>().ok()?, sec.trim().parse::<f64>().ok()?);
    (sec >= 0.0).then_some(m as f64 * 60.0 + sec)
}

/// Plain lyrics: one unsynced line per text line.
pub fn plain_lines(text: &str) -> Vec<Line> {
    text.lines().take(MAX_LINES).map(|l| Line { at: -1.0, text: l.trim().chars().take(MAX_CHARS).collect() }).collect()
}

/// Seconds until the next synced line shows (it shows `LEAD` early); None after the last line.
pub fn until_next(lines: &[Line], now: f64) -> Option<f64> {
    lines.iter().find(|l| l.at >= 0.0 && l.at - LEAD > now).map(|l| l.at - LEAD - now)
}

/// The line being sung at `now` seconds (synced lyrics only).
pub fn current(lines: &[Line], now: f64) -> Option<usize> {
    lines.iter().rposition(|l| l.at >= 0.0 && l.at <= now + LEAD)
}

/// Whether a window titled `window` is a private browser window (Edge InPrivate, Chrome
/// incognito, Firefox private browsing, in English or Indonesian) showing the song `title`:
/// its lyrics are then never looked up online.
pub fn private_window(window: &str, title: &str) -> bool {
    const MARKS: [&str; 5] = ["inprivate", "incognito", "private browsing", "penjelajahan pribadi", "penyamaran"];
    let (low, song) = (window.to_lowercase(), fold(title));
    !song.is_empty() && MARKS.iter().any(|m| low.contains(m)) && fold(window).contains(&song)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_private_browser_window_showing_the_song_is_private() {
        let song = "Sampai Jadi Debu";
        assert!(private_window("Banda Neira - Sampai Jadi Debu - YouTube - [InPrivate] - Microsoft\u{200B} Edge", song));
        assert!(private_window("Sampai Jadi Debu - YouTube — Mozilla Firefox Private Browsing", song));
        assert!(private_window("Sampai Jadi Debu - YouTube - Google Chrome (Incognito)", song));
        assert!(private_window("sampai jadi debu – YouTube — Penjelajahan Pribadi Mozilla Firefox", song));
        assert!(!private_window("Sampai Jadi Debu - YouTube - Google Chrome", song), "a normal window");
        assert!(!private_window("Berita - [InPrivate] - Microsoft Edge", song), "a private window playing something else");
        assert!(!private_window("[InPrivate] - Microsoft Edge", ""), "no title, nothing to match");
    }

    #[test]
    fn until_next_counts_to_the_next_line_shown_early() {
        let lines = vec![Line { at: 1.0, text: "a".into() }, Line { at: 5.0, text: "b".into() }];
        assert!((until_next(&lines, 2.0).unwrap() - (5.0 - LEAD - 2.0)).abs() < 1e-9);
        assert!((until_next(&lines, 0.0).unwrap() - (1.0 - LEAD)).abs() < 1e-9);
        assert_eq!(until_next(&lines, 5.0), None);
        assert_eq!(until_next(&plain_lines("x"), 0.0), None);
    }

    fn line(at: f64, text: &str) -> Line {
        Line { at, text: text.to_owned() }
    }

    #[test]
    fn lrc_with_several_stamps_and_gaps_is_sorted() {
        let lrc = "[ar:Queen]\n[00:01.50]Is this the real life?\n[00:05.00][00:20.25]Is this just fantasy?\n[00:10.00]\nno stamp\n";
        assert_eq!(
            parse_lrc(lrc),
            vec![line(1.5, "Is this the real life?"), line(5.0, "Is this just fantasy?"), line(10.0, ""), line(20.25, "Is this just fantasy?")]
        );
    }

    #[test]
    fn lrc_lines_are_capped() {
        let long = format!("[00:01.00]{}", "a".repeat(900));
        assert_eq!(parse_lrc(&long)[0].text.chars().count(), 500);
    }

    #[test]
    fn plain_lyrics_are_unsynced() {
        assert_eq!(plain_lines("one\n\ntwo\r\n"), vec![line(-1.0, "one"), line(-1.0, ""), line(-1.0, "two")]);
    }

    #[test]
    fn current_line_shows_a_little_early() {
        let lines = vec![line(1.0, "a"), line(5.0, "b"), line(9.0, "c")];
        assert_eq!(current(&lines, 0.5), None);
        assert_eq!(current(&lines, 0.7), Some(0), "0.3 s lead");
        assert_eq!(current(&lines, 4.69), Some(0));
        assert_eq!(current(&lines, 4.71), Some(1));
        assert_eq!(current(&lines, 100.0), Some(2));
        assert_eq!(current(&[line(-1.0, "x")], 5.0), None, "unsynced");
    }

    #[test]
    fn artists_lose_channel_extras() {
        assert_eq!(clean_artist("Queen - Topic"), "Queen");
        assert_eq!(clean_artist("Adele — Official"), "Adele");
        assert_eq!(clean_artist("Raisa • Live"), "Raisa");
    }

    #[test]
    fn results_match_by_folded_title_artist_part_and_duration() {
        assert!(matches("Bohemian Rhapsody", "Queen", 354.0, "Bohemian Rhapsody - Remastered 2011", "Queen", 355.0));
        assert!(matches("Stay", "The Kid LAROI", 141.0, "STAY", "The Kid LAROI feat. Justin Bieber", 141.0));
        assert!(matches("Stay", "Justin Bieber", 0.0, "Stay (with Justin Bieber)", "The Kid LAROI & Justin Bieber", 141.0));
        assert!(matches("Hello", "Adele", 290.0, "Hello", "Adele", 300.0), "10 s apart is fine");
        assert!(!matches("Hello", "Adele", 289.0, "Hello", "Adele", 300.0), "11 s apart is not");
        assert!(!matches("Hello", "Lionel Richie", 300.0, "Hello", "Adele", 300.0));
        assert!(!matches("Someone Like You", "Adele", 285.0, "Hello", "Adele", 285.0));
    }

    #[test]
    fn only_songs_are_looked_up() {
        assert!(!skip("Hello", "Adele", "Spotify", 295.0, false));
        assert!(!skip("Hello", "Adele", "Spotify", 0.0, false), "unknown length is fine");
        assert!(skip("Hello", "Adele", "Spotify", 295.0, true), "video");
        assert!(skip("", "Adele", "Spotify", 295.0, false));
        assert!(skip("Hello", "", "Spotify", 295.0, false));
        assert!(skip("Spotify", "Adele", "Spotify", 295.0, false));
        assert!(skip("Same", "Same", "Spotify", 295.0, false));
        assert!(skip("Hello", "Adele", "Spotify", 30.0, false), "under 45 s");
        assert!(skip("Hello", "Adele", "Spotify", 1300.0, false), "over 20 min");
    }

    #[test]
    fn urls_are_encoded() {
        assert_eq!(get_url("Hello & Bye", "Adele", 295.4), "https://lrclib.net/api/get?artist_name=Adele&track_name=Hello%20%26%20Bye&duration=295");
        assert_eq!(search_url("Hello", "Adele"), "https://lrclib.net/api/search?artist_name=Adele&track_name=Hello");
        assert_eq!(loose_url("Hello (Live)", "Adele feat. X"), "https://lrclib.net/api/search?q=Hello%20Adele");
    }

    #[test]
    fn get_prefers_synced_and_keeps_instrumental() {
        let f = parse_get(r#"{"syncedLyrics":"[00:01.00]a","plainLyrics":"a","instrumental":false}"#).unwrap();
        assert!(f.synced && f.lines == vec![line(1.0, "a")]);
        let f = parse_get(r#"{"syncedLyrics":null,"plainLyrics":"a\nb","instrumental":false}"#).unwrap();
        assert!(!f.synced && f.lines.len() == 2);
        let f = parse_get(r#"{"syncedLyrics":null,"plainLyrics":null,"instrumental":true}"#).unwrap();
        assert!(f.instrumental && f.lines.is_empty());
        assert_eq!(parse_get(r#"{"syncedLyrics":null,"plainLyrics":null,"instrumental":false}"#), None);
        assert_eq!(parse_get("not json"), None);
    }

    #[test]
    fn search_takes_the_matching_synced_result_first() {
        let json = r#"[
            {"trackName":"Hello","artistName":"Lionel Richie","duration":300,"syncedLyrics":"[00:01.00]wrong","plainLyrics":"wrong"},
            {"trackName":"Hello","artistName":"Adele","duration":295,"syncedLyrics":null,"plainLyrics":"plain"},
            {"trackName":"Hello","artistName":"Adele","duration":296,"syncedLyrics":"[00:02.00]right","plainLyrics":"right"}
        ]"#;
        let f = parse_search(json, "Hello", "Adele", 295.0).unwrap();
        assert_eq!(f.lines, vec![line(2.0, "right")]);
        assert_eq!(parse_search("[]", "Hello", "Adele", 295.0), None);
    }
}
