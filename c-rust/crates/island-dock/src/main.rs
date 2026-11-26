#![windows_subsystem = "windows"]

use island_core::{paths, TaskbarState};
use island_win::{bar_window, single_instance, taskbar};

const PANIC_EXIT_CODE: i32 = 101;

fn main() {
    let Some(_instance) = single_instance::acquire("Local\\IslandDock.Island") else {
        return; // another copy is running: leave the taskbar alone
    };
    let state_file = TaskbarState::file(&paths::data_dir());
    let code = std::panic::catch_unwind(|| run(&state_file)).unwrap_or(PANIC_EXIT_CODE);
    let _ = taskbar::restore(&state_file);
    std::process::exit(code);
}

fn run(state_file: &std::path::Path) -> i32 {
    taskbar::recover_if_needed(state_file);
    let _ = taskbar::hide(state_file);
    let rehide = state_file.to_path_buf();
    let end = state_file.to_path_buf();
    bar_window::run(
        move || {
            if taskbar::is_any_visible() {
                let _ = taskbar::hide(&rehide);
            }
        },
        move || {
            let _ = taskbar::restore(&end);
        },
    )
}
