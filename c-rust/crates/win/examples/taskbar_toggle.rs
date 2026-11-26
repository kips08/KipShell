//! Manual check: hides the taskbar for 5 seconds, then restores it.
use island_core::{paths, TaskbarState};
use island_win::taskbar;

fn main() {
    let state_file = TaskbarState::file(&paths::data_dir());
    taskbar::recover_if_needed(&state_file);
    println!("hiding for 5 s...");
    taskbar::hide(&state_file).expect("hide");
    std::thread::sleep(std::time::Duration::from_secs(5));
    taskbar::restore(&state_file).expect("restore");
    println!("restored: {:?}", TaskbarState::load(&state_file));
}
