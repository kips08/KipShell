//! LRCLIB lyrics: which songs to look up, the request URLs, picking a result, LRC parsing and
//! the line being sung. Values from the mod's LyricsThreadProc.

use crate::weather::encode;
use serde::Deserialize;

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
/// Lines show slightly early, as the mod does (lead + rounding slack).
const LEAD: f64 = 0.25 + 0.05;
const DURATION_SLACK: f64 = 10.0;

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

/// The artist as LRCLIB knows it: YouTube's " - Topic" and channel extras removed.
pub fn clean_artist(artist: &str) -> String {
    let a = artist.split(" — ").next().unwrap_or("").split(" • ").next().unwrap_or("");
    a.trim().strip_suffix(" - Topic").unwrap_or(a.trim()).trim().to_owned()
}

/// Letters and digits only, lowercased.
pub fn fold(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Whether a window titled `window` is a private browser window (Edge InPrivate, Chrome
/// incognito, Firefox private browsing, in English or Indonesian) showing the song `title`:
/// its lyrics are then never looked up online.
pub fn private_window(window: &str, title: &str) -> bool {
    const MARKS: [&str; 5] = ["inprivate", "incognito", "private browsing", "penjelajahan pribadi", "penyamaran"];
    let (low, song) = (window.to_lowercase(), fold(title));
    !song.is_empty() && MARKS.iter().any(|m| low.contains(m)) && fold(window).contains(&song)
}

/// The title without " - Remastered", " (Live)", " [Edit]" or " feat. …".
fn bare_title(title: &str) -> &str {
    let low = title.to_ascii_lowercase();
    let cut = [" - ", " (", " [", " feat."].iter().filter_map(|m| low.find(m)).min().unwrap_or(title.len());
    title[..cut].trim()
}

/// "A feat. B & C" → ["A", "B", "C"]. Separators are ASCII, so byte offsets of the
/// ASCII-lowercased copy are valid in the original.
fn artists(artist: &str) -> Vec<&str> {
    const SEPARATORS: [&str; 9] = [" feat. ", " feat ", " ft. ", " ft ", " & ", " x ", " and ", ",", ";"];
    let low = artist.to_ascii_lowercase();
    let (mut parts, mut start, mut i) = (Vec::new(), 0, 0);
    while i < low.len() {
        match SEPARATORS.iter().find(|s| low.as_bytes()[i..].starts_with(s.as_bytes())) {
            Some(sep) => {
                parts.push(artist[start..i].trim());
                i += sep.len();
                start = i;
            }
            None => i += 1,
        }
    }
    parts.push(artist[start..].trim());
    parts.retain(|p| !p.is_empty());
    parts
}

/// Whether a search result is this song.
pub fn matches(result_title: &str, result_artist: &str, result_duration: f64, title: &str, artist: &str, duration: f64) -> bool {
    let title_ok = fold(result_title) == fold(title) || fold(bare_title(result_title)) == fold(bare_title(title));
    let theirs = fold(result_artist);
    let artist_ok = artists(artist).iter().map(|p| fold(p)).any(|p| {
        p == theirs || (p.chars().count() >= 3 && theirs.chars().count() >= 3 && (p.contains(&theirs) || theirs.contains(&p)))
    });
    let duration_ok = result_duration <= 0.0 || duration <= 0.0 || (result_duration - duration).abs() <= DURATION_SLACK;
    title_ok && artist_ok && duration_ok
}

/// Songs not worth a lookup: videos, missing or odd tags, too short or long.
pub fn skip(title: &str, artist: &str, app: &str, duration: f64, video: bool) -> bool {
    let (t, a) = (title.trim(), artist.trim());
    video
        || t.is_empty()
        || a.is_empty()
        || fold(t) == fold(a)
        || t.eq_ignore_ascii_case(app.trim())
        || a.eq_ignore_ascii_case(app.trim())
        || (duration > 0.0 && !(45.0..=1200.0).contains(&duration))
}

pub fn get_url(title: &str, artist: &str, duration: f64) -> String {
    format!(
        "https://lrclib.net/api/get?artist_name={}&track_name={}&duration={}",
        encode(&clean_artist(artist)),
        encode(title.trim()),
        duration.round() as i64
    )
}

pub fn search_url(title: &str, artist: &str) -> String {
    format!("https://lrclib.net/api/search?artist_name={}&track_name={}", encode(&clean_artist(artist)), encode(title.trim()))
}

/// Last resort: the bare title and the first artist as one query.
pub fn loose_url(title: &str, artist: &str) -> String {
    let cleaned = clean_artist(artist);
    let first = artists(&cleaned).first().copied().unwrap_or("").to_owned();
    format!("https://lrclib.net/api/search?q={}", encode(&format!("{} {}", bare_title(title), first).trim().to_owned()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(default)]
    track_name: String,
    #[serde(default)]
    artist_name: String,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    synced_lyrics: Option<String>,
    #[serde(default)]
    plain_lyrics: Option<String>,
    #[serde(default)]
    instrumental: Option<bool>,
}

fn has_synced(r: &Record) -> bool {
    r.synced_lyrics.as_deref().is_some_and(|s| !s.trim().is_empty())
}

fn found(r: &Record) -> Option<Found> {
    if let Some(s) = r.synced_lyrics.as_deref() {
        let lines = parse_lrc(s);
        if !lines.is_empty() {
            return Some(Found { lines, synced: true, instrumental: false });
        }
    }
    if let Some(p) = r.plain_lyrics.as_deref().filter(|p| !p.trim().is_empty()) {
        return Some(Found { lines: plain_lines(p), synced: false, instrumental: false });
    }
    r.instrumental.unwrap_or(false).then(|| Found { lines: Vec::new(), synced: false, instrumental: true })
}

/// `/api/get`'s answer.
pub fn parse_get(json: &str) -> Option<Found> {
    found(&serde_json::from_str::<Record>(json).ok()?)
}

/// The best `/api/search` result for this song: synced lyrics first, then any.
pub fn parse_search(json: &str, title: &str, artist: &str, duration: f64) -> Option<Found> {
    let records: Vec<Record> = serde_json::from_str(json).ok()?;
    let fits = |r: &&Record| matches(&r.track_name, &r.artist_name, r.duration.unwrap_or(0.0), title, artist, duration);
    let synced = records.iter().filter(fits).find(|r| has_synced(r)).and_then(found);
    synced.or_else(|| records.iter().filter(fits).find_map(found))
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
