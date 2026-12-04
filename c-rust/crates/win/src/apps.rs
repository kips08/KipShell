//! App windows for the dock, their AppUserModelIDs, the taskbar's pins, and launching/focusing apps.
//! Nothing here waits on another app (ShowWindowAsync, PostMessage), so a hung app cannot freeze the dock.

use crate::scene::{is_cloaked, process_path, window_pid, window_text};
use island_core::dock_model::{Item, Pin, Window};
use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_FileDescription};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{
    ApplicationDocumentLists, IApplicationDocumentLists, IShellItem, IShellItem2, IShellLinkW, SHCreateItemFromParsingName,
    ShellExecuteW, ShellLink, ADLT_RECENT, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongW, IsIconic, IsWindowVisible,
    PostMessageW, SetForegroundWindow, ShowWindowAsync, SwitchToThisWindow, ASFW_ANY, GWL_EXSTYLE, GW_OWNER, SW_MINIMIZE, SW_RESTORE, SW_SHOWNORMAL,
    WM_CLOSE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

fn store_string(store: &IPropertyStore) -> Option<String> {
    // SAFETY: reads one property into a PROPVARIANT we own and frees the string COM allocated.
    unsafe {
        let value = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let text = PropVariantToStringAlloc(&value).ok()?;
        let s = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as _));
        s.filter(|s| !s.is_empty())
    }
}

fn window_app_id(hwnd: HWND) -> Option<String> {
    // SAFETY: reads the window's property store (no message is sent to the window).
    let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(hwnd).ok()? };
    store_string(&store)
}

/// The window's AppUserModelID, else its Store package's.
pub(crate) fn app_id(hwnd: HWND, pid: u32) -> Option<String> {
    window_app_id(hwnd).or_else(|| package_app_id(pid))
}

/// A Store app's AppUserModelID ("Family!App"), from its process.
fn package_app_id(pid: u32) -> Option<String> {
    // SAFETY: opens the process for a limited query, reads into a local buffer and closes the handle.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let result = GetApplicationUserModelId(process, &mut len, PWSTR(buf.as_mut_ptr()));
        let _ = CloseHandle(process);
        (result.is_ok() && len > 1).then(|| String::from_utf16_lossy(&buf[..len as usize - 1]))
    }
}

struct Collect {
    own_pid: u32,
    out: Vec<Window>,
}

extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam is the &mut Collect passed by `windows()`, alive for the whole EnumWindows call.
    let c = unsafe { &mut *(lparam.0 as *mut Collect) };
    // SAFETY: reads styles and owner of a window handle given to us by EnumWindows.
    let (visible, ex, owner) = unsafe {
        (IsWindowVisible(hwnd).as_bool(), GetWindowLongW(hwnd, GWL_EXSTYLE) as u32, GetWindow(hwnd, GW_OWNER).unwrap_or_default())
    };
    let app_window = ex & WS_EX_APPWINDOW.0 != 0;
    // Alt+Tab rules: a visible, uncloaked, unowned (or app) window that isn't a tool window.
    if !visible || is_cloaked(hwnd) || (!owner.is_invalid() && !app_window) || (ex & WS_EX_TOOLWINDOW.0 != 0 && !app_window) {
        return true.into();
    }
    let title = window_text(hwnd);
    let pid = window_pid(hwnd);
    if title.is_empty() || pid == c.own_pid {
        return true.into();
    }
    let exe = process_path(pid).unwrap_or_default().to_lowercase();
    let app_id = app_id(hwnd, pid).unwrap_or_else(|| exe.clone());
    c.out.push(Window { hwnd: hwnd.0 as isize, app_id, exe, title });
    true.into()
}

/// Windows the dock shows, front to back.
pub fn windows() -> Vec<Window> {
    // SAFETY: reads our own process id.
    let mut c = Collect { own_pid: unsafe { GetCurrentProcessId() }, out: Vec::new() };
    // SAFETY: `c` outlives the call; the callback only touches it through lparam.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut c as *mut Collect as isize)) };
    c.out
}

/// Reads a shortcut: (target path, AppUserModelID).
fn read_link(path: &str) -> Option<(String, Option<String>)> {
    // SAFETY: COM calls on a ShellLink object we create and own; buffers are local.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(path), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        let _ = link.GetPath(&mut buf, std::ptr::null_mut(), 0);
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let target = String::from_utf16_lossy(&buf[..end]);
        let aumid = link.cast::<IPropertyStore>().ok().and_then(|s| store_string(&s));
        Some((target, aumid))
    }
}

/// The taskbar's own pins, in folder order (Explorer keeps the real order in the registry; good enough).
pub fn import_taskbar_pins() -> Vec<Pin> {
    let Some(appdata) = std::env::var_os("APPDATA") else { return Vec::new() };
    let dir = std::path::Path::new(&appdata).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut pins = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case("lnk")) {
            continue;
        }
        let path_s = path.to_string_lossy().into_owned();
        let Some((target, aumid)) = read_link(&path_s) else { continue };
        let app_id = aumid.unwrap_or_else(|| target.to_lowercase());
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        pins.push(Pin { app_id, path: path_s, name, target: target.to_lowercase() });
    }
    pins
}

/// What opens a packaged app (or any Apps folder entry) by its AppUserModelID.
pub fn apps_folder(aumid: &str) -> String {
    format!(r"shell:AppsFolder\{aumid}")
}

/// What to open for an item: its shortcut, its exe, or its packaged-app id.
pub fn launch_target(item: &Item) -> String {
    match &item.pin {
        Some(pin) => pin.path.clone(),
        None if item.app_id.contains('\\') => item.app_id.clone(),
        None => apps_folder(&item.app_id),
    }
}

/// The name the shell shows for an app: its Apps folder entry (packaged apps), else the exe's
/// FileDescription. None when neither has one. Blocks on COM: call once per app, not per frame.
pub fn display_name(app_id: &str, exe: &str) -> Option<String> {
    let take = |p: PWSTR| {
        // SAFETY: `p` is a COM-allocated string we own; read once, then freed.
        let s = unsafe { p.to_string().ok() };
        unsafe { CoTaskMemFree(Some(p.0 as _)) };
        s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
    };
    // SAFETY: shell items we create and own; strings COM allocates go through `take`.
    unsafe {
        if !app_id.is_empty() && !app_id.contains('\\') {
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(apps_folder(app_id)), None) {
                if let Some(name) = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok().and_then(take) {
                    return Some(name);
                }
            }
        }
        let item = SHCreateItemFromParsingName::<_, _, IShellItem2>(&HSTRING::from(exe), None).ok()?;
        item.GetString(&PKEY_FileDescription).ok().and_then(take)
    }
}

/// Where the item's icon can be read from, best first.
pub fn icon_sources(item: &Item, exe: Option<&str>) -> Vec<String> {
    let mut out = vec![launch_target(item)];
    if item.pin.is_some() && !item.app_id.contains('\\') {
        out.push(apps_folder(&item.app_id));
    }
    out.extend(exe.map(str::to_owned));
    out
}

/// Opens `path` through Explorer: we run elevated, and an app started straight from here would be elevated too.
/// The desktop's own Explorer runs the ShellExecute, so the app gets SW_SHOWNORMAL (or its shortcut's
/// show command) like a taskbar launch and restores its last size; `explorer.exe <path>`, the fallback,
/// hands it SW_SHOWDEFAULT, and apps that only restore on SW_SHOWNORMAL then open windowed.
pub fn open_path(path: &str) {
    if let Err(e) = open_via_desktop(path) {
        island_core::log::write(&format!("apps: desktop ShellExecute failed ({e}), using explorer.exe"));
        open_via_explorer_exe(path);
    }
}

/// Raymond Chen's "launch unelevated from an elevated process": desktop window → its folder view →
/// the Shell.Application object living in Explorer → IShellDispatch2::ShellExecute.
fn open_via_desktop(path: &str) -> windows::core::Result<()> {
    use windows::core::{Interface, BSTR, VARIANT};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IDispatch, IServiceProvider, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{
        IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellView, IShellWindows, ShellWindows, SID_STopLevelBrowser,
        SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH,
    };
    // SAFETY: COM calls on interfaces we create and own; the VARIANTs outlive the calls that read them.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); // already initialized on UI threads: harmless
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let (empty, mut hwnd) = (VARIANT::default(), 0i32);
        let desktop = windows.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser = desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        let view: IShellView = browser.QueryActiveShellView()?;
        let folder: IShellFolderViewDual = view.GetItemObject::<IDispatch>(SVGIO_BACKGROUND)?.cast()?; // the view hands out IDispatch only
        let shell: IShellDispatch2 = folder.Application()?.cast()?;
        shell.ShellExecute(&BSTR::from(path), &empty, &empty, &VARIANT::from("open"), &VARIANT::from(SW_SHOWNORMAL.0))
    }
}

fn open_via_explorer_exe(path: &str) {
    let args = HSTRING::from(format!("\"{path}\""));
    // SAFETY: ShellExecuteW with owned, NUL-terminated strings.
    unsafe { ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from("explorer.exe"), &args, PCWSTR::null(), SW_SHOWNORMAL) };
}

pub fn launch(item: &Item) {
    open_path(&launch_target(item));
}

pub fn focus(hwnd: isize) {
    let hwnd = HWND(hwnd as _);
    // SAFETY: plain window-state calls on a handle; a stale handle just fails.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
        // A UAC "is requesting permission" button belongs to consent.exe (SYSTEM): UIPI drops our restore
        // and the focus can't stick. SwitchToThisWindow is the taskbar's own path and gets through.
        if GetForegroundWindow() != hwnd {
            SwitchToThisWindow(hwnd, true);
        }
    }
}

pub fn minimize(hwnd: isize) {
    // SAFETY: ShowWindowAsync on a handle; a stale handle just fails.
    let _ = unsafe { ShowWindowAsync(HWND(hwnd as _), SW_MINIMIZE) };
}

/// Asks the window to close; false when the request could not be posted (gone, or UIPI-blocked).
pub fn close(hwnd: isize) -> bool {
    // SAFETY: posts (never sends) WM_CLOSE, so a hung app can't block us.
    unsafe { PostMessageW(HWND(hwnd as _), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok()
}

/// The app's recent documents as (name, path), newest first. Empty when the app keeps none.
pub fn recent_documents(app_id: &str, max: usize) -> Vec<(String, String)> {
    let mut out = Vec::new();
    // SAFETY: COM calls on objects we create and own; strings COM allocates are freed.
    unsafe {
        let Ok(lists) = CoCreateInstance::<_, IApplicationDocumentLists>(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER) else {
            return out;
        };
        if lists.SetAppID(&HSTRING::from(app_id)).is_err() {
            return out;
        }
        let Ok(array) = lists.GetList::<IObjectArray>(ADLT_RECENT, max as u32) else { return out };
        for i in 0..array.GetCount().unwrap_or(0) {
            let Ok(item) = array.GetAt::<IShellItem>(i) else { continue };
            let (Ok(name), Ok(path)) = (item.GetDisplayName(SIGDN_NORMALDISPLAY), item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING)) else {
                continue;
            };
            out.push((name.to_string().unwrap_or_default(), path.to_string().unwrap_or_default()));
            CoTaskMemFree(Some(name.0 as _));
            CoTaskMemFree(Some(path.0 as _));
        }
    }
    out
}
