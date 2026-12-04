//! What the top bar should look like, decided from what is on screen. No Win32 here.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// The mod's "Black" theme, used when a maximized window's color can't be read.
pub const FALLBACK_FILL: Rgb = Rgb(0, 0, 0);
const WHITE: Rgb = Rgb(255, 255, 255);
const DARK_TEXT: Rgb = Rgb(5, 5, 8);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Scene {
    /// None: no maximized window. Some(color): one is, with its color when readable.
    pub maximized: Option<Option<Rgb>>,
    pub fullscreen: bool,
    pub cursor_at_top: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fill {
    Clear,
    Solid(Rgb),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Look {
    pub shown: bool,
    /// Keep a strip of the work area so maximized windows start below the bar.
    pub reserve: bool,
    pub fill: Fill,
}

/// `hide_when_maximized` is the setting `bar.hideWhenMaximized` (off by default: a bar that
/// appears over a maximized window on hover covers its caption buttons).
pub fn look(scene: &Scene, hide_when_maximized: bool) -> Look {
    let hidden = Look { shown: false, reserve: false, fill: Fill::Clear };
    if scene.fullscreen {
        return hidden;
    }
    match scene.maximized {
        None => Look { shown: true, reserve: true, fill: Fill::Clear },
        Some(color) if !hide_when_maximized => {
            Look { shown: true, reserve: true, fill: Fill::Solid(color.unwrap_or(FALLBACK_FILL)) }
        }
        // Floats over the window on hover: reserving would resize it on every reveal.
        Some(color) if scene.cursor_at_top => {
            Look { shown: true, reserve: false, fill: Fill::Solid(color.unwrap_or(FALLBACK_FILL)) }
        }
        Some(_) => hidden,
    }
}

/// The window in front (left, top, right, bottom) covers `monitor` as a fullscreen app does.
/// A maximized window overhangs the monitor by its hidden border, so it only counts when it sits
/// exactly on the monitor: browsers keep the maximized flag when a video goes fullscreen.
pub fn is_fullscreen_window(window: [i32; 4], monitor: [i32; 4], zoomed: bool) -> bool {
    let covers = window[0] <= monitor[0] && window[1] <= monitor[1] && window[2] >= monitor[2] && window[3] >= monitor[3];
    covers && (!zoomed || window == monitor)
}

/// SHQueryUserNotificationState says a fullscreen app is up: a D3D exclusive-fullscreen game or
/// presentation mode. Not QUNS_BUSY: it sticks on while Explorer's desktop is half started, and the
/// window geometry already catches borderless fullscreen (video, players).
pub fn notification_state_is_fullscreen(state: i32) -> bool {
    matches!(state, 3 | 4)
}

/// Shell processes whose overlays (Task View, Alt+Tab, Start, search, snipping) cover the
/// monitor briefly; they must not count as a fullscreen app, or maximized windows jump.
pub fn is_shell_overlay(exe_file_name: &str) -> bool {
    const SHELL: [&str; 7] = [
        "explorer.exe",
        "shellexperiencehost.exe",
        "searchhost.exe",
        "startmenuexperiencehost.exe",
        "screenclippinghost.exe",
        "snippingtool.exe",
        "lockapp.exe",
    ];
    SHELL.contains(&exe_file_name.to_ascii_lowercase().as_str())
}

/// A shell window in front, which the bar names itself instead of by its exe's description.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShellApp {
    Desktop,
    /// Start and its search ("Search Host" otherwise).
    Start,
    /// A passing shell surface (notification center, quick settings, the hidden taskbar):
    /// the bar keeps the app the user was in.
    Keep,
}

/// None for an ordinary app window (File Explorer windows included).
pub fn shell_app(exe_file_name: &str, class: &str) -> Option<ShellApp> {
    match class {
        "Progman" | "WorkerW" => return Some(ShellApp::Desktop),
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" => return Some(ShellApp::Keep),
        _ => {}
    }
    match exe_file_name.to_ascii_lowercase().as_str() {
        "searchhost.exe" | "startmenuexperiencehost.exe" => Some(ShellApp::Start),
        "shellexperiencehost.exe" | "shellhost.exe" => Some(ShellApp::Keep),
        _ => None,
    }
}

/// 0..1, the mod's weights (L2768).
pub fn luminance(c: Rgb) -> f32 {
    (0.299 * c.0 as f32 + 0.587 * c.1 as f32 + 0.114 * c.2 as f32) / 255.0
}

pub fn text_color(fill: Fill) -> Rgb {
    match fill {
        Fill::Solid(c) if luminance(c) > 0.6 => DARK_TEXT,
        _ => WHITE,
    }
}

/// "Name · Title", without the " - Name" that most apps append to their titles.
pub fn app_label(name: &str, title: &str) -> String {
    let mut title = title.trim();
    for dash in [" - ", " — ", " – "] {
        if let Some(rest) = title.strip_suffix(name).and_then(|t| t.strip_suffix(dash)) {
            title = rest.trim();
            break;
        }
    }
    if title.is_empty() || title == name {
        name.to_string()
    } else {
        format!("{name} · {title}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLUE: Rgb = Rgb(32, 96, 200);

    #[test]
    fn nothing_maximized_is_clear_and_reserved() {
        let l = look(&Scene::default(), true);
        assert_eq!(l, Look { shown: true, reserve: true, fill: Fill::Clear });
    }

    #[test]
    fn maximized_hides_and_releases_the_strip() {
        let l = look(&Scene { maximized: Some(Some(BLUE)), ..Scene::default() }, true);
        assert!(!l.shown);
        assert!(!l.reserve);
    }

    #[test]
    fn cursor_at_top_over_maximized_shows_its_color_without_reserving() {
        let l = look(&Scene { maximized: Some(Some(BLUE)), cursor_at_top: true, ..Scene::default() }, true);
        assert_eq!(l, Look { shown: true, reserve: false, fill: Fill::Solid(BLUE) });
    }

    #[test]
    fn maximized_without_color_uses_fallback() {
        let l = look(&Scene { maximized: Some(None), cursor_at_top: true, ..Scene::default() }, true);
        assert_eq!(l.fill, Fill::Solid(FALLBACK_FILL));
    }

    #[test]
    fn maximized_keeps_the_bar_in_its_color_when_hiding_is_off() {
        // Default: the bar stays, reserved, so it never covers the window's caption buttons.
        let l = look(&Scene { maximized: Some(Some(BLUE)), ..Scene::default() }, false);
        assert_eq!(l, Look { shown: true, reserve: true, fill: Fill::Solid(BLUE) });
    }

    #[test]
    fn a_maximized_browser_gone_fullscreen_counts_but_a_maximized_window_does_not() {
        let monitor = [0, 0, 1920, 1080];
        // Chrome/Edge keep WS_MAXIMIZE when a video goes fullscreen: exactly the monitor.
        assert!(is_fullscreen_window([0, 0, 1920, 1080], monitor, true));
        // A plain maximized window overhangs every edge by its hidden border.
        assert!(!is_fullscreen_window([-8, -8, 1928, 1088], monitor, true));
        // Maximized under the bar's reserved strip: does not even cover the monitor.
        assert!(!is_fullscreen_window([-8, 27, 1928, 1088], monitor, true));
        // A borderless game or player window covering the monitor.
        assert!(is_fullscreen_window([-8, -8, 1928, 1088], monitor, false));
        assert!(!is_fullscreen_window([100, 100, 800, 600], monitor, false));
    }

    #[test]
    fn only_d3d_and_presentation_mode_count_as_fullscreen_from_the_notification_state() {
        // QUNS_NOT_PRESENT 1, BUSY 2, RUNNING_D3D_FULL_SCREEN 3, PRESENTATION_MODE 4, ACCEPTS 5, QUIET 6, APP 7.
        // BUSY stays on while Explorer's desktop is half started, which hid the dock for good.
        let counts: Vec<i32> = (1..=7).filter(|&s| notification_state_is_fullscreen(s)).collect();
        assert_eq!(counts, [3, 4]);
    }

    #[test]
    fn fullscreen_hides_even_when_hiding_is_off() {
        let l = look(&Scene { fullscreen: true, maximized: Some(None), ..Scene::default() }, false);
        assert!(!l.shown);
    }

    #[test]
    fn shell_overlays_are_not_fullscreen_apps() {
        // Task View, Alt+Tab, Start, search and the snip overlay cover the monitor for a moment.
        for exe in ["explorer.exe", "EXPLORER.EXE", "ShellExperienceHost.exe", "SearchHost.exe", "StartMenuExperienceHost.exe", "ScreenClippingHost.exe"] {
            assert!(is_shell_overlay(exe), "{exe}");
        }
        assert!(!is_shell_overlay("chrome.exe"));
    }

    #[test]
    fn the_lock_screen_left_in_front_is_not_a_fullscreen_app() {
        // After unlock LockApp can stay the foreground window, cloaked and monitor-sized.
        assert!(is_shell_overlay("LockApp.exe"));
    }

    #[test]
    fn fullscreen_hides_even_with_cursor_at_top() {
        let l = look(&Scene { fullscreen: true, cursor_at_top: true, ..Scene::default() }, true);
        assert!(!l.shown);
        assert!(!l.reserve);
    }

    #[test]
    fn text_is_dark_on_light_fill_and_white_otherwise() {
        assert_eq!(text_color(Fill::Solid(Rgb(240, 240, 240))), Rgb(5, 5, 8));
        assert_eq!(text_color(Fill::Clear), Rgb(255, 255, 255));
        assert_eq!(text_color(Fill::Solid(Rgb(30, 30, 30))), Rgb(255, 255, 255));
    }

    #[test]
    fn app_label_strips_the_app_suffix() {
        assert_eq!(app_label("Google Chrome", "YouTube - Google Chrome"), "Google Chrome · YouTube");
        assert_eq!(app_label("Notepad", "a.txt — Notepad"), "Notepad · a.txt");
    }

    #[test]
    fn app_label_drops_a_title_equal_to_the_name() {
        assert_eq!(app_label("Notepad", "Notepad"), "Notepad");
        assert_eq!(app_label("Notepad", ""), "Notepad");
    }

    #[test]
    fn shell_windows_get_a_proper_name_or_keep_the_previous_app() {
        assert_eq!(shell_app("SearchHost.exe", "Windows.UI.Core.CoreWindow"), Some(ShellApp::Start));
        assert_eq!(shell_app("StartMenuExperienceHost.exe", "Windows.UI.Core.CoreWindow"), Some(ShellApp::Start));
        assert_eq!(shell_app("ShellExperienceHost.exe", "Windows.UI.Core.CoreWindow"), Some(ShellApp::Keep));
        assert_eq!(shell_app("ShellHost.exe", "ControlCenterWindow"), Some(ShellApp::Keep));
        assert_eq!(shell_app("explorer.exe", "Progman"), Some(ShellApp::Desktop));
        assert_eq!(shell_app("explorer.exe", "WorkerW"), Some(ShellApp::Desktop));
        assert_eq!(shell_app("explorer.exe", "Shell_TrayWnd"), Some(ShellApp::Keep));
        assert_eq!(shell_app("explorer.exe", "Shell_SecondaryTrayWnd"), Some(ShellApp::Keep));
        // File Explorer windows are an app like any other.
        assert_eq!(shell_app("explorer.exe", "CabinetWClass"), None);
        assert_eq!(shell_app("chrome.exe", "Chrome_WidgetWin_1"), None);
    }
}
