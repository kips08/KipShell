//! Quick search on Alt+Space (Spotlight style): a centred glass panel with one text field and
//! results in sections (apps, to-dos, notes, actions). Made on open and destroyed on close, so it
//! holds no memory while unused. Closes on Esc, a run, or focus loss. The query is never logged.

use crate::canvas::{panel_point, shadow_margin, Canvas, Face, Font};
use crate::popover::ui::{clipboard_text, Ui, ACCENT, WHITE};
use crate::system::{Command, Snapshot};
use island_core::bar::Rgb;
use island_core::control_layout::Rect;
use island_core::motion::{moving, pop_open, OPEN_SCALE};
use island_core::search::{self, Hit, Kind};
use island_core::todo::{self, Edit, Quick};
use std::cell::RefCell;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, IShellItem, SHCreateItemFromParsingName, SHGetFileInfoW, SHFILEINFOW, SHGFI_DISPLAYNAME,
    SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetForegroundWindow, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow,
    SetTimer, ShowWindow, SW_SHOWNA, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CHAR, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_TIMER,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WIDTH: f32 = 640.0;
const FIELD: f32 = 52.0;
const ROW: f32 = 40.0;
const HEADER: f32 = 26.0;
const EMPTY: f32 = 44.0;
const BOTTOM: f32 = 8.0;
const RADIUS: f32 = 26.0;
const BG: Rgb = Rgb(28, 28, 32);
/// The panel's top, as a share of the screen's height.
const TOP: f32 = 0.22;
const FRAME: usize = 1;
const BLINK: usize = 2;
/// The worker finished scanning the Start menu.
const MSG_APPS: u32 = WM_APP + 1;
/// Apps are scanned again on an open after this long.
const APPS_FRESH: Duration = Duration::from_secs(60);
const TEXT_MAX: usize = 300;

struct Search {
    hwnd: HWND,
    canvas: Canvas,
    scale: f32,
    /// The screen's (left, top, right, bottom) px.
    screen: (f32, f32, f32, f32),
    opened: Instant,
    /// Last keystroke: the caret shows solid right after typing, then blinks.
    typed: Instant,
    text: String,
    hits: Vec<Hit>,
    /// None until something is typed (`search::first_selected`).
    sel: Option<usize>,
    /// A high surrogate from WM_CHAR waiting for its low half.
    high: Option<u16>,
    /// The foreground window right after the open: when it changes and it is not us (the
    /// foreground lock refused us, so no WA_INACTIVE ever comes), the panel closes.
    fg: HWND,
    snap: Snapshot,
    /// Where the cursor last was (window px): the move Windows sends when the panel appears
    /// under a still cursor must not take the selection from the keyboard.
    mouse: Option<isize>,
    /// App icons of the rows shown, read on first draw; gone with the panel on close.
    icons: crate::icons::Icons,
}

thread_local! {
    /// The shortcut the bar registered, shown dim beside the placeholder.
    static HOTKEY: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") };
    static SEARCH: RefCell<Option<Search>> = const { RefCell::new(None) };
}

/// Start menu shortcuts (name, .lnk path) and when they were scanned; shared with the worker.
static APPS: Mutex<Option<(Instant, Arc<Vec<(String, String)>>)>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Search) -> T) -> Option<T> {
    SEARCH.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

fn scan(dir: &Path, out: &mut Vec<(String, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            scan(&path, out);
        } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
            let path = path.to_string_lossy().into_owned();
            // The name the Start menu shows (desktop.ini LocalizedResourceName), else the stem.
            let mut info = SHFILEINFOW::default();
            // SAFETY: fills a local SHFILEINFOW of the size given; COM is initialized on this worker.
            let ok = unsafe { SHGetFileInfoW(&HSTRING::from(&path), FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut info), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_DISPLAYNAME) } != 0;
            let display = if ok { String::from_utf16_lossy(&info.szDisplayName[..info.szDisplayName.iter().position(|&c| c == 0).unwrap_or(0)]) } else { String::new() };
            if let Some(name) = search::app_name(&display, stem) {
                out.push((name, path));
            }
        }
    }
}

/// Store/UWP apps from the Apps folder (desktop apps there come from the shortcuts), by their
/// localized name, opened through `apps::apps_folder`.
fn packaged_apps(out: &mut Vec<(String, String)>) {
    // SAFETY: COM calls on shell objects we create and own; strings COM allocates are freed.
    unsafe {
        let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None) else { return };
        let Ok(items) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return };
        loop {
            let (mut one, mut n) = ([None], 0u32);
            if items.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                break;
            }
            let Some(item) = one[0].take() else { break };
            let text = |kind| {
                let p = item.GetDisplayName(kind).ok()?;
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as _));
                s
            };
            let Some(aumid) = text(SIGDN_PARENTRELATIVEPARSING).filter(|a| search::packaged_app(a)) else { continue };
            if let Some(name) = text(SIGDN_NORMALDISPLAY).and_then(|n| search::app_name(&n, &n)) {
                out.push((name, crate::apps::apps_folder(&aumid)));
            }
        }
    }
}

/// Rescans the Start menus on a worker when the list is older than a minute, then tells `hwnd`.
fn refresh_apps(hwnd: HWND) {
    let fresh = APPS.lock().ok().and_then(|a| a.as_ref().map(|(at, _)| at.elapsed() < APPS_FRESH)).unwrap_or(false);
    if fresh {
        return;
    }
    let hwnd = hwnd.0 as isize;
    std::thread::spawn(move || {
        // SAFETY: COM for this worker (shell display names, the Apps folder), undone before it ends.
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        let mut out = Vec::new();
        for var in ["ProgramData", "APPDATA"] {
            if let Some(base) = std::env::var_os(var) {
                scan(&Path::new(&base).join(r"Microsoft\Windows\Start Menu\Programs"), &mut out);
            }
        }
        packaged_apps(&mut out);
        if com {
            // SAFETY: pairs the CoInitializeEx above; every COM object here is already dropped.
            unsafe { CoUninitialize() };
        }
        out.sort_by_key(|(name, _)| name.to_lowercase());
        if let Ok(mut a) = APPS.lock() {
            *a = Some((Instant::now(), Arc::new(out)));
        }
        // SAFETY: posts a plain message; if the window is gone the post just fails.
        let _ = unsafe { PostMessageW(HWND(hwnd as _), MSG_APPS, WPARAM(0), LPARAM(0)) };
    });
}

fn apps() -> Arc<Vec<(String, String)>> {
    APPS.lock().ok().and_then(|a| a.as_ref().map(|(_, l)| l.clone())).unwrap_or_default()
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// A "+ " line read for its deadline and priority.
fn parse_typed(typed: &str) -> todo::Parsed {
    todo::parse_task(typed, unix_now(), crate::clock::local_offset(), crate::store::due_min())
}

/// Recomputes the results for what is typed; the first row is selected once something is.
fn refresh(s: &mut Search) {
    let terms = search::terms(&s.text);
    let mut hits: Vec<Hit> = apps().iter().map(|(name, path)| Hit { kind: Kind::App, label: name.clone(), detail: String::new(), key: path.clone() }).collect();
    if let Some(b) = &s.snap.board {
        hits.extend(search::board_hits(b, terms, unix_now(), crate::clock::local_offset()));
    }
    hits.extend(search::actions(s.snap.dnd));
    // The to-do row shows what was read from the line ("Besok 14.00 · Prioritas tinggi") where "Enter" would be.
    let add = match search::quick(&s.text) {
        Some(Quick::Task(t)) => {
            let p = parse_typed(&t);
            let chip = todo::quick_chip(&p, unix_now(), crate::clock::local_offset());
            Some((format!("Tambah to-do: {}", p.title), chip.unwrap_or_else(|| "Enter".into())))
        }
        Some(Quick::Note(t)) => Some((format!("Catatan baru: {t}"), "Enter".into())),
        _ => None,
    };
    s.hits = search::rank(terms, hits, search::MAX_ROWS - usize::from(add.is_some()));
    if let Some((label, detail)) = add {
        s.hits.insert(0, Hit { kind: Kind::Action, label, detail, key: search::ADD.into() });
    }
    s.sel = search::first_selected(terms, s.hits.len());
}

enum Line {
    Header(Kind),
    Row(usize),
    Empty,
}

/// What sits below the field, with each line's top and bottom (DIP); the add row has no header.
fn lines(hits: &[Hit]) -> Vec<(Line, f32, f32)> {
    let mut out = Vec::new();
    let mut y = FIELD + 6.0;
    if hits.is_empty() {
        out.push((Line::Empty, y, y + EMPTY));
        return out;
    }
    let mut last = None;
    for (i, h) in hits.iter().enumerate() {
        if h.key != search::ADD && last != Some(h.kind) {
            out.push((Line::Header(h.kind), y, y + HEADER));
            y += HEADER;
            last = Some(h.kind);
        }
        out.push((Line::Row(i), y, y + ROW));
        y += ROW;
    }
    out
}

fn height(hits: &[Hit]) -> f32 {
    lines(hits).last().map_or(FIELD, |l| l.2 + BOTTOM)
}

fn glyph(h: &Hit) -> &'static str {
    match (h.kind, h.key.as_str()) {
        (Kind::App, _) => "\u{E71D}",
        (Kind::Todo, _) => "\u{E739}",
        (Kind::Note, _) => "\u{E70B}",
        (_, search::LOCK) => "\u{E72E}",
        (_, search::DND) => "\u{E708}",
        (_, search::SETTINGS) => "\u{E713}",
        (_, search::ADD) => "\u{E710}",
        _ => "\u{E8F4}",
    }
}

/// The panel's spot on screen (px): centred, its top at 22 % of the screen's height.
fn panel_rect(s: &Search) -> Rect {
    let (l, t, r, b) = s.screen;
    let (w, h) = ((WIDTH * s.scale).round(), (height(&s.hits) * s.scale).round());
    let left = (l + (r - l - w) / 2.0).round();
    let top = (t + (b - t) * TOP).round();
    (left, top, left + w, top + h)
}

fn render(s: &mut Search) {
    let now = Instant::now();
    let sc = s.scale;
    let r = panel_rect(s);
    let (w, h) = (r.2 - r.0, r.3 - r.1);
    let (side, top, bottom) = shadow_margin(sc);
    if s.canvas.begin((w + 2.0 * side) as i32, (h + top + bottom) as i32, sc).is_err() {
        return;
    }
    let at = ((r.0 - side) as i32, (r.1 - top) as i32);
    let (u, scale) = pop_open((now - s.opened).as_secs_f32());
    let scale = moving(scale, 1.0);
    s.canvas.scale_around((side + w / 2.0, top + h / 2.0), scale);
    let shape = (side, top, side + w, top + h);
    s.canvas.shadow(shape, RADIUS * sc, 1.0);
    crate::glass::panel(&mut s.canvas, shape, RADIUS * sc, BG, at);
    s.canvas.clip(shape);
    let mut ui = Ui { canvas: &mut s.canvas, scale: sc, origin: (side, top), alpha: 1.0, now };

    // The field.
    let big = Font::Sized(Face::Text, false, 200);
    ui.label("\u{E721}", Font::Sized(Face::Icons, false, 180), (20.0, 0.0, 48.0, FIELD), false, 0.7);
    let text_r = (56.0, 0.0, WIDTH - 24.0, FIELD);
    if s.text.is_empty() {
        ui.label("Cari aplikasi, catatan, to-do…", big, text_r, false, 0.45);
        ui.label(HOTKEY.with(|h| h.get()), Font::Sized(Face::Text, false, 120), text_r, true, 0.35);
    }
    // The end of what was typed stays in view, the caret after it.
    let room = (text_r.2 - text_r.0 - 4.0) * sc;
    let mut shown = s.text.as_str();
    while !shown.is_empty() && ui.canvas.measure(shown, big) > room {
        let mut it = shown.chars();
        it.next();
        shown = it.as_str();
    }
    ui.label(shown, big, text_r, false, 0.95);
    if island_core::motion::caret_on(now - s.typed) {
        let x = text_r.0 + if shown.is_empty() { -2.0 } else { ui.canvas.measure(shown, big) / sc + 1.0 };
        let cr = ui.at((x, FIELD / 2.0 - 12.0, x + 1.5, FIELD / 2.0 + 12.0));
        ui.canvas.fill(cr, ACCENT, 1.0);
    }
    let line = ui.at((16.0, FIELD, WIDTH - 16.0, FIELD + 1.0));
    ui.canvas.fill(line, WHITE, 0.1);

    // The results.
    let (label, small) = (Font::Sized(Face::Text, false, 140), Font::Sized(Face::Text, false, 120));
    for (l, y0, y1) in lines(&s.hits) {
        match l {
            Line::Empty => ui.empty((24.0, y0, WIDTH - 24.0, y1), "\u{E721}", "Tidak ada hasil"),
            Line::Header(kind) => ui.label(search::section_title(kind), Font::Sized(Face::Text, true, 110), (24.0, y0 + 6.0, WIDTH - 24.0, y1), false, 0.6),
            Line::Row(i) => {
                let hit = &s.hits[i];
                if Some(i) == s.sel {
                    let rr = ui.at((8.0, y0, WIDTH - 8.0, y1));
                    ui.canvas.rounded(rr, 10.0 * sc, ACCENT, 0.85, None);
                }
                let icon = if hit.kind == Kind::App {
                    s.icons.for_app(ui.canvas, &hit.key, std::slice::from_ref(&hit.key), (24.0 * sc).round() as u32).cloned()
                } else {
                    None
                };
                match icon {
                    Some(b) => {
                        let ir = ui.at((23.0, y0 + 8.0, 47.0, y0 + 32.0));
                        ui.canvas.image(&b, ir, 1.0);
                    }
                    None => ui.label(glyph(hit), Font::Sized(Face::Icons, false, 160), (22.0, y0, 48.0, y1), false, 0.9),
                }
                let detail_w = if hit.detail.is_empty() { 0.0 } else { ui.canvas.measure(&hit.detail, small) / sc + 16.0 };
                ui.label(&hit.label, label, (56.0, y0, WIDTH - 24.0 - detail_w, y1), false, 0.95);
                if !hit.detail.is_empty() {
                    ui.label(&hit.detail, small, (WIDTH - 24.0 - detail_w, y0, WIDTH - 24.0, y1), true, 0.6);
                }
            }
        }
    }
    s.canvas.unclip();
    s.canvas.scale_around((0.0, 0.0), 1.0);
    if s.canvas.present(s.hwnd, at.0, at.1, u).is_err() {
        // A lost render target invalidates every app icon made from it.
        s.icons.clear();
    }
}

/// Destroys the window; the state is taken out first, so the messages that come during
/// DestroyWindow find nothing to do.
fn close() {
    let hwnd = SEARCH.with(|s| s.try_borrow_mut().ok()?.take().map(|s| s.hwnd));
    if let Some(hwnd) = hwnd {
        // SAFETY: destroys our own window on its own thread; no borrow held.
        let _ = unsafe { DestroyWindow(hwnd) };
    }
}

/// Runs the selected row, after the window is gone (these can pump messages or take focus).
fn run(hit: Hit, text: &str, dnd: Option<bool>) {
    close();
    match (hit.kind, hit.key.as_str()) {
        (Kind::App, path) => crate::apps::open_path(path),
        (Kind::Todo | Kind::Note, id) => crate::notes_window::open(Some(id.to_owned())),
        (_, search::LOCK) => {
            // SAFETY: asks Windows to lock the session; no arguments.
            let _ = unsafe { LockWorkStation() };
        }
        (_, search::DND) => crate::bar_window::send_command(Command::SetDnd(dnd != Some(true))),
        (_, search::SETTINGS) => crate::settings_window::open(),
        (_, search::NOTES) => crate::notes_window::open(None),
        (_, search::ADD) => {
            let Some(id) = crate::popover::todo::new_id() else { return };
            let edit = match search::quick(text) {
                Some(Quick::Task(typed)) => {
                    let p = parse_typed(&typed);
                    Edit::AddTask { id, group: crate::store::TUGAS.into(), parent: None, title: p.title, due: p.due, priority: p.priority }
                }
                Some(Quick::Note(title)) => Edit::AddNote { id, group: crate::store::CATATAN.into(), title, body: String::new() },
                _ => return,
            };
            crate::bar_window::send_command(Command::Todo(edit));
        }
        _ => {}
    }
}

/// The result row under a window point (px), if any.
fn row_at(s: &Search, lparam: LPARAM) -> Option<usize> {
    let (x, y) = ((lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32);
    let r = panel_rect(s);
    let ((_, py), on) = panel_point((x, y), s.scale, (r.2 - r.0, r.3 - r.1));
    if !on {
        return None;
    }
    lines(&s.hits).into_iter().find_map(|(l, y0, y1)| match l {
        Line::Row(i) if py >= y0 && py < y1 => Some(i),
        _ => None,
    })
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(|| handle(hwnd, msg, wparam, lparam)).unwrap_or_else(|_| {
        // SAFETY: ends this thread's message loop with the panic code (the taskbar gets restored).
        unsafe { PostQuitMessage(crate::bar_window::PANIC_EXIT_CODE) };
        LRESULT(0)
    })
}

/// Sets the text-changed state and redraws.
fn typed(s: &mut Search) {
    s.typed = Instant::now();
    refresh(s);
    render(s);
}

fn handle(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wparam.0 == FRAME => {
            with(|s| {
                render(s);
                if (Instant::now() - s.opened).as_secs_f32() >= OPEN_SCALE {
                    // SAFETY: stops a timer on our own window.
                    let _ = unsafe { KillTimer(hwnd, FRAME) };
                }
            });
        }
        WM_TIMER if wparam.0 == BLINK => {
            // SAFETY: reads the foreground window; no arguments.
            let fg = unsafe { GetForegroundWindow() };
            if with(|s| fg != s.hwnd && fg != s.fg) == Some(true) {
                close();
            } else {
                with(render);
            }
        }
        MSG_APPS => {
            with(|s| {
                // Apps land above the to-dos: keep the picked row by what it is, not where it was.
                let key = s.sel.and_then(|i| s.hits.get(i)).map(|h| (h.kind, h.key.clone()));
                refresh(s);
                if let Some(i) = key.and_then(|k| s.hits.iter().position(|h| (h.kind, &h.key) == (k.0, &k.1))) {
                    s.sel = Some(i);
                }
                render(s);
            });
        }
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => close(),
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let todo = with(|s| {
                let n = s.hits.len();
                match vk {
                    _ if vk == VK_DOWN.0 && n > 0 => s.sel = Some(s.sel.map_or(0, |i| (i + 1) % n)),
                    _ if vk == VK_UP.0 && n > 0 => s.sel = Some(s.sel.map_or(n - 1, |i| (i + n - 1) % n)),
                    _ if vk == VK_RETURN.0 => return s.sel.and_then(|i| s.hits.get(i)).cloned().map(|h| Some((h, s.text.clone(), s.snap.dnd))),
                    // Esc clears what was typed first, closes on a second press.
                    _ if vk == VK_ESCAPE.0 && !s.text.is_empty() => {
                        s.text.clear();
                        typed(s);
                        return None;
                    }
                    _ if vk == VK_ESCAPE.0 => return Some(None),
                    _ => return None,
                }
                render(s);
                None
            })
            .flatten();
            match todo {
                Some(Some((hit, text, dnd))) => run(hit, &text, dnd),
                Some(None) => close(),
                None => {}
            }
        }
        WM_CHAR => {
            with(|s| {
                let Some(c) = search::utf16_char(&mut s.high, wparam.0 as u32) else { return };
                match c {
                    '\u{8}' => {
                        s.text.pop();
                    }
                    // Ctrl+Backspace.
                    '\u{7f}' => search::drop_word(&mut s.text),
                    // Ctrl+V.
                    '\u{16}' => {
                        let pasted = clipboard_text(HWND::default()).unwrap_or_default();
                        s.text.push_str(&search::one_line(&pasted));
                    }
                    c if !c.is_control() => s.text.push(c),
                    _ => return,
                }
                s.text = s.text.chars().take(TEXT_MAX).collect();
                typed(s);
            });
        }
        WM_MOUSEMOVE => {
            with(|s| {
                if std::mem::replace(&mut s.mouse, Some(lparam.0)).is_none_or(|m| m == lparam.0) {
                    return;
                }
                if let Some(i) = row_at(s, lparam).filter(|&i| Some(i) != s.sel) {
                    s.sel = Some(i);
                    render(s);
                }
            });
        }
        WM_LBUTTONUP => {
            let picked = with(|s| row_at(s, lparam).map(|i| (s.hits[i].clone(), s.text.clone(), s.snap.dnd))).flatten();
            match picked {
                Some((hit, text, dnd)) => run(hit, &text, dnd),
                None => {
                    // A click in the shadow is a click outside.
                    let outside = with(|s| {
                        let (x, y) = ((lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32);
                        let r = panel_rect(s);
                        !panel_point((x, y), s.scale, (r.2 - r.0, r.3 - r.1)).1
                    });
                    if outside == Some(true) {
                        close();
                    }
                }
            }
        }
        // SAFETY: default handling with the arguments we were given.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

fn create(snap: Snapshot) -> windows::core::Result<HWND> {
    let canvas = Canvas::new()?;
    // SAFETY: class registration (fails harmlessly after the first) and window creation on this thread.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(PCWSTR::null())?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("KipShellSearch"),
            hCursor: crate::scene::arrow_cursor(),
            ..Default::default()
        });
        CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("KipShellSearch"), w!("Cari"), WS_POPUP, 0, 0, 1, 1, HWND::default(), None, instance, None)?
    };
    let (scale, _, screen) = crate::bar_window::metrics();
    let now = Instant::now();
    let mut s = Search {
        hwnd,
        canvas,
        scale,
        screen: (screen.left as f32, screen.top as f32, screen.right as f32, screen.bottom as f32),
        opened: now,
        typed: now,
        text: String::new(),
        hits: Vec::new(),
        sel: None,
        high: None,
        fg: HWND::default(),
        snap,
        mouse: None,
        icons: crate::icons::Icons::default(),
    };
    refresh(&mut s);
    // The glass behind it, taken before it shows.
    crate::glass::capture(screen, &[]);
    render(&mut s);
    SEARCH.with(|c| *c.borrow_mut() = Some(s));
    Ok(hwnd)
}

/// The shortcut shown in the empty field. Called on the bar's thread, the one that opens the search.
pub fn set_hotkey(label: &'static str) {
    HOTKEY.with(|h| h.set(label));
}

/// The shortcut that registered, "" for none (Settings' Pintasan page, same thread).
pub fn hotkey() -> &'static str {
    HOTKEY.with(|h| h.get())
}

/// The shortcut: opens the search with `snap`'s to-dos and notes, or closes it when open.
pub fn toggle(snap: Snapshot) {
    if is_open() {
        close();
        return;
    }
    let Ok(hwnd) = create(snap) else { return };
    refresh_apps(hwnd);
    // SAFETY: timers on our own window, then shows it and gives it the keyboard.
    unsafe {
        SetTimer(hwnd, FRAME, 16, None);
        SetTimer(hwnd, BLINK, island_core::motion::BLINK_MS, None);
        let _ = ShowWindow(hwnd, SW_SHOWNA);
        let _ = SetForegroundWindow(hwnd);
    }
    // SAFETY: reads the foreground window; no arguments.
    let fg = unsafe { GetForegroundWindow() };
    with(|s| s.fg = fg);
}

pub fn is_open() -> bool {
    SEARCH.with(|s| s.try_borrow().map_or(true, |s| s.is_some()))
}

/// Types `text` into the open search, for previews.
pub fn type_text(text: &str) {
    with(|s| {
        s.text = text.to_owned();
        typed(s);
    });
}

/// Before exit (see `tray_overflow::destroy`).
pub fn destroy() {
    close();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(kind: Kind, key: &str) -> Hit {
        Hit { kind, label: key.into(), detail: String::new(), key: key.into() }
    }

    /// Reads the real Apps folder (read-only): Windows 11 always has a few Store apps.
    #[test]
    fn packaged_apps_have_names_and_apps_folder_targets() {
        // SAFETY: COM for this test thread, as the worker has it.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let mut out = Vec::new();
        packaged_apps(&mut out);
        eprintln!("{} packaged apps", out.len());
        assert!(!out.is_empty());
        assert!(out.iter().all(|(name, key)| !name.is_empty() && key.starts_with("shell:AppsFolder") && key.contains('!')));
    }

    #[test]
    fn sections_get_one_header_and_the_add_row_none() {
        let hits = [hit(Kind::Action, search::ADD), hit(Kind::App, "a"), hit(Kind::App, "b"), hit(Kind::Action, search::LOCK)];
        let l = lines(&hits);
        let headers = l.iter().filter(|(x, ..)| matches!(x, Line::Header(_))).count();
        assert_eq!(headers, 2);
        assert!(matches!(l[0].0, Line::Row(0)));
        assert_eq!(height(&hits), FIELD + 6.0 + 2.0 * HEADER + 4.0 * ROW + BOTTOM);
        assert_eq!(height(&[]), FIELD + 6.0 + EMPTY + BOTTOM);
    }
}
