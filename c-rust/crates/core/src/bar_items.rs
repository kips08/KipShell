//! The bar's right-side items and their order (`bar.items` in settings.json).

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ItemId {
    Tray,
    Lyrics,
    Media,
    Weather,
    Usage,
    Wifi,
    Volume,
    Battery,
    ControlCenter,
    /// The nearest deadline ("Kirim laporan · 14.30"); clicking opens the to-do window.
    Next,
    /// The pinned notes ("Catatan") and the way into the Notes window.
    Notes,
    Todo,
    /// A bell (crossed out in Jangan Ganggu) with the count of notifications in Windows' list.
    Notifications,
    Clock,
}

pub const DEFAULT_ITEMS: [ItemId; 14] = [
    ItemId::Tray,
    ItemId::Lyrics,
    ItemId::Media,
    ItemId::Weather,
    ItemId::Usage,
    ItemId::Wifi,
    ItemId::Volume,
    ItemId::Battery,
    ItemId::ControlCenter,
    ItemId::Next,
    ItemId::Notes,
    ItemId::Todo,
    ItemId::Notifications,
    ItemId::Clock,
];

/// The popover page an item opens (the win crate maps it to its own page ids).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageKind {
    Wifi,
    Sound,
    Battery,
    Usage,
    Weather,
    Control,
    Player,
    Lyrics,
    Calendar,
    /// The bell's panel: notifications only.
    Notifications,
    Notes,
    Todo,
}

impl ItemId {
    /// None for the tray and the next deadline, which act on click themselves.
    pub fn page(self) -> Option<PageKind> {
        Some(match self {
            ItemId::Wifi => PageKind::Wifi,
            ItemId::Volume => PageKind::Sound,
            ItemId::Battery => PageKind::Battery,
            ItemId::Usage => PageKind::Usage,
            ItemId::Weather => PageKind::Weather,
            ItemId::ControlCenter => PageKind::Control,
            ItemId::Media => PageKind::Player,
            ItemId::Lyrics => PageKind::Lyrics,
            ItemId::Clock => PageKind::Calendar,
            ItemId::Notifications => PageKind::Notifications,
            ItemId::Notes => PageKind::Notes,
            ItemId::Todo => PageKind::Todo,
            ItemId::Tray | ItemId::Next => return None,
        })
    }

    /// The id in `bar.items` (inverse of `parse`).
    pub fn name(self) -> &'static str {
        match self {
            ItemId::Tray => "tray",
            ItemId::Lyrics => "lyrics",
            ItemId::Media => "media",
            ItemId::Weather => "weather",
            ItemId::Usage => "usage",
            ItemId::Wifi => "wifi",
            ItemId::Volume => "volume",
            ItemId::Battery => "battery",
            ItemId::ControlCenter => "controlCenter",
            ItemId::Next => "next",
            ItemId::Notes => "notes",
            ItemId::Todo => "todo",
            ItemId::Notifications => "notifications",
            ItemId::Clock => "clock",
        }
    }

    /// Shown in the Settings window.
    pub fn label(self) -> &'static str {
        match self {
            ItemId::Tray => "Ikon tray",
            ItemId::Lyrics => "Lirik",
            ItemId::Media => "Pemutar",
            ItemId::Weather => "Cuaca",
            ItemId::Usage => "CPU dan RAM",
            ItemId::Wifi => "Wi-Fi",
            ItemId::Volume => "Volume",
            ItemId::Battery => "Baterai",
            ItemId::ControlCenter => "Pusat Kontrol",
            ItemId::Next => "Tenggat berikutnya",
            ItemId::Notes => "Catatan",
            ItemId::Todo => "To-do",
            ItemId::Notifications => "Notifikasi",
            ItemId::Clock => "Jam",
        }
    }

    pub fn parse(id: &str) -> Option<ItemId> {
        Some(match id {
            "tray" => ItemId::Tray,
            "lyrics" => ItemId::Lyrics,
            "media" => ItemId::Media,
            "weather" => ItemId::Weather,
            "usage" => ItemId::Usage,
            "wifi" => ItemId::Wifi,
            "volume" => ItemId::Volume,
            "battery" => ItemId::Battery,
            "controlCenter" => ItemId::ControlCenter,
            "next" => ItemId::Next,
            "notes" => ItemId::Notes,
            "todo" => ItemId::Todo,
            "notifications" => ItemId::Notifications,
            "clock" => ItemId::Clock,
            _ => return None,
        })
    }
}

/// Items left to right: `bar.items` (or the default), unknown ids and repeats dropped, and the
/// old `bar.weather` / `bar.usage` switches still hiding their item.
pub fn items(list: Option<&[String]>, weather: bool, usage: bool) -> Vec<ItemId> {
    let ids: Vec<ItemId> = match list {
        None => DEFAULT_ITEMS.to_vec(),
        Some(l) => l.iter().filter_map(|s| ItemId::parse(s)).collect(),
    };
    let mut out = Vec::new();
    for id in ids {
        let off = (id == ItemId::Weather && !weather) || (id == ItemId::Usage && !usage);
        if !off && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// The `bar.itemsVersion` that has every item below.
pub const ITEMS_VERSION: u32 = 5;

/// Adds the items newer than a saved `bar.items` of `version`: `"todo"` (2) before the clock,
/// `"next"` (3) before the to-do or the clock (or last), `"notifications"` (4) before the clock,
/// `"notes"` (5) before the to-do or the clock. Run once per version, so a user who
/// removes one later keeps it removed.
pub fn with_new_items(mut saved: Vec<String>, version: u32) -> Vec<String> {
    let mut add = |name: &str, before: &[&str]| {
        if !saved.iter().any(|s| s == name) {
            let at = before.iter().find_map(|b| saved.iter().position(|s| s == b)).unwrap_or(saved.len());
            saved.insert(at, name.to_owned());
        }
    };
    if version < 2 {
        add("todo", &["clock"]);
    }
    if version < 3 {
        add("next", &["todo", "clock"]);
    }
    if version < 4 {
        add("notifications", &["clock"]);
    }
    if version < 5 {
        add("notes", &["todo", "clock"]);
    }
    saved
}

/// A count badge's text: none for 0, "9+" past 9.
pub fn badge_text(n: usize) -> Option<String> {
    match n {
        0 => None,
        1..=9 => Some(n.to_string()),
        _ => Some("9+".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ItemId::*;

    fn list(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn default_order_when_missing() {
        assert_eq!(items(None, true, true), DEFAULT_ITEMS.to_vec());
        assert_eq!(DEFAULT_ITEMS[0], Tray);
        assert_eq!(DEFAULT_ITEMS[13], Clock);
    }

    #[test]
    fn unknown_and_duplicate_ids() {
        assert_eq!(items(Some(&list(&["clock", "bogus", "clock", "wifi"])), true, true), vec![Clock, Wifi]);
        assert_eq!(ItemId::parse("controlCenter"), Some(ControlCenter));
    }

    #[test]
    fn legacy_flags_still_hide() {
        let got = items(Some(&list(&["weather", "usage", "clock"])), false, false);
        assert_eq!(got, vec![Clock]);
        assert!(!items(None, false, true).contains(&Weather));
    }

    #[test]
    fn tray_has_no_page_and_the_clock_opens_the_calendar() {
        assert_eq!(Clock.page(), Some(PageKind::Calendar));
        assert_eq!(Tray.page(), None);
        assert_eq!(Volume.page(), Some(PageKind::Sound));
        assert_eq!(Lyrics.page(), Some(PageKind::Lyrics));
        assert_eq!(ControlCenter.page(), Some(PageKind::Control));
    }

    #[test]
    fn name_is_the_inverse_of_parse() {
        for id in DEFAULT_ITEMS {
            assert_eq!(ItemId::parse(id.name()), Some(id));
        }
    }

    #[test]
    fn todo_opens_its_page() {
        assert_eq!(Todo.page(), Some(PageKind::Todo));
        assert_eq!(DEFAULT_ITEMS[11], Todo);
    }

    #[test]
    fn saved_list_gets_todo_before_clock_once() {
        assert_eq!(with_new_items(list(&["wifi", "clock"]), 0), list(&["wifi", "next", "notes", "todo", "notifications", "clock"]));
        assert_eq!(with_new_items(list(&["clock", "todo"]), 1), list(&["notifications", "clock", "next", "notes", "todo"]));
        assert_eq!(with_new_items(list(&["wifi"]), 0), list(&["wifi", "next", "notes", "todo", "notifications"]));
    }

    #[test]
    fn next_sits_before_todo_and_opens_no_page() {
        assert_eq!(Next.page(), None);
        assert_eq!(DEFAULT_ITEMS[9], Next);
        assert_eq!(Next.label(), "Tenggat berikutnya");
    }

    #[test]
    fn saved_list_gets_next_before_todo_once() {
        assert_eq!(with_new_items(list(&["todo", "clock"]), 2), list(&["next", "notes", "todo", "notifications", "clock"]));
        assert_eq!(with_new_items(list(&["wifi", "clock"]), 2), list(&["wifi", "next", "notifications", "notes", "clock"]), "a removed to-do stays removed");
        assert_eq!(with_new_items(list(&["wifi"]), 2), list(&["wifi", "next", "notifications", "notes"]));
        assert_eq!(with_new_items(list(&["next", "todo"]), 3), list(&["next", "notes", "todo", "notifications"]));
    }

    #[test]
    fn notifications_sit_before_the_clock_and_open_the_panel() {
        assert_eq!(DEFAULT_ITEMS[12], Notifications);
        assert_eq!(Notifications.page(), Some(PageKind::Notifications));
        assert_eq!(Notifications.label(), "Notifikasi");
    }

    #[test]
    fn saved_list_gets_notifications_before_the_clock_once() {
        let mine = list(&["clock", "wifi", "todo"]);
        assert_eq!(with_new_items(mine.clone(), 3), list(&["notifications", "clock", "wifi", "notes", "todo"]), "the user's order is kept");
        assert_eq!(with_new_items(list(&["wifi"]), 3), list(&["wifi", "notifications", "notes"]));
        assert_eq!(with_new_items(list(&["wifi"]), 5), list(&["wifi"]), "removed later: stays removed");
    }

    #[test]
    fn badge_text_hides_zero_and_caps_at_nine() {
        assert_eq!(badge_text(0), None);
        assert_eq!(badge_text(3).as_deref(), Some("3"));
        assert_eq!(badge_text(9).as_deref(), Some("9"));
        assert_eq!(badge_text(10).as_deref(), Some("9+"));
    }

    #[test]
    fn notes_sit_before_the_todo_and_open_their_page() {
        assert_eq!(ItemId::parse("notes"), Some(Notes));
        assert_eq!(Notes.name(), "notes");
        assert_eq!(Notes.label(), "Catatan");
        assert_eq!(Notes.page(), Some(PageKind::Notes));
        let at = |id| DEFAULT_ITEMS.iter().position(|&i| i == id).unwrap();
        assert_eq!(at(Notes) + 1, at(Todo));
        assert_eq!(*DEFAULT_ITEMS.last().unwrap(), Clock);
        assert_eq!(ITEMS_VERSION, 5);
    }

    #[test]
    fn saved_list_gets_notes_before_the_todo_once() {
        let mine = list(&["wifi", "next", "todo", "notifications", "clock"]);
        assert_eq!(with_new_items(mine, 4), list(&["wifi", "next", "notes", "todo", "notifications", "clock"]));
        assert_eq!(with_new_items(list(&["wifi", "clock"]), 4), list(&["wifi", "notes", "clock"]), "no to-do: before the clock");
        assert_eq!(with_new_items(list(&["wifi"]), 5), list(&["wifi"]), "removed later: stays removed");
    }

    #[test]
    fn empty_list_shows_nothing() {
        assert!(items(Some(&[]), true, true).is_empty());
    }
}
