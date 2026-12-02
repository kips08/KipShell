//! Opens a path the way the dock does (apps::open_path), to check what show command the app receives.
fn main() {
    let path = std::env::args().nth(1).expect("usage: launch_probe <path>");
    island_win::apps::open_path(&path);
}
