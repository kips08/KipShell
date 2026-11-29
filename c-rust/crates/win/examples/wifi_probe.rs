//! Lists the Wi-Fi networks the slow worker reports (merged), and the battery time. Never connects.
//! `cargo run -p island-win --example wifi_probe`

use island_win::system::{Command, Config, System};
use std::time::Duration;
use windows::Win32::Foundation::HWND;

fn main() {
    let sys = System::start(HWND::default(), 0, Config { weather: false, city: None, lyrics: false }, Default::default());
    sys.send(Command::WifiList(true));
    for _ in 0..3 {
        std::thread::sleep(Duration::from_secs(4));
        let s = sys.latest();
        println!("battery {:?}, secs left {:?}", s.battery, s.battery_secs);
        match &s.networks {
            None => println!("not listed yet"),
            Some(Err(e)) => println!("list error: {e:?}"),
            Some(Ok(list)) => {
                for n in list {
                    println!("{:>3}% {:<32} {:?}{} profile={:?} connected={}", n.signal, n.ssid, n.security, if n.sae { " (WPA3)" } else { "" }, n.profile, n.connected);
                }
            }
        }
        println!("---");
    }
    sys.send(Command::WifiList(false));
    sys.stop();
}
