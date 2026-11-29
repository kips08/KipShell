//! Prints what the media and lyrics workers report while something plays.
//! `cargo run -p island-win --example media_probe [seconds] [commands]`; with `commands` it seeks
//! to 100 s after 4 s and toggles play/pause after 8 s.

use island_win::system::{Command, Config, LyricsState, System};
use std::time::Duration;
use windows::Win32::Foundation::HWND;

fn main() {
    let secs: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(20);
    let sys = System::start(HWND::default(), 0, Config { weather: false, city: None, lyrics: true }, Default::default());
    let commands = std::env::args().nth(2).is_some();
    for i in 0..secs {
        std::thread::sleep(Duration::from_secs(1));
        match (commands, i) {
            (true, 4) => sys.send(Command::MediaSeek(100.0)),
            (true, 8) => sys.send(Command::MediaToggle),
            _ => {}
        }
        let s = sys.latest();
        match &s.media {
            None => println!("no media"),
            Some(m) => {
                let lyrics = match &s.lyrics {
                    (k, LyricsState::Found(f)) if *k == m.key => format!("found {} lines, synced={}", f.lines.len(), f.synced),
                    (k, st) if *k == m.key => format!("{st:?}"),
                    _ => "(not yet)".into(),
                };
                println!(
                    "{} | {} - {} | playing={} {:.1}/{:.1}s | prev={} toggle={} next={} seek={} video={} | cover={} | lyrics: {}",
                    m.app, m.title, m.artist, m.playing, m.position, m.duration, m.can_prev, m.can_toggle, m.can_next, m.can_seek, m.video,
                    m.cover.as_ref().map_or(0, |c| c.len()), lyrics
                );
            }
        }
    }
    sys.stop();
}
