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
    Clock,
}

pub const DEFAULT_ITEMS: [ItemId; 10] = [
    ItemId::Tray,
    ItemId::Lyrics,
    ItemId::Media,
    ItemId::Weather,
    ItemId::Usage,
    ItemId::Wifi,
    ItemId::Volume,
    ItemId::Battery,
    ItemId::ControlCenter,
    ItemId::Clock,
];

impl ItemId {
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
        assert_eq!(DEFAULT_ITEMS[9], Clock);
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
    fn empty_list_shows_nothing() {
        assert!(items(Some(&[]), true, true).is_empty());
    }
}
