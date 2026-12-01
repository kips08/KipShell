//! `system-store`: owns `data.db`, applies the UI's edits, publishes the whole `Board` and fires
//! reminder toasts. Each reminder is marked fired in the database before its toast is shown, so a
//! crash never repeats one. Nothing here logs note or to-do text.

use super::Shared;
use crate::store::{Opened, Store};
use crate::{clock, toast};
use island_core::restart_policy;
use island_core::todo::{self, Board, Edit};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// One store thread at a time: a settings change starts new workers while the old one finishes.
static TURN: Mutex<()> = Mutex::new(());

const BACKUP_EVERY: Duration = Duration::from_secs(3600);
/// Longest sleep, so a clock change or a resume from sleep is noticed soon.
const MAX_WAIT_SECS: i64 = 30;
const SNOOZE_SECS: i64 = 600;

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// A toast's "Tunda 10 menit": the reminder goes off again in 10 minutes.
pub fn snooze(reminder: String) -> Edit {
    Edit::Snooze { reminder, until: now() + SNOOZE_SECS }
}

/// Reloads the board and publishes it; on a read error the last board stays.
fn publish(shared: &Shared, store: &Store, board: &mut Arc<Board>) {
    if let Ok(b) = store.load() {
        *board = Arc::new(b);
        let b = board.clone();
        shared.update(|s| s.board = Some(b));
    }
}

fn remind(board: &Board, reminder: &str, now: i64, sound: bool) {
    let Some(r) = board.reminders.iter().find(|r| r.id == reminder) else { return };
    let Some(t) = board.tasks.iter().find(|t| t.id == r.task) else { return };
    let Some(due) = t.due else { return };
    let line = todo::remind_line(due, todo::remind_at(due, r), now, clock::local_offset());
    let _ = toast::remind(&t.id, &r.id, &t.title, &line, sound);
}

/// At exit, after the workers were told to stop: waits (at most `limit`) until the store thread
/// has applied the edits still queued (the window's last save) and let go of the database.
pub fn wait_for_store(limit: Duration) {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        // A poisoned TURN (the store thread panicked) is free too.
        if !matches!(TURN.try_lock(), Err(std::sync::TryLockError::WouldBlock)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Opens `data.db`, trying again after `backoff(n)` while it fails (locked by an antivirus or a
/// sync app at login); `failed(n)` hears each failure, n counting from 1. None once `stopped`.
fn open_retrying(dir: &Path, stopped: impl Fn() -> bool, backoff: impl Fn(u32) -> Duration, mut failed: impl FnMut(u32)) -> Option<(Store, Opened)> {
    let mut n = 0;
    loop {
        if let Ok(s) = Store::open(dir, now()) {
            return Some(s);
        }
        n += 1;
        failed(n);
        let end = Instant::now() + backoff(n - 1);
        // In slices, so a stop is not held up by a long wait.
        while !stopped() && Instant::now() < end {
            std::thread::sleep(end.saturating_duration_since(Instant::now()).min(Duration::from_millis(250)));
        }
        if stopped() {
            return None;
        }
    }
}

pub(super) fn run(shared: &Shared, rx: &Receiver<Edit>, dir: &Path) {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    // Edits stay queued in `rx` meanwhile and are applied once it opens.
    let Some((mut store, opened)) = open_retrying(dir, || shared.stopped(), restart_policy::open_backoff, |n| {
        shared.update(|s| s.store_error = true);
        // Once per process: a settings change restarts this thread and n with it.
        static TOASTED: AtomicBool = AtomicBool::new(false);
        if n == 3 && !TOASTED.swap(true, Ordering::Relaxed) {
            let _ = toast::notice("Notes & To-do belum bisa dibuka", "KipShell akan terus mencoba. Tutup aplikasi yang mungkin mengunci data.db.");
        }
    }) else {
        return;
    };
    shared.update(|s| s.store_error = false);
    if opened == Opened::Recovered {
        let _ = toast::notice("Data Notes & To-do dipulihkan", "File yang rusak disimpan sebagai salinan, isinya diambil kembali.");
    }
    let _ = store.purge(now());
    let mut board = Arc::new(Board::default());
    publish(shared, &store, &mut board);
    // Today's daily copy at once, so even a short session leaves something to recover from.
    store.backup(now(), false);
    let (mut changed, mut next_backup) = (false, Instant::now() + BACKUP_EVERY);
    while !shared.stopped() {
        let t = now();
        let due = todo::due_reminders(&board, t);
        if !due.fire.is_empty() || !due.missed.is_empty() {
            for id in due.missed {
                changed |= store.apply(&Edit::ReminderFired { id }, t).is_ok();
            }
            // Read per batch, so turning the sound off applies to the next reminder.
            let sound = island_core::settings::Settings::load(&island_core::settings::Settings::file(dir)).todo_sound;
            for id in due.fire {
                // Fired first: without that mark no toast, so it can never show twice.
                if store.apply(&Edit::ReminderFired { id: id.clone() }, t).is_ok() {
                    changed = true;
                    remind(&board, &id, t, sound);
                }
            }
            publish(shared, &store, &mut board);
        }
        if Instant::now() >= next_backup {
            store.backup(t, changed);
            (changed, next_backup) = (false, Instant::now() + BACKUP_EVERY);
        }
        let wake = todo::next_wake(&board, t).map_or(MAX_WAIT_SECS, |w| (w - t).clamp(1, MAX_WAIT_SECS));
        let wait = Duration::from_secs(wake as u64).min(next_backup.saturating_duration_since(Instant::now()));
        match rx.recv_timeout(wait) {
            Ok(first) => {
                for e in std::iter::once(first).chain(rx.try_iter()) {
                    changed |= store.apply(&e, now()).is_ok();
                }
                publish(shared, &store, &mut board);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    // Edits queued when the stop came (the window's last save at exit) are still applied.
    for e in rx.try_iter() {
        changed |= store.apply(&e, now()).is_ok();
    }
    // Edits since the last hourly copy are kept on the way out (exit or a settings restart).
    store.backup(now(), changed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_is_retried_until_data_db_frees_up() {
        let d = std::env::temp_dir().join(format!("kipshell-store-retry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        // A directory named data.db: SQLite cannot open it, like a file held by another app.
        std::fs::create_dir_all(d.join("data.db")).unwrap();
        let mut fails = Vec::new();
        let got = open_retrying(&d, || false, |_| Duration::ZERO, |n| {
            fails.push(n);
            if n == 2 {
                std::fs::remove_dir(d.join("data.db")).unwrap();
            }
        });
        assert!(got.is_some());
        assert_eq!(fails, [1, 2]);
        drop(got);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_stop_ends_the_retries() {
        let d = std::env::temp_dir().join(format!("kipshell-store-retry-stop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("data.db")).unwrap();
        let fails = std::cell::Cell::new(0);
        assert!(open_retrying(&d, || fails.get() > 0, |_| Duration::from_secs(60), |_| fails.set(fails.get() + 1)).is_none());
        assert_eq!(fails.get(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
