//! Quick search (Alt+Space): scoring, grouping and the rows that are not apps.
//! The query is the owner's typing: never logged.

use crate::todo::{self, Board, Quick};

/// Section order on screen: Aplikasi, To-do, Catatan, Aksi.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    App,
    Todo,
    Note,
    Action,
}

/// One result row. `key` is what Enter acts on: a .lnk path or shell:AppsFolder target, a task or
/// note id, or an action key.
#[derive(Clone, PartialEq, Debug)]
pub struct Hit {
    pub kind: Kind,
    pub label: String,
    pub detail: String,
    pub key: String,
}

pub const PER_SECTION: usize = 5;
pub const MAX_ROWS: usize = 12;

pub const LOCK: &str = "lock";
pub const DND: &str = "dnd";
pub const SETTINGS: &str = "settings";
pub const NOTES: &str = "notes";
/// The "Tambah to-do: …" / "Catatan baru: …" row; Enter parses the query again.
pub const ADD: &str = "add";

/// Quick-search shortcuts in order of preference: Win32 `MOD_*` bits (Alt 1, Ctrl 2, Win 8) with
/// Space, and the label shown. Alt+Space is often taken (Gemini, Copilot, PowerToys Run).
pub const HOTKEYS: [(u32, &str); 3] = [(1, "Alt+Spasi"), (2 | 1, "Ctrl+Alt+Spasi"), (8 | 1, "Win+Alt+Spasi")];

/// The label of the first shortcut `register` takes; None when other apps hold every one.
pub fn first_hotkey(mut register: impl FnMut(u32) -> bool) -> Option<&'static str> {
    HOTKEYS.iter().find(|(mods, _)| register(*mods)).map(|(_, label)| *label)
}

/// The toast (title, body) for a shortcut other than Alt+Space, unless `noticed` (the label last
/// told, "" for none) already says it.
pub fn hotkey_notice(chosen: Option<&str>, noticed: Option<&str>) -> Option<(String, &'static str)> {
    if chosen == Some(HOTKEYS[0].1) || noticed == Some(chosen.unwrap_or("")) {
        return None;
    }
    Some(match chosen {
        Some(label) => (format!("Pencarian cepat: {label}"), "Alt+Spasi sudah dipakai aplikasi lain."),
        None => ("Pencarian cepat tidak aktif".to_string(), "Semua pintasan pencarian sudah dipakai aplikasi lain."),
    })
}

/// What to save as noticed (None: unchanged). Missing counts as Alt+Space, and Alt+Space coming
/// back is saved too, so losing it again later is told again.
pub fn hotkey_noticed(chosen: Option<&'static str>, noticed: Option<&str>) -> Option<&'static str> {
    let now = chosen.unwrap_or("");
    (noticed.unwrap_or(HOTKEYS[0].1) != now).then_some(now)
}

pub fn section_title(kind: Kind) -> &'static str {
    match kind {
        Kind::App => "Aplikasi",
        Kind::Todo => "To-do",
        Kind::Note => "Catatan",
        Kind::Action => "Aksi",
    }
}

/// How well `label` matches `query`, ignoring case: a prefix 300, a word's start 200, anywhere
/// 100, less a tenth of the label's length so shorter labels win. None: no match.
pub fn score(query: &str, label: &str) -> Option<u32> {
    let (q, l) = (query.trim().to_lowercase(), label.to_lowercase());
    if q.is_empty() {
        return None;
    }
    let base = if l.starts_with(&q) {
        300
    } else if l.match_indices(&q).any(|(i, _)| !l[..i].chars().next_back().is_some_and(char::is_alphanumeric)) {
        200
    } else if l.contains(&q) {
        100
    } else {
        return None;
    };
    Some(base - (label.chars().count() as u32 / 10).min(99))
}

/// The fixed actions; `dnd` (on, when known) names what Jangan Ganggu is now.
pub fn actions(dnd: Option<bool>) -> Vec<Hit> {
    let dnd = match dnd {
        Some(true) => "Nyala",
        Some(false) => "Mati",
        None => "",
    };
    [("Kunci layar", "", LOCK), ("Jangan Ganggu", dnd, DND), ("Pengaturan KipShell", "", SETTINGS), ("Notes & To-do", "", NOTES)]
        .into_iter()
        .map(|(label, detail, key)| Hit { kind: Kind::Action, label: label.into(), detail: detail.into(), key: key.into() })
        .collect()
}

/// "+ teks" adds a to-do, "# teks" a note: what `todo::parse_quick` makes of it, if anything.
pub fn quick(query: &str) -> Option<Quick> {
    let q = query.trim_start();
    let parsed = if let Some(rest) = q.strip_prefix("+ ") {
        todo::parse_quick(rest.trim_start_matches('#'))
    } else if q.starts_with("# ") {
        todo::parse_quick(q)
    } else {
        return None;
    };
    (!matches!(parsed, Quick::Nothing)).then_some(parsed)
}

/// The words searched for: the query without a leading "+ " or "# ".
pub fn terms(query: &str) -> &str {
    let q = query.trim_start();
    q.strip_prefix("+ ").or_else(|| q.strip_prefix("# ")).unwrap_or(q).trim()
}

/// Open to-dos and live notes whose title or body has every word of `query` (todo::matches).
/// Detail: a to-do's deadline, else its list's name.
pub fn board_hits(b: &Board, query: &str, now: i64, offset: i64) -> Vec<Hit> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    let group = |id: &str| b.groups.iter().find(|g| g.id == id).map_or(String::new(), |g| g.name.clone());
    let tasks = b.tasks.iter().filter(|t| t.done_at.is_none() && t.deleted_at.is_none() && todo::matches(query, &t.title, &t.description)).map(|t| Hit {
        kind: Kind::Todo,
        label: t.title.clone(),
        detail: t.due.map_or_else(|| group(&t.group), |d| todo::short_due(d, now, offset)),
        key: t.id.clone(),
    });
    let notes = todo::notes_in(b, None, query).into_iter().map(|n| Hit {
        kind: Kind::Note,
        label: if n.title.is_empty() { n.body.lines().next().unwrap_or("").chars().take(80).collect() } else { n.title.clone() },
        detail: group(&n.group),
        key: n.id.clone(),
    });
    tasks.chain(notes).collect()
}

/// Pasted text for the one-line field: line breaks and tabs become spaces, other control
/// characters go.
pub fn one_line(s: &str) -> String {
    s.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control()).collect()
}

/// Ctrl+Backspace: drops the last word and the spaces after it.
pub fn drop_word(s: &mut String) {
    let kept = s.trim_end().trim_end_matches(|c: char| !c.is_whitespace()).len();
    s.truncate(kept);
}

/// The row selected after typing: none while the search words are empty (Spotlight does the
/// same), so a reflex Enter on a fresh panel does not run the first action (Kunci layar).
pub fn first_selected(query: &str, rows: usize) -> Option<usize> {
    (!query.trim().is_empty() && rows > 0).then_some(0)
}

/// WM_CHAR hands over UTF-16 units one at a time: a high surrogate waits in `high` for its low half.
pub fn utf16_char(high: &mut Option<u16>, unit: u32) -> Option<char> {
    let unit = unit as u16;
    match (high.take(), unit) {
        (_, 0xD800..=0xDBFF) => {
            *high = Some(unit);
            None
        }
        (Some(h), 0xDC00..=0xDFFF) => char::decode_utf16([h, unit]).next()?.ok(),
        (_, u) => char::from_u32(u32::from(u)),
    }
}

/// Results in section order, best first in each, at most `PER_SECTION` per section and `max` in
/// all; the same app twice (all-users and own Start menu) shows once. An empty query shows the
/// actions only. To-do and note hits come already matched on title and body (`board_hits`), so
/// one that matched only in its body still shows, after those whose title matches.
pub fn rank(query: &str, hits: Vec<Hit>, max: usize) -> Vec<Hit> {
    let empty = query.trim().is_empty();
    let mut scored: Vec<(u32, Hit)> = hits
        .into_iter()
        .filter_map(|h| {
            if empty {
                return (h.kind == Kind::Action).then_some((0, h));
            }
            match score(query, &h.label) {
                Some(s) => Some((s, h)),
                None if matches!(h.kind, Kind::Todo | Kind::Note) => Some((0, h)),
                None => None,
            }
        })
        .collect();
    // Stable: equal scores keep the order they came in.
    scored.sort_by(|a, b| a.1.kind.cmp(&b.1.kind).then(b.0.cmp(&a.0)));
    let mut out: Vec<Hit> = Vec::new();
    for (_, h) in scored {
        let in_section = out.iter().filter(|o| o.kind == h.kind).count();
        // Only apps: two to-dos or notes may share a title and each must stay reachable.
        let twin = h.kind == Kind::App && out.iter().any(|o| o.kind == Kind::App && o.label.eq_ignore_ascii_case(&h.label));
        if in_section < PER_SECTION && !twin && out.len() < max {
            out.push(h);
        }
    }
    out
}

/// A Start menu shortcut's name: the shell's (localized) display name, else the file stem; None
/// for an uninstaller (they sit next to the apps in many folders and nobody searches for them).
pub fn app_name(display: &str, stem: &str) -> Option<String> {
    if stem.to_lowercase().contains("uninstall") || display.to_lowercase().contains("uninstall") {
        return None;
    }
    let display = display.trim();
    let display = display.strip_suffix(".lnk").unwrap_or(display);
    Some(if display.is_empty() { stem } else { display }.to_owned())
}

/// An Apps folder entry that is a packaged (Store/UWP) app: its parsing name is an AUMID
/// "Family!App". Desktop apps there already come from the Start menu shortcuts.
pub fn packaged_app(parsing: &str) -> bool {
    parsing.split_once('!').is_some_and(|(family, app)| !family.is_empty() && !app.is_empty() && !parsing.contains('\\'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_name_prefers_the_display_name_and_skips_uninstallers() {
        assert_eq!(app_name("Prompt Perintah", "Command Prompt").as_deref(), Some("Prompt Perintah"));
        assert_eq!(app_name("", "Command Prompt").as_deref(), Some("Command Prompt"));
        assert_eq!(app_name("Notepad++.lnk", "Notepad++").as_deref(), Some("Notepad++"), "extension shown");
        assert_eq!(app_name("  ", "Paint").as_deref(), Some("Paint"));
        assert_eq!(app_name("Uninstall Zoom", "Uninstall Zoom"), None);
        assert_eq!(app_name("Hapus Zoom", "Uninstall Zoom"), None, "the stem says uninstaller");
    }

    #[test]
    fn only_aumids_with_an_app_part_are_packaged() {
        assert!(packaged_app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        assert!(!packaged_app(r"{6D809377-6AF0-444B-8957-A3773F02200E}\Notepad++\notepad++.exe"));
        assert!(!packaged_app("Microsoft.Office.WINWORD.EXE.15"));
        assert!(!packaged_app("!App"));
        assert!(!packaged_app("Family!"));
    }
    use crate::todo::{Group, Note, Priority, Task};

    #[test]
    fn first_hotkey_keeps_the_first_that_registers() {
        let mut tried = Vec::new();
        assert_eq!(first_hotkey(|m| { tried.push(m); m != 1 }), Some("Ctrl+Alt+Spasi"));
        assert_eq!(tried, [1, 3]);
        assert_eq!(first_hotkey(|_| true), Some("Alt+Spasi"));
        assert_eq!(first_hotkey(|m| m == 9), Some("Win+Alt+Spasi"));
        assert_eq!(first_hotkey(|_| false), None);
    }

    #[test]
    fn hotkey_notice_tells_each_fallback_once() {
        assert_eq!(hotkey_notice(Some("Alt+Spasi"), None), None);
        assert_eq!(hotkey_notice(Some("Alt+Spasi"), Some("Ctrl+Alt+Spasi")), None);
        let (title, body) = hotkey_notice(Some("Ctrl+Alt+Spasi"), None).unwrap();
        assert_eq!((title.as_str(), body), ("Pencarian cepat: Ctrl+Alt+Spasi", "Alt+Spasi sudah dipakai aplikasi lain."));
        assert_eq!(hotkey_notice(Some("Ctrl+Alt+Spasi"), Some("Ctrl+Alt+Spasi")), None);
        assert_eq!(hotkey_notice(Some("Win+Alt+Spasi"), Some("Ctrl+Alt+Spasi")).unwrap().0, "Pencarian cepat: Win+Alt+Spasi");
        assert_eq!(hotkey_notice(None, Some("Ctrl+Alt+Spasi")).unwrap().1, "Semua pintasan pencarian sudah dipakai aplikasi lain.");
        assert_eq!(hotkey_notice(None, Some("")), None);
    }

    #[test]
    fn hotkey_noticed_forgets_a_fallback_once_alt_space_is_back() {
        assert_eq!(hotkey_noticed(Some("Alt+Spasi"), None), None);
        assert_eq!(hotkey_noticed(Some("Ctrl+Alt+Spasi"), None), Some("Ctrl+Alt+Spasi"));
        assert_eq!(hotkey_noticed(Some("Ctrl+Alt+Spasi"), Some("Ctrl+Alt+Spasi")), None);
        assert_eq!(hotkey_noticed(None, Some("Ctrl+Alt+Spasi")), Some(""));
        // Alt+Space free again: remember it, so losing it later is told again.
        assert_eq!(hotkey_noticed(Some("Alt+Spasi"), Some("Ctrl+Alt+Spasi")), Some("Alt+Spasi"));
        assert_eq!(hotkey_noticed(Some("Alt+Spasi"), Some("Alt+Spasi")), None);
        assert!(hotkey_notice(Some("Ctrl+Alt+Spasi"), Some("Alt+Spasi")).is_some());
    }

    fn hit(kind: Kind, label: &str) -> Hit {
        Hit { kind, label: label.into(), detail: String::new(), key: label.into() }
    }

    fn labels(v: &[Hit]) -> Vec<&str> {
        v.iter().map(|h| h.label.as_str()).collect()
    }

    #[test]
    fn a_prefix_beats_a_word_start_beats_anywhere() {
        let prefix = score("cod", "Code").unwrap();
        let word = score("cod", "Visual Studio Code").unwrap();
        let inside = score("ode", "Code").unwrap();
        assert!(prefix > word && word > inside, "{prefix} {word} {inside}");
        assert_eq!(score("x", "Code"), None);
        assert_eq!(score("", "Code"), None);
    }

    #[test]
    fn scoring_ignores_case_and_shorter_labels_win() {
        assert_eq!(score("CHROME", "Google Chrome"), score("chrome", "google chrome"));
        assert!(score("word", "Word").unwrap() > score("word", "Wordpad and a much longer name here").unwrap());
        assert_eq!(score("st", "Visual Studio").unwrap(), 200 - 1);
    }

    #[test]
    fn results_come_in_section_order_best_first() {
        let hits = vec![
            hit(Kind::Action, "Kunci layar"),
            hit(Kind::Note, "Kunci rumah cadangan"),
            hit(Kind::App, "Aplikasi kunci"),
            hit(Kind::Todo, "Ganti kunci"),
            hit(Kind::App, "Kunci"),
        ];
        let out = rank("kunci", hits, MAX_ROWS);
        assert_eq!(labels(&out), ["Kunci", "Aplikasi kunci", "Ganti kunci", "Kunci rumah cadangan", "Kunci layar"]);
    }

    #[test]
    fn at_most_five_per_section_and_twelve_in_all() {
        let mut hits: Vec<Hit> = (0..8).map(|i| hit(Kind::App, &format!("app {i}"))).collect();
        hits.extend((0..8).map(|i| hit(Kind::Todo, &format!("app todo {i}"))));
        hits.extend((0..8).map(|i| hit(Kind::Note, &format!("app note {i}"))));
        let out = rank("app", hits, MAX_ROWS);
        assert_eq!(out.len(), 12);
        assert_eq!(out.iter().filter(|h| h.kind == Kind::App).count(), 5);
        assert_eq!(out.iter().filter(|h| h.kind == Kind::Todo).count(), 5);
        assert_eq!(out.iter().filter(|h| h.kind == Kind::Note).count(), 2);
    }

    #[test]
    fn an_empty_query_shows_the_actions_only() {
        let mut hits = vec![hit(Kind::App, "Code"), hit(Kind::Todo, "Beli susu")];
        hits.extend(actions(None));
        let out = rank("  ", hits, MAX_ROWS);
        assert_eq!(labels(&out), ["Kunci layar", "Jangan Ganggu", "Pengaturan KipShell", "Notes & To-do"]);
    }

    #[test]
    fn apps_that_miss_drop_but_board_hits_matched_on_their_body_stay() {
        let out = rank("susu", vec![hit(Kind::App, "Code"), hit(Kind::Note, "Belanja")], MAX_ROWS);
        assert_eq!(labels(&out), ["Belanja"]);
    }

    #[test]
    fn the_same_app_from_both_start_menus_shows_once() {
        let out = rank("code", vec![hit(Kind::App, "Visual Studio Code"), hit(Kind::App, "Visual Studio Code")], MAX_ROWS);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn nothing_is_selected_until_something_is_typed() {
        // Enter on an empty field must not lock the screen by reflex.
        assert_eq!(first_selected("  ", 4), None);
        assert_eq!(first_selected("kun", 0), None);
        assert_eq!(first_selected("kun", 3), Some(0));
    }

    #[test]
    fn two_to_dos_with_the_same_title_both_show() {
        let a = Hit { kind: Kind::Todo, label: "Beli susu".into(), detail: String::new(), key: "a".into() };
        let b = Hit { key: "b".into(), ..a.clone() };
        assert_eq!(rank("susu", vec![a, b], MAX_ROWS).len(), 2);
    }

    #[test]
    fn surrogate_pairs_make_one_char() {
        let mut high = None;
        assert_eq!(utf16_char(&mut high, 0xD83D), None);
        assert_eq!(utf16_char(&mut high, 0xDE00), Some('\u{1F600}'));
        assert_eq!(utf16_char(&mut high, u32::from('a')), Some('a'));
        // A lone low half is dropped.
        assert_eq!(utf16_char(&mut high, 0xDE00), None);
        assert_eq!(high, None);
    }

    #[test]
    fn pasted_line_breaks_and_tabs_become_spaces() {
        assert_eq!(one_line("beli\r\nsusu\tdan\nroti\u{7}"), "beli  susu dan roti");
    }

    #[test]
    fn ctrl_backspace_drops_the_last_word() {
        let mut s = String::from("beli susu  ");
        drop_word(&mut s);
        assert_eq!(s, "beli ");
        drop_word(&mut s);
        assert_eq!(s, "");
        drop_word(&mut s);
        assert_eq!(s, "");
    }

    #[test]
    fn plus_adds_a_to_do_and_hash_a_note() {
        assert!(matches!(quick("+ beli susu"), Some(Quick::Task(t)) if t == "beli susu"));
        assert!(matches!(quick("# ide baru"), Some(Quick::Note(t)) if t == "ide baru"));
        assert!(quick("+ ").is_none());
        assert!(quick("+beli").is_none());
        assert!(quick("beli").is_none());
        assert_eq!(terms("+ beli susu"), "beli susu");
        assert_eq!(terms("# ide"), "ide");
        assert_eq!(terms("code"), "code");
    }

    #[test]
    fn board_hits_find_open_to_dos_and_notes_by_title_or_body() {
        let task = |id: &str, title: &str, due: Option<i64>, done: Option<i64>| Task {
            id: id.into(),
            group: "g".into(),
            parent: None,
            title: title.into(),
            description: "pakai susu".into(),
            due,
            priority: Priority::None,
            done_at: done,
            created_at: 0,
            updated_at: 0,
            deleted_at: None,
            repeat: todo::Repeat::None,
        };
        let b = Board {
            groups: vec![Group { id: "g".into(), kind: todo::Kind::Task, parent: None, name: "Tugas".into(), sort: 0, builtin: true }],
            tasks: vec![task("a", "Bikin kopi", None, None), task("b", "Sudah", None, Some(1)), task("c", "Rapat", Some(3600), None)],
            notes: vec![Note { id: "n".into(), group: "x".into(), title: String::new(), body: "susu murni\nlagi".into(), pinned: false, created_at: 0, updated_at: 0, deleted_at: None }],
            reminders: Vec::new(),
        };
        let out = board_hits(&b, "susu", 0, 0);
        assert_eq!(labels(&out), ["Bikin kopi", "Rapat", "susu murni"]);
        assert_eq!(out[0].detail, "Tugas");
        assert_eq!(out[1].detail, "01.00");
        assert!(board_hits(&b, "", 0, 0).is_empty());
    }
}
