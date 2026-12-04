//! The data apps send the taskbar with `Shell_NotifyIcon` (WM_COPYDATA,
//! `dwData == 1`), and the list of tray icons it builds up.
//!
//! Layout, little-endian, handles always 32-bit (also on 64-bit Windows):
//! ```text
//! off  size  field
//! 0    4     dwSignature   = 0x34753423
//! 4    4     dwMessage     (NIM_*)
//! 8    4     cbSize
//! 12   4     hWnd
//! 16   4     uID
//! 20   4     uFlags
//! 24   4     uCallbackMessage
//! 28   4     hIcon
//! 32   256   szTip         [u16; 128]
//! 288  4     dwState
//! 292  4     dwStateMask
//! 296  512   szInfo        [u16; 256]
//! 808  4     uTimeout/uVersion
//! 812  128   szInfoTitle   [u16; 64]
//! 940  4     dwInfoFlags
//! 944  16    guidItem
//! 960  4     hBalloonIcon
//! ```

const SIGNATURE: u32 = 0x3475_3423;
const MIN_LEN: usize = 32;
const NIF_MESSAGE: u32 = 0x01;
const NIF_ICON: u32 = 0x02;
const NIF_TIP: u32 = 0x04;
const NIF_STATE: u32 = 0x08;
const NIF_GUID: u32 = 0x20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    Add,
    Modify,
    Delete,
    SetFocus,
    SetVersion,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrayIconData {
    pub hwnd: u32,
    pub uid: u32,
    pub flags: u32,
    pub callback_message: u32,
    pub hicon: u32,
    pub tip: String,
    pub state: u32,
    pub state_mask: u32,
    pub version: u32,
    pub guid: Option<[u8; 16]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMessage {
    pub command: TrayCommand,
    pub data: TrayIconData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    NotTrayMessage,
    TooShort,
    BadSignature,
    UnknownCommand(u32),
}

fn u32_at(bytes: &[u8], off: usize) -> Option<u32> {
    bytes.get(off..off + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// A NUL-terminated UTF-16 string of at most `chars` units, or "" when the bytes aren't there.
fn wide_at(bytes: &[u8], off: usize, chars: usize) -> String {
    let Some(raw) = bytes.get(off..off + chars * 2) else {
        return String::new();
    };
    let units: Vec<u16> = raw
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

/// Half the side of the box `icon_rect_reply` puts round the cursor (px).
pub const ICON_HALF: i32 = 12;

/// The answer to `Shell_NotifyIconGetRect` (`dwData == 3`: magic, then 1 for the top-left
/// corner or 2 for the bottom-right): a box round the cursor, as (x, y) packed in one LPARAM.
/// Explorer's own answer is its hidden taskbar's, which puts an app's menu at the screen's corner.
/// shortcut: the cursor stands in for the icon (apps ask right after its click), upgrade by passing the icon's rect.
pub fn icon_rect_reply(dw_data: usize, bytes: &[u8], cursor: (i32, i32)) -> Option<isize> {
    if dw_data != 3 || bytes.len() < 8 || u32::from_le_bytes(bytes[0..4].try_into().ok()?) != 0x3475_3423 {
        return None;
    }
    let d = match u32::from_le_bytes(bytes[4..8].try_into().ok()?) {
        1 => -ICON_HALF,
        2 => ICON_HALF,
        _ => return None,
    };
    let (x, y) = (cursor.0 + d, cursor.1 + d);
    Some(((y as u16 as u32) << 16 | x as u16 as u32) as i32 as isize)
}

/// Where to move a tray icon's menu that opened far from the cursor: apps place it from the
/// hidden taskbar (Explorer's own icons and Bluetooth in the screen's corner, MFC apps such as
/// FortiClient over the tray, bottom right). `menu` and `screen` are [left, top, right, bottom];
/// None leaves a menu that opened at the cursor where it is.
pub fn stray_menu_fix(menu: [i32; 4], cursor: (i32, i32), screen: [i32; 4]) -> Option<(i32, i32)> {
    const FAR: i32 = 64;
    let dx = (menu[0] - cursor.0).max(cursor.0 - menu[2]).max(0);
    let dy = (menu[1] - cursor.1).max(cursor.1 - menu[3]).max(0);
    if dx <= FAR && dy <= FAR {
        return None;
    }
    let (w, h) = (menu[2] - menu[0], menu[3] - menu[1]);
    let x = cursor.0.min(screen[2] - w).max(screen[0]);
    let y = if cursor.1 + h > screen[3] { (cursor.1 - h).max(screen[1]) } else { cursor.1 };
    Some((x, y))
}

pub fn parse_copydata(dw_data: usize, bytes: &[u8]) -> Result<TrayMessage, ParseError> {
    if dw_data != 1 {
        return Err(ParseError::NotTrayMessage);
    }
    if bytes.len() < MIN_LEN {
        return Err(ParseError::TooShort);
    }
    let at = |off| u32_at(bytes, off).unwrap_or(0);
    if at(0) != SIGNATURE {
        return Err(ParseError::BadSignature);
    }
    let command = match at(4) {
        0 => TrayCommand::Add,
        1 => TrayCommand::Modify,
        2 => TrayCommand::Delete,
        3 => TrayCommand::SetFocus,
        4 => TrayCommand::SetVersion,
        other => return Err(ParseError::UnknownCommand(other)),
    };
    let flags = at(20);
    let data = TrayIconData {
        hwnd: at(12),
        uid: at(16),
        flags,
        callback_message: at(24),
        hicon: at(28),
        tip: if flags & NIF_TIP != 0 { wide_at(bytes, 32, 128) } else { String::new() },
        state: at(288),
        state_mask: at(292),
        // The same field is uTimeout for every other command.
        version: if command == TrayCommand::SetVersion { at(808) } else { 0 },
        guid: if flags & NIF_GUID != 0 {
            bytes.get(944..960).map(|g| g.try_into().unwrap())
        } else {
            None
        },
    };
    Ok(TrayMessage { command, data })
}

/// The tray icons as the apps describe them, in the order they were added.
#[derive(Debug, Clone, Default)]
pub struct TrayStore {
    icons: Vec<TrayIconData>,
}

impl TrayStore {
    pub fn icons(&self) -> &[TrayIconData] {
        &self.icons
    }

    /// Explorer restarted: apps add all their icons again.
    pub fn clear(&mut self) {
        self.icons.clear();
    }

    /// Keeps the icons `keep` accepts; true when any were removed.
    pub fn retain(&mut self, keep: impl FnMut(&TrayIconData) -> bool) -> bool {
        let before = self.icons.len();
        self.icons.retain(keep);
        self.icons.len() != before
    }

    fn position(&self, data: &TrayIconData) -> Option<usize> {
        self.icons.iter().position(|icon| match (data.guid, icon.guid) {
            (Some(a), Some(b)) => a == b,
            _ => icon.hwnd == data.hwnd && icon.uid == data.uid,
        })
    }

    pub fn apply(&mut self, msg: &TrayMessage) {
        let found = self.position(&msg.data);
        match (msg.command, found) {
            (TrayCommand::Add, Some(i)) | (TrayCommand::Modify, Some(i)) => merge(&mut self.icons[i], &msg.data),
            (TrayCommand::Add, None) => self.icons.push(msg.data.clone()),
            (TrayCommand::Delete, Some(i)) => {
                self.icons.remove(i);
            }
            (TrayCommand::SetVersion, Some(i)) => self.icons[i].version = msg.data.version,
            _ => {} // unknown icon, or SetFocus: nothing to keep
        }
    }
}

/// Copies only the fields the message's flags say it carries.
fn merge(icon: &mut TrayIconData, data: &TrayIconData) {
    icon.hwnd = data.hwnd;
    icon.uid = data.uid;
    if data.flags & NIF_MESSAGE != 0 {
        icon.callback_message = data.callback_message;
    }
    if data.flags & NIF_ICON != 0 {
        icon.hicon = data.hicon;
    }
    if data.flags & NIF_TIP != 0 {
        icon.tip = data.tip.clone();
    }
    if data.flags & NIF_STATE != 0 {
        icon.state = (icon.state & !data.state_mask) | (data.state & data.state_mask);
    }
    icon.flags |= data.flags;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identifier(message: u32) -> Vec<u8> {
        let mut b = 0x3475_3423u32.to_le_bytes().to_vec();
        b.extend(message.to_le_bytes());
        b.extend([0u8; 32]);
        b
    }

    #[test]
    fn a_menu_in_the_screens_corner_moves_to_the_cursor_and_stays_on_screen() {
        let screen = [0, 0, 1920, 1080];
        // Bluetooth's menu at (0,0), 320x256, cursor on the grid: it moves to the cursor.
        // At the right edge it is pulled back so all of it shows.
        assert_eq!(stray_menu_fix([0, 0, 320, 256], (1700, 125), screen), Some((1920 - 320, 125)));
        assert_eq!(stray_menu_fix([0, 0, 320, 256], (600, 125), screen), Some((600, 125)));
        // Near the bottom it opens upward from the cursor.
        assert_eq!(stray_menu_fix([0, 0, 320, 256], (600, 1000), screen), Some((600, 1000 - 256)));
        // A menu already by the cursor, or one placed anywhere but the corner, is left alone.
        assert_eq!(stray_menu_fix([0, 0, 320, 256], (20, 30), screen), None);
        assert_eq!(stray_menu_fix([1200, 40, 1520, 296], (1315, 125), screen), None);
    }

    #[test]
    fn a_menu_placed_by_the_hidden_taskbar_moves_to_the_cursor() {
        let screen = [0, 0, 1920, 1080];
        // An MFC app (FortiClient) opens its menu over the hidden taskbar's tray, bottom right.
        assert_eq!(stray_menu_fix([1600, 760, 1880, 1040], (1315, 12), screen), Some((1315, 12)));
        // A menu opened at the cursor (here up-left of it) is left alone, even if it doesn't contain it.
        assert_eq!(stray_menu_fix([1035, 14, 1315, 300], (1315, 12), screen), None);
    }

    #[test]
    fn an_icons_rect_is_the_box_round_the_cursor_packed_as_two_points() {
        // Message 1 asks for the top-left corner, 2 for the bottom-right, as (x, y) in one LPARAM.
        assert_eq!(icon_rect_reply(3, &identifier(1), (1213, 125)), Some(((125 - ICON_HALF) << 16 | (1213 - ICON_HALF)) as isize));
        assert_eq!(icon_rect_reply(3, &identifier(2), (1213, 125)), Some(((125 + ICON_HALF) << 16 | (1213 + ICON_HALF)) as isize));
        // Off the left edge of the primary screen x is negative: it still packs as a signed 16-bit value.
        let packed = icon_rect_reply(3, &identifier(1), (-100, 20)).unwrap();
        assert_eq!(((packed & 0xFFFF) as i16, (packed >> 16) as i16), ((-100 - ICON_HALF) as i16, (20 - ICON_HALF) as i16));
        // Anything else is not ours to answer.
        assert_eq!(icon_rect_reply(1, &identifier(1), (0, 0)), None);
        assert_eq!(icon_rect_reply(3, &identifier(7), (0, 0)), None);
        assert_eq!(icon_rect_reply(3, &[0u8; 4], (0, 0)), None);
        assert_eq!(icon_rect_reply(3, &{ let mut b = identifier(1); b[0] = 0; b }, (0, 0)), None);
    }

    /// Bytes laid out as Shell_NotifyIcon sends them (see the table in the module docs).
    fn build(msg: u32, flags: u32, hwnd: u32, uid: u32, tip: &str, guid: Option<[u8; 16]>) -> Vec<u8> {
        let mut b = vec![0u8; 964];
        let put = |b: &mut Vec<u8>, off: usize, v: u32| b[off..off + 4].copy_from_slice(&v.to_le_bytes());
        put(&mut b, 0, 0x3475_3423);
        put(&mut b, 4, msg);
        put(&mut b, 8, 956);
        put(&mut b, 12, hwnd);
        put(&mut b, 16, uid);
        put(&mut b, 20, flags | if guid.is_some() { 0x20 } else { 0 });
        put(&mut b, 24, 0x8001);
        put(&mut b, 28, 0xABCD);
        for (i, unit) in tip.encode_utf16().enumerate() {
            b[32 + i * 2..34 + i * 2].copy_from_slice(&unit.to_le_bytes());
        }
        if let Some(g) = guid {
            b[944..960].copy_from_slice(&g);
        }
        b
    }

    #[test]
    fn rejects_other_dwdata() {
        assert_eq!(parse_copydata(2, &build(0, 0, 1, 1, "", None)), Err(ParseError::NotTrayMessage));
    }

    #[test]
    fn rejects_short() {
        assert_eq!(parse_copydata(1, &[0u8; 20]), Err(ParseError::TooShort));
    }

    #[test]
    fn rejects_bad_signature() {
        let mut b = build(0, 0, 1, 1, "", None);
        b[0] = 0;
        assert_eq!(parse_copydata(1, &b), Err(ParseError::BadSignature));
    }

    #[test]
    fn rejects_unknown_command() {
        assert_eq!(parse_copydata(1, &build(9, 0, 1, 1, "", None)), Err(ParseError::UnknownCommand(9)));
    }

    #[test]
    fn parses_add_with_tip() {
        let m = parse_copydata(1, &build(0, 1 | 2 | 4, 0x1234, 7, "Volume", None)).unwrap();
        assert_eq!(m.command, TrayCommand::Add);
        assert_eq!(m.data.tip, "Volume");
        assert_eq!((m.data.hwnd, m.data.uid), (0x1234, 7));
        assert_eq!((m.data.callback_message, m.data.hicon), (0x8001, 0xABCD));
    }

    #[test]
    fn tip_ignored_without_nif_tip() {
        assert_eq!(parse_copydata(1, &build(0, 1, 1, 1, "x", None)).unwrap().data.tip, "");
    }

    #[test]
    fn parses_minimal_32_bytes() {
        let b = build(0, 1, 5, 6, "", None);
        let m = parse_copydata(1, &b[..32]).unwrap();
        assert_eq!((m.data.hwnd, m.data.uid), (5, 6));
        assert_eq!(m.data.guid, None);
    }

    #[test]
    fn store_add_modify_delete() {
        let mut s = TrayStore::default();
        s.apply(&parse_copydata(1, &build(0, 4, 1, 1, "a", None)).unwrap());
        assert_eq!(s.icons().len(), 1);
        s.apply(&parse_copydata(1, &build(1, 4, 1, 1, "b", None)).unwrap());
        assert_eq!(s.icons().len(), 1);
        assert_eq!(s.icons()[0].tip, "b");
        s.apply(&parse_copydata(1, &build(2, 0, 1, 1, "", None)).unwrap());
        assert!(s.icons().is_empty());
    }

    #[test]
    fn store_keys_by_guid_when_present() {
        let g = Some([7u8; 16]);
        let mut s = TrayStore::default();
        s.apply(&parse_copydata(1, &build(0, 4, 1, 1, "a", g)).unwrap());
        s.apply(&parse_copydata(1, &build(0, 4, 2, 9, "b", g)).unwrap());
        assert_eq!(s.icons().len(), 1);
    }

    #[test]
    fn add_does_not_take_timeout_as_version() {
        // For NIM_ADD the field at 808 is uTimeout, not uVersion.
        let mut b = build(0, 1, 1, 1, "", None);
        b[808..812].copy_from_slice(&0xFFFF_FFFEu32.to_le_bytes());
        assert_eq!(parse_copydata(1, &b).unwrap().data.version, 0);
    }

    #[test]
    fn set_version_updates_known_icon() {
        let mut s = TrayStore::default();
        s.apply(&parse_copydata(1, &build(0, 1, 1, 1, "", None)).unwrap());
        let mut b = build(4, 0, 1, 1, "", None);
        b[808..812].copy_from_slice(&4u32.to_le_bytes());
        s.apply(&parse_copydata(1, &b).unwrap());
        assert_eq!(s.icons()[0].version, 4);
    }

    #[test]
    fn clear_forgets_every_icon() {
        let mut s = TrayStore::default();
        s.apply(&parse_copydata(1, &build(0, 1, 1, 1, "", None)).unwrap());
        s.clear();
        assert!(s.icons().is_empty());
    }

    #[test]
    fn retain_drops_icons_of_closed_windows() {
        let mut s = TrayStore::default();
        s.apply(&parse_copydata(1, &build(0, 4, 1, 1, "gone", None)).unwrap());
        s.apply(&parse_copydata(1, &build(0, 4, 2, 1, "alive", None)).unwrap());
        assert!(s.retain(|icon| icon.hwnd == 2));
        assert_eq!(s.icons().len(), 1);
        assert_eq!(s.icons()[0].tip, "alive");
        assert!(!s.retain(|_| true), "nothing removed -> false");
    }

    #[test]
    fn modify_keeps_fields_not_flagged() {
        let mut s = TrayStore::default();
        s.apply(&parse_copydata(1, &build(0, 2 | 4, 1, 1, "tip", None)).unwrap());
        // Modify with only NIF_ICON: the tip must stay.
        s.apply(&parse_copydata(1, &build(1, 2, 1, 1, "", None)).unwrap());
        assert_eq!(s.icons()[0].tip, "tip");
    }
}
