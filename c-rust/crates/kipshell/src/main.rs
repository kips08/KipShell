#![windows_subsystem = "windows"]

use island_core::{log, paths, TaskbarState};
use island_win::{bar_window, single_instance, taskbar};

fn main() {
    // A toast click (Windows starts us with the `kipshell:` link): hand it to the running copy and
    // leave, without the instance mutex or the taskbar.
    if let Some(link) = std::env::args().nth(1).filter(|a| a.get(..9).is_some_and(|s| s.eq_ignore_ascii_case("kipshell:"))) {
        if island_core::todo::parse_link(&link).is_some() {
            bar_window::forward_link(&link);
        }
        return;
    }
    let Some(_instance) = single_instance::acquire("Local\\KipShell.Shell") else {
        return; // another copy is running: leave everything alone
    };
    // An Island Dock build (the old name) still running would fight us over the taskbar.
    let Some(_old) = single_instance::acquire("Local\\IslandDock.Island") else {
        return;
    };
    // Our own panic message and place only (see `log::panic_text`), never the values involved.
    std::panic::set_hook(Box::new(|info| {
        let p = info.payload();
        let msg = p.downcast_ref::<&str>().copied().or_else(|| p.downcast_ref::<String>().map(String::as_str)).unwrap_or("");
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("?").to_owned();
        log::write(&format!("panic in {thread} at {at}: {}", log::panic_text(msg)));
    }));
    log::write("started");
    let state_file = TaskbarState::file(&paths::data_dir());
    // Undo a hide a crash left behind, so the saved auto-hide setting is the user's own.
    taskbar::recover_if_needed(&state_file);
    let end = state_file.clone();
    let hide = Some(state_file.clone());
    let code = std::panic::catch_unwind(|| bar_window::run(hide, move || taskbar::recover_if_needed(&end)))
        .unwrap_or(bar_window::PANIC_EXIT_CODE);
    taskbar::recover_if_needed(&state_file);
    std::process::exit(code);
}
