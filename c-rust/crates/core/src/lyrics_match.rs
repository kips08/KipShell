//! Decides whether a playing song is worth an LRCLIB lookup, builds the request
//! URLs, and ranks search results to find the one that is really this song.

use crate::lyrics::{parse_lrc, plain_lines, Found};
use crate::weather::encode;
use serde_json::Value;

const API: &str = "https://lrclib.net/api";
const MIN_SECS: f64 = 45.0;
const MAX_SECS: f64 = 20.0 * 60.0;
const DURATION_SLACK: f64 = 10.0;

/// Comparison key: alphanumeric characters only, lowercased.
pub fn fold(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// True when the track should not be looked up at all.
pub fn skip(title: &str, artist: &str, app: &str, duration: f64, video: bool) -> bool {
    let (t, a, p) = (title.trim(), artist.trim(), app.trim());
    let is_app = |s: &str| !p.is_empty() && s.to_lowercase() == p.to_lowercase();
    video
        || t.is_empty()
        || a.is_empty()
        || fold(t) == fold(a)
        || is_app(t)
        || is_app(a)
        || (duration > 0.0 && !(MIN_SECS..=MAX_SECS).contains(&duration))
}

/// Strips YouTube channel decorations from an artist name.
pub fn clean_artist(artist: &str) -> String {
    let mut s = artist;
    for sep in [" — ", " • "] {
        if let Some(i) = s.find(sep) {
            s = &s[..i];
        }
    }
    let s = s.trim();
    s.strip_suffix(" - Topic").unwrap_or(s).trim().to_string()
}

/// Byte offset of the first case-insensitive occurrence of an ASCII `pat` in `s`.
/// ASCII bytes never occur inside a multi-byte UTF-8 sequence, so the hit is a char boundary.
fn find_ascii_ci(s: &str, pat: &str) -> Option<usize> {
    s.as_bytes().windows(pat.len()).position(|w| w.eq_ignore_ascii_case(pat.as_bytes()))
}

/// The title without version decorations ("Hello (Live)" -> "Hello").
fn core_title(title: &str) -> String {
    let t = title.trim();
    let cut = [" - ", " (", " [", " feat."]
        .iter()
        .filter_map(|p| find_ascii_ci(t, p))
        .min()
        .unwrap_or(t.len());
    t[..cut].trim().to_string()
}

/// Every artist credited in an artist string ("A feat. B & C" -> [A, B, C]).
fn credited(artist: &str) -> Vec<String> {
    const SEPS: [&str; 9] = [" feat. ", " feat ", " ft. ", " ft ", " & ", " x ", " and ", ",", ";"];
    let mut parts = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < artist.len() {
        // Longest separator first so " feat. " wins over " feat ".
        let hit = SEPS
            .iter()
            .filter(|p| artist.len() - i >= p.len() && artist.as_bytes()[i..i + p.len()].eq_ignore_ascii_case(p.as_bytes()))
            .map(|p| p.len())
            .max();
        match hit {
            Some(n) => {
                parts.push(&artist[start..i]);
                i += n;
                start = i;
            }
            None => i += 1,
        }
    }
    parts.push(&artist[start..]);
    parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).map(String::from).collect()
}

pub fn get_url(title: &str, artist: &str, duration: f64) -> String {
    format!(
        "{API}/get?artist_name={}&track_name={}&duration={}",
        encode(&clean_artist(artist)),
        encode(title.trim()),
        duration.round() as i64
    )
}

pub fn search_url(title: &str, artist: &str) -> String {
    format!(
        "{API}/search?artist_name={}&track_name={}",
        encode(&clean_artist(artist)),
        encode(title.trim())
    )
}

pub fn loose_url(title: &str, artist: &str) -> String {
    let first = credited(&clean_artist(artist)).into_iter().next().unwrap_or_default();
    let q = format!("{} {}", core_title(title), first);
    format!("{API}/search?q={}", encode(q.trim()))
}

fn title_agrees(theirs: &str, ours: &str) -> bool {
    // A title of symbols only folds to nothing and would agree with any such title.
    let wanted = fold(ours);
    if wanted.is_empty() {
        return false;
    }
    if fold(theirs) == wanted {
        return true;
    }
    let core = fold(&core_title(ours));
    !core.is_empty() && fold(&core_title(theirs)) == core
}

fn artist_agrees(theirs: &str, ours: &str) -> bool {
    let theirs = fold(theirs);
    let long = |s: &str| s.chars().count() >= 3;
    credited(ours).iter().map(|a| fold(a)).any(|a| {
        !a.is_empty() && a == theirs || (long(&a) && long(&theirs) && (a.contains(&theirs) || theirs.contains(&a)))
    })
}

pub fn matches(
    result_title: &str,
    result_artist: &str,
    result_duration: f64,
    title: &str,
    artist: &str,
    duration: f64,
) -> bool {
    title_agrees(result_title, title)
        && artist_agrees(result_artist, artist)
        && (duration <= 0.0 || result_duration <= 0.0 || (result_duration - duration).abs() <= DURATION_SLACK)
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Synced lyrics that actually parse: junk in the field must not outrank another record's real ones.
fn has_synced(v: &Value) -> bool {
    !parse_lrc(text(v, "syncedLyrics")).is_empty()
}

/// Turns one LRCLIB record into lyrics, preferring synced over plain.
fn found_from(v: &Value) -> Option<Found> {
    let synced = parse_lrc(text(v, "syncedLyrics"));
    if !synced.is_empty() {
        return Some(Found { lines: synced, synced: true, instrumental: false });
    }
    let plain = text(v, "plainLyrics");
    if !plain.trim().is_empty() {
        return Some(Found { lines: plain_lines(plain), synced: false, instrumental: false });
    }
    if v.get("instrumental").and_then(Value::as_bool).unwrap_or(false) {
        return Some(Found { lines: Vec::new(), synced: false, instrumental: true });
    }
    None
}

pub fn parse_get(json: &str) -> Option<Found> {
    let v: Value = serde_json::from_str(json).ok()?;
    if !v.is_object() {
        return None;
    }
    found_from(&v)
}

pub fn parse_search(json: &str, title: &str, artist: &str, duration: f64) -> Option<Found> {
    let v: Value = serde_json::from_str(json).ok()?;
    // Rank: matching records with synced lyrics first, then other matching records;
    // a stable sort keeps the earlier record on ties.
    let mut ranked: Vec<(u8, &Value)> = v
        .as_array()?
        .iter()
        .filter(|r| {
            let dur = r.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
            matches(text(r, "trackName"), text(r, "artistName"), dur, title, artist, duration)
        })
        .map(|r| (if has_synced(r) { 0 } else { 1 }, r))
        .collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().find_map(|(_, r)| found_from(r))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_rules() {
        assert!(skip("Song", "Artist", "Spotify", 200.0, true));
        assert!(skip("  ", "Artist", "Spotify", 200.0, false));
        assert!(skip("Song", "", "Spotify", 200.0, false));
        assert!(skip("Adele!", "adele", "Spotify", 200.0, false));
        assert!(skip("spotify ", "Artist", "Spotify", 200.0, false));
        assert!(skip("Song", "SPOTIFY", "Spotify", 200.0, false));
        assert!(skip("Song", "Artist", "Spotify", 44.0, false));
        assert!(skip("Song", "Artist", "Spotify", 1201.0, false));
        assert!(!skip("Song", "Artist", "Spotify", 45.0, false));
        assert!(!skip("Song", "Artist", "Spotify", 1200.0, false));
        assert!(!skip("Song", "Artist", "Spotify", 0.0, false));
        assert!(!skip("Song", "Artist", "Spotify", -1.0, false));
    }

    #[test]
    fn cleans_channel_names() {
        assert_eq!(clean_artist("Queen - Topic"), "Queen");
        assert_eq!(clean_artist("Adele — Official"), "Adele");
        assert_eq!(clean_artist("Raisa • Live"), "Raisa");
        assert_eq!(clean_artist("  Plain  "), "Plain");
    }

    #[test]
    fn fold_is_unicode_aware() {
        assert_eq!(fold("Beyoncé & JAY-Z!"), "beyoncéjayz");
        assert_eq!(fold("Ärzte"), "ärzte");
    }

    #[test]
    fn core_titles() {
        assert_eq!(core_title("Hello (Live)"), "Hello");
        assert_eq!(core_title("Bohemian Rhapsody - Remastered 2011"), "Bohemian Rhapsody");
        assert_eq!(core_title("Song [Official Video]"), "Song");
        assert_eq!(core_title("Song Feat. Someone"), "Song");
        assert_eq!(core_title("Plain"), "Plain");
    }

    #[test]
    fn credited_artists() {
        assert_eq!(credited("A feat. B & C"), ["A", "B", "C"]);
        assert_eq!(credited("A FT B x C and D, E;F"), ["A", "B", "C", "D", "E", "F"]);
        assert_eq!(credited("Ñandú Feat. Ōta & Чайф"), ["Ñandú", "Ōta", "Чайф"]);
        assert_eq!(credited(" , "), Vec::<String>::new());
    }

    #[test]
    fn urls() {
        assert_eq!(
            get_url("Hello & Bye", "Adele", 295.4),
            "https://lrclib.net/api/get?artist_name=Adele&track_name=Hello%20%26%20Bye&duration=295"
        );
        assert_eq!(
            search_url(" Hello ", "Queen - Topic"),
            "https://lrclib.net/api/search?artist_name=Queen&track_name=Hello"
        );
        assert_eq!(loose_url("Hello (Live)", "Adele feat. X"), "https://lrclib.net/api/search?q=Hello%20Adele");
    }

    #[test]
    fn matching() {
        assert!(matches("Hello", "Adele", 300.0, "Hello", "Adele", 290.0));
        assert!(!matches("Hello", "Adele", 301.0, "Hello", "Adele", 290.0));
        assert!(matches("Hello", "Adele", 999.0, "Hello", "Adele", 0.0));
        assert!(matches("Hello - Remastered", "Adele", 0.0, "Hello (Live)", "Adele", 0.0));
        assert!(!matches("Goodbye", "Adele", 0.0, "Hello", "Adele", 0.0));
        // featured artist
        assert!(matches("Song", "B", 0.0, "Song", "A feat. B", 0.0));
        // containment needs 3+ chars on both sides
        assert!(matches("Song", "Adele Adkins", 0.0, "Song", "Adele", 0.0));
        assert!(!matches("Song", "Ab", 0.0, "Song", "Abc", 0.0));
        assert!(!matches("Song", "Queen", 0.0, "Song", "Adele", 0.0));
        // non-ASCII must not panic
        assert!(matches("Песня", "Чайф", 0.0, "Песня", "Чайф & Ōta", 0.0));
        let _ = matches("é", "—•", 0.0, "é (x)", "Ñ ft. — & ;", 0.0);
    }

    #[test]
    fn get_parsing() {
        let synced = r#"{"trackName":"Hello","syncedLyrics":"[00:01.00]Hi","plainLyrics":"Hi"}"#;
        let f = parse_get(synced).unwrap();
        assert!(f.synced && !f.lines.is_empty());

        let plain = r#"{"syncedLyrics":null,"plainLyrics":"Hi\nThere"}"#;
        let f = parse_get(plain).unwrap();
        assert!(!f.synced && !f.instrumental && !f.lines.is_empty());

        let inst = r#"{"plainLyrics":"  ","instrumental":true}"#;
        let f = parse_get(inst).unwrap();
        assert!(f.instrumental && f.lines.is_empty());

        assert!(parse_get(r#"{"instrumental":false}"#).is_none());
        assert!(parse_get("not json").is_none());
        assert!(parse_get("[]").is_none());
    }

    #[test]
    fn search_parsing() {
        let json = r#"[
            {"trackName":"Other","artistName":"Adele","duration":290,"syncedLyrics":"[00:01.00]a\n[00:02.00]b\n[00:03.00]c"},
            {"trackName":"Hello","artistName":"Adele","duration":290,"plainLyrics":"plain first"},
            {"trackName":"Hello","artistName":"Adele","duration":291,"syncedLyrics":"[00:01.00]right\n[00:02.00]two"},
            {"trackName":"Hello","artistName":"Adele","duration":292,"syncedLyrics":"[00:01.00]later"}
        ]"#;
        let f = parse_search(json, "Hello", "Adele", 290.0).unwrap();
        assert!(f.synced);
        assert_eq!(f.lines.len(), 2); // the "right" record has two lines

        let plain_only = r#"[
            {"trackName":"Hello","artistName":"Adele","duration":null},
            {"trackName":"Hello","artistName":"Adele","plainLyrics":"one"},
            {"trackName":"Hello","artistName":"Adele","plainLyrics":"two\nlines"}
        ]"#;
        let f = parse_search(plain_only, "Hello", "Adele", 0.0).unwrap();
        assert!(!f.synced);
        assert_eq!(f.lines.len(), 1); // the "one" record

        assert!(parse_search(json, "Hello", "Adele", 400.0).is_none());
        assert!(parse_search("[]", "Hello", "Adele", 0.0).is_none());
        assert!(parse_search("{}", "Hello", "Adele", 0.0).is_none());
        assert!(parse_search("oops", "Hello", "Adele", 0.0).is_none());
    }

    #[test]
    fn a_result_of_unknown_length_still_matches() {
        assert!(matches("Hello", "Adele", 0.0, "Hello", "Adele", 295.0));
    }

    #[test]
    fn titles_of_symbols_only_match_nothing() {
        assert!(!matches("♥", "Adele", 200.0, "♡", "Adele", 200.0));
        assert!(!matches("Hello", "★", 200.0, "Hello", "☆", 200.0));
    }

    #[test]
    fn synced_lyrics_that_do_not_parse_rank_below_real_ones() {
        let json = r#"[
            {"trackName":"Hello","artistName":"Adele","duration":295,"syncedLyrics":"junk","plainLyrics":"plain"},
            {"trackName":"Hello","artistName":"Adele","duration":295,"syncedLyrics":"[00:02.00]real"}
        ]"#;
        assert!(parse_search(json, "Hello", "Adele", 295.0).unwrap().synced);
    }
}
