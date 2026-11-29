//! Windows notifications from "KipShell" (to-do reminders). An unpackaged app may only send them
//! with an AppUserModelID that a Start Menu shortcut carries, so `ensure_shortcut` makes that
//! shortcut once. The texts shown are the user's own: never logged.

use std::sync::Mutex;
use windows::core::{Interface, HSTRING, IInspectable};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::{PropVariantChangeType, PROPVAR_CHANGE_FLAGS};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::UI::Notifications::{ToastActivatedEventArgs, ToastNotification, ToastNotificationManager};

pub const AUMID: &str = "KipShell";
/// Toasts kept alive so their buttons still reach us (the oldest are dropped).
const KEEP: usize = 16;

static LIVE: Mutex<Vec<ToastNotification>> = Mutex::new(Vec::new());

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

/// Shows a toast from `xml`; `on` gets the activation argument (the toast's `launch` or a
/// button's `arguments`) on a WinRT thread.
pub fn show(xml: &str, on: impl Fn(String) + Send + 'static) -> Option<()> {
    let doc = XmlDocument::new().ok()?;
    doc.LoadXml(&HSTRING::from(xml)).ok()?;
    let toast = ToastNotification::CreateToastNotification(&doc).ok()?;
    toast
        .Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, args| {
            if let Some(a) = args.as_ref().and_then(|a| a.cast::<ToastActivatedEventArgs>().ok()) {
                if let Ok(arg) = a.Arguments() {
                    on(arg.to_string());
                }
            }
            Ok(())
        }))
        .ok()?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID)).ok()?;
    notifier.Show(&toast).ok()?;
    if let Ok(mut live) = LIVE.lock() {
        if live.len() >= KEEP {
            live.remove(0);
        }
        live.push(toast);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_escape_covers_markup_and_controls() {
        assert_eq!(xml_escape("a<b>&\"c'\u{1}"), "a&lt;b&gt;&amp;&quot;c&apos;");
        assert_eq!(xml_escape("baris\nkedua"), "baris\nkedua");
    }
}
