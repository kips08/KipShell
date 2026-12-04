//! Every icon KipShell draws, once: its SF Symbols code point in the user's installed SF Pro
//! (pinned to "Version 16.0d18e1"; checked per glyph at start) and its Segoe Fluent Icons
//! fallback. Nothing of SF Pro is shipped; this is only a table of numbers.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Symbol {
    /// Signal strength 0..=3 (3 = full).
    Wifi(u8),
    WifiOff,
    /// Waves 0..=3.
    Speaker(u8),
    SpeakerMuted,
    Bell,
    BellOff,
    ControlCenter,
    Checklist,
    ChecklistDone,
    Stopwatch,
    ChevronUp,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Check,
    Close,
    Plus,
    Search,
    Apps,
    Note,
    Lock,
    Eye,
    EyeSlash,
    Gear,
    Bluetooth,
    MusicNote,
    Play,
    Pause,
    Previous,
    Next,
    List,
    Calendar,
    Window,
    WindowsSettings,
    TaskManager,
    Restart,
    Power,
    SignOut,
    MenuBar,
    Dock,
    Keyboard,
    /// The dock's Recycle Bin, empty and with items in it.
    Trash,
    TrashFull,
    // Weather (also Moon for Do Not Disturb / sleep).
    Sun,
    Moon,
    CloudSun,
    Cloud,
    Rain,
    Drizzle,
    Snow,
    Thunder,
    Fog,
    Wind,
}

/// How an icon is drawn: an SF Symbols glyph, a Segoe Fluent Icons glyph, or geometry
/// KipShell draws itself in the SF style (the weaker Wi-Fi levels SF Pro lacks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Sf(char),
    Segoe(char),
    Drawn(Symbol),
}

const SF_BASE: u32 = 0x10_0000;

impl Symbol {
    pub const ALL: &'static [Symbol] = &[
        Symbol::Wifi(0), Symbol::Wifi(1), Symbol::Wifi(2), Symbol::Wifi(3), Symbol::WifiOff,
        Symbol::Speaker(0), Symbol::Speaker(1), Symbol::Speaker(2), Symbol::Speaker(3), Symbol::SpeakerMuted,
        Symbol::Bell, Symbol::BellOff, Symbol::ControlCenter, Symbol::Checklist, Symbol::ChecklistDone,
        Symbol::Stopwatch, Symbol::ChevronUp, Symbol::ChevronDown, Symbol::ChevronLeft, Symbol::ChevronRight,
        Symbol::Check, Symbol::Close, Symbol::Plus, Symbol::Search, Symbol::Apps, Symbol::Note, Symbol::Lock,
        Symbol::Eye, Symbol::EyeSlash, Symbol::Gear, Symbol::Bluetooth, Symbol::MusicNote, Symbol::Play,
        Symbol::Pause, Symbol::Previous, Symbol::Next, Symbol::List, Symbol::Calendar, Symbol::Window,
        Symbol::WindowsSettings, Symbol::TaskManager, Symbol::Restart, Symbol::Power, Symbol::SignOut,
        Symbol::MenuBar, Symbol::Dock, Symbol::Keyboard, Symbol::Trash, Symbol::TrashFull, Symbol::Sun, Symbol::Moon, Symbol::CloudSun,
        Symbol::Cloud, Symbol::Rain, Symbol::Drizzle, Symbol::Snow, Symbol::Thunder, Symbol::Fog, Symbol::Wind,
    ];

    /// The SF Symbols code point, or None when it is not mapped (or not verified) yet.
    pub fn sf(self) -> Option<u32> {
        use Symbol::*;
        let offset = match self {
            Wifi(_) => 0x647,
            WifiOff => 0x648,
            Speaker(0) => 0x2A0,
            Speaker(1) => 0x2A4,
            Speaker(2) => 0x2A6,
            Speaker(_) => 0x2A8,
            SpeakerMuted => 0x2A2,
            Bell => 0x2D9,
            BellOff => 0x2DD,
            Moon => 0x1B9,
            Bluetooth => 0x45B,
            Sun => 0x1AD,
            CloudSun => 0x1D4,
            Cloud => 0x1C2,
            Drizzle => 0x1C4,
            Rain => 0x1C6,
            Fog => 0x1CA,
            Snow => 0x1CE,
            Thunder => 0x1DE,
            Wind => 0x1E4,
            Gear => 0x8CB,
            // The .fill variants, as macOS's Now Playing draws them.
            Play => 0x284,
            Pause => 0x286,
            Previous => 0x28A,
            Next => 0x28C,
            ChevronUp => 0x187,
            ChevronDown => 0x188,
            ChevronLeft => 0x189,
            ChevronRight => 0x18A,
            Check => 0x185,
            Close => 0x184,
            Plus => 0x17C,
            Search => 0x2AB,
            List => 0x2F1,
            Checklist => 0x2FA,
            Note => 0x20E,
            Apps => 0x1F7,
            Keyboard => 0x1F3,
            Trash => 0x211,
            TrashFull => 0x212,
            Lock => 0x3A0,
            Eye => 0x2ED,
            EyeSlash => 0x2EF,
            Power => 0x1A8,
            Restart => 0x148,
            Stopwatch => 0x42F,
            Calendar => 0x249,
            ControlCenter => 0x70A,
            _ => return None,
        };
        Some(SF_BASE + offset)
    }

    /// The Segoe Fluent Icons code point, always there.
    pub fn segoe(self) -> char {
        use Symbol::*;
        match self {
            Wifi(0) => '\u{E872}',
            Wifi(1) => '\u{E873}',
            Wifi(2) => '\u{E874}',
            Wifi(_) => '\u{E701}',
            WifiOff => '\u{EB5E}',
            Speaker(0) => '\u{E992}',
            Speaker(1) => '\u{E993}',
            Speaker(2) => '\u{E994}',
            Speaker(_) => '\u{E995}',
            SpeakerMuted => '\u{E74F}',
            Bell => '\u{EA8F}',
            BellOff => '\u{E7ED}',
            ControlCenter => '\u{E9E9}',
            Checklist => '\u{E73A}',
            ChecklistDone => '\u{E930}',
            Stopwatch => '\u{E916}',
            ChevronUp => '\u{E70E}',
            ChevronDown => '\u{E70D}',
            ChevronLeft => '\u{E76B}',
            ChevronRight => '\u{E76C}',
            Check => '\u{E73E}',
            Close => '\u{E711}',
            Plus => '\u{E710}',
            Search => '\u{E721}',
            Apps => '\u{E71D}',
            Note => '\u{E70B}',
            Lock => '\u{E72E}',
            Eye => '\u{E890}',
            EyeSlash => '\u{ED1A}',
            Gear => '\u{E713}',
            Bluetooth => '\u{E702}',
            MusicNote => '\u{EC4F}',
            Play => '\u{E768}',
            Pause => '\u{E769}',
            Previous => '\u{E892}',
            Next => '\u{E893}',
            List => '\u{E8FD}',
            Calendar => '\u{E787}',
            Window => '\u{E8F4}',
            WindowsSettings => '\u{E770}',
            TaskManager => '\u{E9D9}',
            Restart => '\u{E72C}',
            Power => '\u{E7E8}',
            SignOut => '\u{E748}',
            MenuBar => '\u{E7F4}',
            Dock => '\u{E8A9}',
            Keyboard => '\u{E765}',
            Trash => '\u{E74D}',
            TrashFull => '\u{E107}',
            Sun => '\u{E706}',
            Moon => '\u{E708}',
            // Segoe Fluent Icons has no weather set; the bar keeps its emoji in that case.
            CloudSun | Cloud | Rain | Drizzle | Snow | Thunder | Fog | Wind => '\u{E753}',
        }
    }

    /// Drawn by KipShell when SF Pro is there: the weaker Wi-Fi levels, which SF Pro lacks.
    pub fn drawn(self) -> bool {
        matches!(self, Symbol::Wifi(0..=2))
    }

    pub fn is_weather(self) -> bool {
        use Symbol::*;
        matches!(self, CloudSun | Cloud | Rain | Drizzle | Snow | Thunder | Fog | Wind)
    }
}

/// How to draw `sym`, given which SF code points the installed font has.
pub fn pick(sym: Symbol, has_sf: impl Fn(u32) -> bool) -> Glyph {
    match sym.sf() {
        Some(cp) if has_sf(cp) => {
            if sym.drawn() {
                Glyph::Drawn(sym)
            } else {
                char::from_u32(cp).map_or(Glyph::Segoe(sym.segoe()), Glyph::Sf)
            }
        }
        _ => Glyph::Segoe(sym.segoe()),
    }
}

/// The symbol whose Segoe fallback is `c` (weather shares one glyph, so it never matches): lets
/// code that still names Segoe glyphs get SF Symbols.
pub fn from_segoe(c: char) -> Option<Symbol> {
    Symbol::ALL.iter().copied().find(|s| !s.is_weather() && s.segoe() == c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_symbol_has_a_segoe_fallback() {
        for s in Symbol::ALL {
            assert!(('\u{E000}'..='\u{F8FF}').contains(&s.segoe()), "{s:?}");
        }
    }

    #[test]
    fn a_missing_sf_glyph_falls_back() {
        assert_eq!(pick(Symbol::Bell, |_| false), Glyph::Segoe(Symbol::Bell.segoe()));
        assert_eq!(pick(Symbol::SignOut, |_| true), Glyph::Segoe(Symbol::SignOut.segoe()), "unmapped");
    }

    #[test]
    fn present_sf_glyph_is_used() {
        assert_eq!(pick(Symbol::Bell, |_| true), Glyph::Sf(char::from_u32(0x100000 + 0x2D9).unwrap()));
    }

    #[test]
    fn segoe_glyphs_map_back_to_their_symbol() {
        for &s in Symbol::ALL.iter().filter(|s| !s.is_weather()) {
            assert_eq!(from_segoe(s.segoe()), Some(s), "{s:?}: Segoe glyphs must be unique");
        }
        assert_eq!(from_segoe('\u{E753}'), None, "weather shares one glyph");
        assert_eq!(from_segoe('A'), None);
    }

    #[test]
    fn trash_is_sf_trash_and_trash_fill() {
        assert_eq!(pick(Symbol::Trash, |_| true), Glyph::Sf(char::from_u32(0x100211).unwrap()));
        assert_eq!(pick(Symbol::TrashFull, |_| true), Glyph::Sf(char::from_u32(0x100212).unwrap()));
        assert_eq!(pick(Symbol::Trash, |_| false), Glyph::Segoe('\u{E74D}'));
    }

    #[test]
    fn weak_wifi_is_drawn_when_sf_is_there() {
        assert_eq!(pick(Symbol::Wifi(1), |_| true), Glyph::Drawn(Symbol::Wifi(1)));
        assert_eq!(pick(Symbol::Wifi(1), |_| false), Glyph::Segoe('\u{E873}'));
        assert!(matches!(pick(Symbol::Wifi(3), |_| true), Glyph::Sf(_)), "full strength is SF's own wifi");
    }
}
