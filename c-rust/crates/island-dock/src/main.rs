#![windows_subsystem = "windows"]

use island_core::{paths, TaskbarState};
use island_win::{bar_window, single_instance, taskbar};

fn main() {
    let Some(_instance) = single_instance::acquire("Local\\IslandDock.Island") else {
        return; // another copy is running: leave everything alone
    };
    let state_file = TaskbarState::file(&paths::data_dir());
    // Stage 1A leaves the taskbar alone; this only undoes a hide an older build left behind.
    taskbar::recover_if_needed(&state_file);
    let end = state_file.clone();
    let code = std::panic::catch_unwind(|| bar_window::run(move || taskbar::recover_if_needed(&end)))
        .unwrap_or(bar_window::PANIC_EXIT_CODE);
    taskbar::recover_if_needed(&state_file);
    std::process::exit(code);
}
