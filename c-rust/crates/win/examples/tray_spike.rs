//! Spike: hosts the tray without injection and prints the icons it learns about.
//! Commands on stdin: `l` list, `c <n>` left-click icon n, `r <n>` right-click icon n.

use island_core::tray_protocol::TrayIconData;
use island_win::tray_host;
use std::io::BufRead;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Printed, and appended to the file named by TRAY_SPIKE_LOG when set (for scripted checks).
fn say(text: &str) {
    println!("{text}");
    if let Some(path) = std::env::var_os("TRAY_SPIKE_LOG") {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            use std::io::Write;
            let _ = writeln!(f, "{text}");
        }
    }
}

fn print(icons: &[TrayIconData], since: Instant) {
    say(&format!("--- {} icons at {:.1} s", icons.len(), since.elapsed().as_secs_f32()));
    for (i, icon) in icons.iter().enumerate() {
        say(&format!(
            "{i:>2}  hwnd={:#x} uid={} v{} msg={:#x} tip={:?}",
            icon.hwnd, icon.uid, icon.version, icon.callback_message, icon.tip
        ));
    }
}

fn main() {
    let started = Instant::now();
    let snapshot: Arc<Mutex<Vec<TrayIconData>>> = Arc::default();
    let shared = snapshot.clone();
    let _host = tray_host::start(move |store| {
        *shared.lock().unwrap() = store.icons().to_vec();
        print(store.icons(), started);
    })
    .expect("tray host");

    let commands = snapshot.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let mut parts = line.split_whitespace();
            let icons = commands.lock().unwrap().clone();
            match (parts.next(), parts.next().and_then(|n| n.parse::<usize>().ok())) {
                (Some("l"), _) => print(&icons, started),
                (Some(cmd @ ("c" | "r")), Some(n)) if n < icons.len() => {
                    tray_host::send_click(&icons[n], cmd == "r");
                    say(&format!("sent {} click to {:?}", if cmd == "r" { "right" } else { "left" }, icons[n].tip));
                }
                _ => say("commands: l | c <n> | r <n>"),
            }
        }
    });
    tray_host::message_loop();
}
