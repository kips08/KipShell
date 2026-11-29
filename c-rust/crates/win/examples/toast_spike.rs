//! Throwaway spike (stage 4, task 1): a "KipShell" toast with two buttons; prints what was clicked
//! to toast_spike.log next to the exe. Deleted once reminders use `toast` for real.

use std::io::Write;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

fn log(s: &str) {
    let path = std::env::current_exe().unwrap().with_file_name("toast_spike.log");
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
    let _ = writeln!(f, "{s}");
}

fn main() {
    if let Some(arg) = std::env::args().nth(1) {
        log(&format!("proto: {arg}"));
        return;
    }
    // SAFETY: COM for this thread, for the shortcut.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    log(&format!("shortcut: {:?}", island_win::toast::ensure_shortcut()));
    let xml = r#"<toast launch="kipshellspike:open/spike" activationType="protocol"><visual><binding template="ToastGeneric"><text>Spike KipShell</text><text>14.00 · tes pengingat</text></binding></visual><actions><action content="Selesai" activationType="protocol" arguments="kipshellspike:done/spike"/><action content="Tunda 10 menit" activationType="protocol" arguments="kipshellspike:snooze/spike"/></actions></toast>"#;
    log(&format!("show: {:?}", island_win::toast::show(xml, |a| log(&format!("activated: {a}")))));
    std::thread::sleep(std::time::Duration::from_secs(60));
    log("end");
}
