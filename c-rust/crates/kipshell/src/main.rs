#![windows_subsystem = "windows"]

use island_core::{paths, TaskbarState};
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
