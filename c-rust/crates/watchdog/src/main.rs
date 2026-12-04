#![windows_subsystem = "windows"]

//! Starts kipshell.exe and keeps it alive: restarts it after a crash or a
//! hang, and always gives the taskbar back first.

use island_core::restart_policy::{
    Decision, ExitKind, HangClock, RestartPolicy, CRASH_WINDOW, MAX_CRASHES, PING_INTERVAL,
};
use island_core::{paths, TaskbarState};
use island_win::{bar_window, ping, single_instance, taskbar};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Instant;

const PING_TIMEOUT_MS: u32 = 2000;

fn main() {
    let Some(_instance) = single_instance::acquire("Local\\KipShell.Watchdog") else {
        return;
    };
    let Some(_old) = single_instance::acquire("Local\\IslandDock.Watchdog") else {
        return; // the old-named watchdog still runs
    };
    let dir = paths::data_dir();
    let state_file = TaskbarState::file(&dir);
    let log = Log(dir.join("logs").join("watchdog.log"));
    // Restarted while an island still runs: its hide is live, not a crash leftover.
    // Wait for it instead of showing the taskbar under it, then supervise as usual.
    if ping::window_responds(bar_window::CLASS_NAME, PING_TIMEOUT_MS) {
        log.write("island already running; waiting for it to stop");
        while ping::window_responds(bar_window::CLASS_NAME, PING_TIMEOUT_MS) {
            std::thread::sleep(PING_INTERVAL);
        }
    }
    taskbar::recover_if_needed(&state_file);

    let exe = island_exe();
    let mut policy = RestartPolicy::new(MAX_CRASHES, CRASH_WINDOW);
    // Since this watchdog started: how many times it started the island again, and why last.
    let (mut restarts, mut last) = (0u32, None::<ExitKind>);
    loop {
        let mut child = match Command::new(&exe).spawn() {
            Ok(child) => child,
            Err(e) => {
                log.write(&format!("cannot start {}: {e}", exe.display()));
                ping::message_box("KipShell", &format!("KipShell tidak bisa dijalankan:\n{e}"));
                return;
            }
        };
        match last {
            None => log.write(&format!("started island pid {}", child.id())),
            Some(kind) => log.write(&format!("started island pid {} (restart {restarts}, last stop {kind:?})", child.id())),
        }
        let kind = watch(&mut child, &log);
        // Only undoes a hide the island made; never touches a taskbar it left alone.
        taskbar::recover_if_needed(&state_file);
        let decision = policy.on_exit(Instant::now(), kind);
        (restarts, last) = (restarts + 1, Some(kind));
        log.write(&format!("island stopped: {kind:?} -> {decision:?}"));
        match decision {
            // Logoff kills the island after WM_ENDSESSION; a new one would hide the
            // taskbar again and never get WM_ENDSESSION itself.
            Decision::Restart if ping::session_ending() => {
                log.write("session ending; not restarting");
                return;
            }
            Decision::Restart => continue,
            Decision::Stop => return,
            // The taskbar is back meanwhile; no message box, it would wait for a click.
            Decision::CoolDown(wait) => {
                std::thread::sleep(wait);
                if ping::session_ending() || ping::window_responds(bar_window::CLASS_NAME, PING_TIMEOUT_MS) {
                    log.write("not retrying after cool-down: session ending or island already running");
                    return;
                }
                continue;
            }
            Decision::GiveUp => {
                ping::message_box(
                    "KipShell",
                    "KipShell berhenti karena crash berulang. Taskbar Windows dikembalikan.",
                );
                return;
            }
        }
    }
}

fn island_exe() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default()
        .join("kipshell.exe")
}

/// Waits until the island exits, or kills it after `HANG_TIMEOUT` without an answer
/// (`STARTUP_GRACE` before its first one; time asleep does not count).
fn watch(child: &mut Child, log: &Log) -> ExitKind {
    let mut clock = HangClock::starting(Instant::now());
    loop {
        std::thread::sleep(PING_INTERVAL);
        if let Ok(Some(status)) = child.try_wait() {
            return if status.success() { ExitKind::Clean } else { ExitKind::Crash };
        }
        let answered = ping::window_responds(bar_window::CLASS_NAME, PING_TIMEOUT_MS);
        let now = Instant::now();
        if clock.resumed(now) {
            log.write("resume detected");
        }
        if answered {
            clock.answered(now);
        } else if clock.missed(now) {
            let _ = child.kill();
            let _ = child.wait();
            return ExitKind::Hang;
        }
    }
}

struct Log(PathBuf);

impl Log {
    fn write(&self, line: &str) {
        island_core::log::append(&self.0, line, island_core::log::MAX_BYTES);
    }
}
