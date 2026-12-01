//! Windows notifications from "KipShell" (to-do reminders). An unpackaged app may only send them
//! with an AppUserModelID that a Start Menu shortcut carries, so `ensure_shortcut` makes that
//! shortcut once. Clicks come back as `kipshell:` links (protocol activation, see
//! `register_protocol`): a fresh kipshell.exe forwards them to the running bar, so they work even
//! though KipShell runs elevated and after a restart. The texts shown are the user's own: never logged.

use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::{PropVariantChangeType, PROPVAR_CHANGE_FLAGS};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, STGM_READ};
use windows::Win32::System::Registry::{RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

pub const AUMID: &str = "KipShell";

/// Off the UI thread (COM, file and registry work): the Start Menu shortcut and the `kipshell:`
/// protocol, both pointed at this exe.
pub fn install() {
    let _ = std::thread::Builder::new().name("toast-install".into()).spawn(|| {
        // SAFETY: joins this short-lived thread to the multithreaded apartment.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let _ = ensure_shortcut();
        let _ = register_protocol();
    });
}

/// `HKCU\Software\Classes\kipshell` opening `"<this exe>" "%1"`; rewritten only when it differs.
pub fn register_protocol() -> Option<()> {
    let exe = std::env::current_exe().ok()?;
    let command = format!("\"{}\" \"%1\"", exe.display());
    let key = w!("Software\\Classes\\kipshell\\shell\\open\\command");
    let mut buf = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buf) as u32;
    // SAFETY: reads a string into a local buffer of the stated byte size.
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, PCWSTR::null(), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)) };
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    if read.is_ok() && String::from_utf16_lossy(&buf[..end]) == command {
        return Some(());
    }
    let set = |key: PCWSTR, name: PCWSTR, value: &str| {
        let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
        // SAFETY: writes a NUL-terminated string from a local vector of the stated byte size.
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_SZ.0, Some(wide.as_ptr().cast()), (wide.len() * 2) as u32) }.ok().ok()
    };
    let root = w!("Software\\Classes\\kipshell");
    set(root, PCWSTR::null(), "URL:KipShell")?;
    set(root, w!("URL Protocol"), "")?;
    set(key, PCWSTR::null(), &command)
}

fn shortcut_path() -> Option<std::path::PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(std::path::Path::new(&appdata).join(r"Microsoft\Windows\Start Menu\Programs\KipShell.lnk"))
}

/// Makes (or points again at this exe) the Start Menu shortcut that carries `AUMID`.
/// Needs COM on the calling thread.
pub fn ensure_shortcut() -> Option<()> {
    let path = shortcut_path()?;
    let exe = std::env::current_exe().ok()?;
    let path_h = HSTRING::from(path.as_os_str());
    let exe_h = HSTRING::from(exe.as_os_str());
    // SAFETY: COM calls on a ShellLink object we create and own; the PROPVARIANTs are locals that
    // own their strings and free them when dropped.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        if file.Load(&path_h, STGM_READ).is_ok() {
            let mut buf = [0u16; 1024];
            let _ = link.GetPath(&mut buf, std::ptr::null_mut(), 0);
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let store: IPropertyStore = link.cast().ok()?;
            let id = store.GetValue(&PKEY_AppUserModel_ID).ok().and_then(|v| windows::core::BSTR::try_from(&v).ok());
            if String::from_utf16_lossy(&buf[..end]).eq_ignore_ascii_case(&exe.to_string_lossy()) && id.map(|s| s.to_string()) == Some(AUMID.to_owned()) {
                return Some(());
            }
        }
        link.SetPath(&exe_h).ok()?;
        let store: IPropertyStore = link.cast().ok()?;
        let bstr = windows::core::PROPVARIANT::from(AUMID);
        let mut wide = windows::core::PROPVARIANT::default();
        PropVariantChangeType(&mut wide, &bstr, PROPVAR_CHANGE_FLAGS(0), VT_LPWSTR).ok()?;
        store.SetValue(&PKEY_AppUserModel_ID, &wide).ok()?;
        store.Commit().ok()?;
        file.Save(&path_h, true).ok()?;
    }
    Some(())
}

/// Escapes text for the toast XML.
pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

/// Shows a toast from `xml` (its clicks are protocol links, nothing comes back to this process).
pub fn show(xml: &str) -> Option<()> {
    let doc = XmlDocument::new().ok()?;
    doc.LoadXml(&HSTRING::from(xml)).ok()?;
    let toast = ToastNotification::CreateToastNotification(&doc).ok()?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID)).ok()?;
    notifier.Show(&toast).ok()
}

/// The reminder toast XML: `title`, `line` (`todo::remind_line`), buttons "Selesai" and "Tunda 10 menit".
/// The reminder scenario keeps it on screen until one is clicked or it is dismissed; without
/// `sound` it shows silently (Pengaturan > To-do > Suara pengingat).
fn remind_xml(task_id: &str, reminder_id: &str, title: &str, line: &str, sound: bool) -> String {
    let (t, r) = (xml_escape(task_id), xml_escape(reminder_id));
    let audio = if sound { "" } else { r#"<audio silent="true"/>"# };
    format!(
        r#"<toast scenario="reminder" launch="kipshell:open/{t}" activationType="protocol"><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual><actions><action content="Selesai" activationType="protocol" arguments="kipshell:done/{t}"/><action content="Tunda 10 menit" activationType="protocol" arguments="kipshell:snooze/{r}"/></actions>{audio}</toast>"#,
        xml_escape(title),
        xml_escape(line)
    )
}

pub fn remind(task_id: &str, reminder_id: &str, title: &str, line: &str, sound: bool) -> Option<()> {
    show(&remind_xml(task_id, reminder_id, title, line, sound))
}

/// A plain one-off message (e.g. "Data Notes & To-do dipulihkan").
pub fn notice(title: &str, body: &str) -> Option<()> {
    show(&format!(
        r#"<toast><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual></toast>"#,
        xml_escape(title),
        xml_escape(body)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_escape_covers_markup_and_controls() {
        assert_eq!(xml_escape("a<b>&\"c'\u{1}"), "a&lt;b&gt;&amp;&quot;c&apos;");
        assert_eq!(xml_escape("baris\nkedua"), "baris\nkedua");
    }

    #[test]
    fn remind_xml_escapes_the_title_and_links_back() {
        let id = "{BA82E2DC-F405-47AD-B032-CF0FAA0E3933}";
        let xml = remind_xml(id, id, "a<b>\"", "Terlewat · 14.00", true);
        assert!(!xml.contains("<audio"), "the default sound");
        let quiet = remind_xml(id, id, "a", "b", false);
        assert!(quiet.contains(r#"<audio silent="true"/>"#));
        XmlDocument::new().unwrap().LoadXml(&HSTRING::from(quiet)).unwrap();
        assert!(xml.contains("<text>a&lt;b&gt;&quot;</text><text>Terlewat · 14.00</text>"));
        assert!(xml.contains(&format!(r#"launch="kipshell:open/{id}""#)));
        assert!(xml.contains(r#"scenario="reminder""#), "stays on screen until acted on");
        assert!(xml.contains(&format!(r#"arguments="kipshell:done/{id}""#)));
        assert!(xml.contains(&format!(r#"arguments="kipshell:snooze/{id}""#)));
        let doc = XmlDocument::new().unwrap();
        doc.LoadXml(&HSTRING::from(xml)).unwrap();
    }

    /// Manual: shows a real toast from "KipShell" (makes the Start Menu shortcut if missing).
    #[test]
    #[ignore]
    fn toast_shows_with_kipshell_name() {
        // SAFETY: COM for this test thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        ensure_shortcut().unwrap();
        notice("KipShell", "Tes notifikasi").unwrap();
    }
}
