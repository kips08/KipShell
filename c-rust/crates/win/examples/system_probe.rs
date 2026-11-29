//! Prints what the system workers read, to compare with Windows' own UI.
//! `cargo run -p island-win --example system_probe [city]`

use island_win::system::{Command, Config, System};
use std::time::Duration;
use windows::Win32::Foundation::HWND;

fn main() {
    let city = std::env::args().nth(1);
    let sys = System::start(HWND::default(), 0, Config { weather: true, city, lyrics: true }, Default::default());
    sys.send(Command::PanelOpen(true));
    for _ in 0..7 {
        std::thread::sleep(Duration::from_secs(3));
        println!("{:#?}", sys.latest());
    }
    sys.stop();
}
