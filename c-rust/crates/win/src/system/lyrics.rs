//! Lyrics from lrclib.net for the song the media worker reports (spec section 9): `/api/get`,
//! then `/api/search`, then a loose search. Answers are kept for the last 12 songs; when the
//! network is down the lookup is tried again after a minute.

use super::http::{get, HttpError};
use super::media::Ask;
use super::{LyricsState, Shared};
use island_core::lyrics::{get_url, loose_url, parse_get, parse_search, private_window, search_url, skip, Found};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_BYTES: usize = 512 * 1024;
const CACHE: usize = 12;
const RETRY: Duration = Duration::from_secs(60);

/// No usable answer now, but maybe later: offline, rate-limited (429) or a server error (5xx).
fn retryable(r: &Result<String, HttpError>) -> bool {
    matches!(r, Err(HttpError::Network)) || matches!(r, Err(HttpError::Status(s)) if *s == 429 || *s >= 500)
}

/// Ok(None): LRCLIB has nothing for this song. Err: no answer at all (try again later).
fn lookup(a: &Ask) -> Result<Option<Found>, HttpError> {
    let network = retryable;
    if a.duration > 0.0 {
        let r = get(&get_url(&a.title, &a.artist, a.duration), 2000, MAX_BYTES);
        if network(&r) {
            return Err(HttpError::Network);
        }
        if let Some(f) = r.ok().and_then(|b| parse_get(&b)) {
            return Ok(Some(f));
        }
    }
    for url in [search_url(&a.title, &a.artist), loose_url(&a.title, &a.artist)] {
        let r = get(&url, 3000, MAX_BYTES);
        if network(&r) {
            return Err(HttpError::Network);
        }
        if let Some(f) = r.ok().and_then(|b| parse_search(&b, &a.title, &a.artist, a.duration)) {
            return Ok(Some(f));
        }
    }
    Ok(None)
}

/// Whether a visible window is a private browser window showing `title`. Titles are only
/// compared here, never kept or logged.
fn playing_in_private(title: &str) -> bool {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, IsWindowVisible};
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        // SAFETY: `lp` is the `(title, found)` below, alive for the whole EnumWindows call.
        let (title, found) = unsafe { &mut *(lp.0 as *mut (&str, bool)) };
        let mut buf = [0u16; 512];
        // SAFETY: reads a window's caption into a local buffer (no message is sent to other processes).
        let n = unsafe { if IsWindowVisible(hwnd).as_bool() { GetWindowTextW(hwnd, &mut buf) } else { 0 } };
        if n > 0 && private_window(&String::from_utf16_lossy(&buf[..n as usize]), title) {
            *found = true;
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut state = (title, false);
    // SAFETY: the callback only touches `state` through the pointer, during this call.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut state as *mut _ as isize)) };
    state.1
}

fn state(found: &Option<Arc<Found>>) -> LyricsState {
    match found {
        Some(f) if f.instrumental => LyricsState::Instrumental,
        Some(f) => LyricsState::Found(f.clone()),
        None => LyricsState::NotFound,
    }
}

/// Writes `state` for `key` only while that song is still the one playing.
fn publish(shared: &Shared, key: &str, state: LyricsState) {
    shared.update(|s| {
        if s.media.as_ref().is_some_and(|m| m.key == key) {
            s.lyrics = (key.to_owned(), state);
        }
    });
}

pub fn run(shared: &Shared, rx: &Receiver<Ask>) {
    let mut cache: VecDeque<(String, Option<Arc<Found>>)> = VecDeque::new();
    let mut retry: Option<(Ask, Instant)> = None;
    while !shared.stopped() {
        let wait = retry.as_ref().map_or(Duration::from_secs(1), |(_, at)| at.saturating_duration_since(Instant::now()).min(Duration::from_secs(1)));
        let ask = match rx.recv_timeout(wait) {
            // Only the newest song matters.
            Ok(first) => rx.try_iter().last().unwrap_or(first),
            Err(RecvTimeoutError::Timeout) => match retry.take() {
                Some((a, at)) if Instant::now() >= at => a,
                other => {
                    retry = other;
                    continue;
                }
            },
            Err(RecvTimeoutError::Disconnected) => return,
        };
        retry = None;
        // A song from a private browser window never goes to lrclib.net.
        if skip(&ask.title, &ask.artist, &ask.app, ask.duration, ask.video) || playing_in_private(&ask.title) {
            publish(shared, &ask.key, LyricsState::Skipped);
            continue;
        }
        if let Some((_, found)) = cache.iter().find(|(k, _)| *k == ask.key) {
            publish(shared, &ask.key, state(found));
            continue;
        }
        publish(shared, &ask.key, LyricsState::Searching);
        match lookup(&ask) {
            Ok(found) => {
                let found = found.map(Arc::new);
                publish(shared, &ask.key, state(&found));
                if cache.len() == CACHE {
                    cache.pop_front();
                }
                cache.push_back((ask.key, found));
            }
            Err(_) => {
                publish(shared, &ask.key, LyricsState::Offline);
                retry = Some((ask, Instant::now() + RETRY));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_rate_limits_and_server_errors_are_retried_but_not_found_is_final() {
        assert!(retryable(&Err(HttpError::Network)));
        assert!(retryable(&Err(HttpError::Status(429))));
        assert!(retryable(&Err(HttpError::Status(503))));
        assert!(!retryable(&Err(HttpError::Status(404))));
        assert!(!retryable(&Ok(String::new())));
    }

    #[test]
    fn a_visible_private_window_with_the_song_is_found() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE};
        // SAFETY: an off-screen 1x1 static window of this thread, destroyed below.
        let hwnd = unsafe {
            CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!("Lagu Uji Kipshell 7319 - YouTube - [InPrivate] - Microsoft Edge"), WS_POPUP | WS_VISIBLE, -32000, -32000, 1, 1, None, None, None, None).unwrap()
        };
        let (found, other) = (playing_in_private("Lagu Uji Kipshell 7319"), playing_in_private("Lagu Lain Kipshell 7319"));
        // SAFETY: our own window.
        let _ = unsafe { DestroyWindow(hwnd) };
        assert!(found && !other);
    }
}
