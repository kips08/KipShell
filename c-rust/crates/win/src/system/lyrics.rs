//! Lyrics from lrclib.net for the song the media worker reports (spec section 9): `/api/get`,
//! then `/api/search`, then a loose search. Answers are kept for the last 12 songs; when the
//! network is down the lookup is tried again after a minute.

use super::http::{get, HttpError};
use super::media::Ask;
use super::{LyricsState, Shared};
use island_core::lyrics::{get_url, loose_url, parse_get, parse_search, search_url, skip, Found};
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
        if skip(&ask.title, &ask.artist, &ask.app, ask.duration, ask.video) {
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
}
