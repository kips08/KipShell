//! The media session (GSMTC) on its own thread: the only code that touches GSMTC objects
//! (spec section 7, the lesson from the mod's crashes). Event handlers only wake the loop; the
//! loop debounces 150 ms, reads plain values, and publishes them in the snapshot. A heartbeat
//! lets `System` replace the thread if a WinRT call ever hangs.

use super::{wait_async, Command, Shared};
use island_core::media::{app_name, position_now};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{Interface, HSTRING};
use windows::ApplicationModel::AppInfo;
use windows::Foundation::{EventRegistrationToken, IAsyncOperation, TypedEventHandler};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Media::MediaPlaybackType;
use windows::Storage::Streams::{DataReader, InputStreamOptions};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

const DEBOUNCE: Duration = Duration::from_millis(150);
/// A player that never stops sending events still gets read this often.
const DEBOUNCE_MAX: Duration = Duration::from_millis(500);
/// Covers arrive late in some players (Spotify); keep asking this long after a song change.
const COVER_WINDOW: Duration = Duration::from_secs(6);
const COVER_MAX: u32 = 8 * 1024 * 1024;
/// The item stays this long after the session ends, and at least `MIN_SHOWN` after it appeared.
const LINGER: Duration = Duration::from_millis(1500);
const MIN_SHOWN: Duration = Duration::from_secs(2);
/// Lyrics are asked for once the length is known, or after this long without one.
const ASK_WITHOUT_LENGTH: Duration = Duration::from_secs(2);
const CALL_SECONDS: u64 = 5;

/// What the bar and the media panel show, as plain values.
#[derive(Clone, Debug, PartialEq)]
pub struct Media {
    /// `app|title|artist`: a new song when it changes.
    pub key: String,
    pub aumid: String,
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Seconds into the track at `updated`.
    pub position: f64,
    pub duration: f64,
    pub updated: Instant,
    pub can_prev: bool,
    pub can_toggle: bool,
    pub can_next: bool,
    pub can_seek: bool,
    pub video: bool,
    /// The cover's encoded bytes (decoded on the UI thread).
    pub cover: Option<Arc<Vec<u8>>>,
}

/// A song for the lyrics worker.
#[derive(Clone, Debug)]
pub struct Ask {
    pub key: String,
    pub title: String,
    pub artist: String,
    pub app: String,
    pub duration: f64,
    pub video: bool,
}

pub enum Msg {
    Command(Command),
    /// A GSMTC event fired: read again (after the debounce).
    Wake,
}

/// 100 ns ticks since 1601, like WinRT's DateTime.
fn now_ticks() -> i64 {
    // SAFETY: reads the system clock into a local.
    let f = unsafe { GetSystemTimeAsFileTime() };
    (((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64) as i64
}

fn friendly_name(aumid: &str) -> String {
    AppInfo::GetFromAppUserModelId(&HSTRING::from(aumid))
        .and_then(|a| a.DisplayInfo())
        .and_then(|d| d.DisplayName())
        .map(|n| n.to_string())
        .ok()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| app_name(aumid))
}

fn read_cover(props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<Vec<u8>> {
    let stream = wait_async(props.Thumbnail().ok()?.OpenReadAsync().ok()?, CALL_SECONDS)?;
    let size = u32::try_from(stream.Size().ok()?).ok().filter(|&s| s > 0 && s <= COVER_MAX)?;
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    reader.SetInputStreamOptions(InputStreamOptions::ReadAhead).ok()?;
    let load: IAsyncOperation<u32> = reader.LoadAsync(size).ok()?.cast().ok()?;
    let n = wait_async(load, CALL_SECONDS)?;
    let mut bytes = vec![0u8; n as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(bytes)
}

/// Everything about the session except the cover.
fn read(session: &Session, app: &str, aumid: &str) -> Option<(Media, windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties)> {
    let props = wait_async(session.TryGetMediaPropertiesAsync().ok()?, CALL_SECONDS)?;
    let (title, artist) = (props.Title().ok()?.to_string(), props.Artist().map(|a| a.to_string()).unwrap_or_default());
    let video = props
        .PlaybackType()
        .and_then(|t| t.Value())
        .is_ok_and(|t| t == MediaPlaybackType::Video || t == MediaPlaybackType::Image);
    let info = session.GetPlaybackInfo().ok()?;
    let playing = info.PlaybackStatus().ok() == Some(Status::Playing);
    let c = info.Controls().ok()?;
    let t = session.GetTimelineProperties().ok()?;
    let start = t.StartTime().map(|s| s.Duration).unwrap_or(0);
    let reported = (t.Position().map(|p| p.Duration).unwrap_or(0) - start) as f64 / 1e7;
    let duration = ((t.EndTime().map(|e| e.Duration).unwrap_or(0) - start) as f64 / 1e7).max(0.0);
    // The position was true at LastUpdatedTime; bring it to now while playing (as the mod does).
    let ago = (now_ticks() - t.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0)) as f64 / 1e7;
    let media = Media {
        key: format!("{aumid}|{title}|{artist}"),
        aumid: aumid.to_owned(),
        app: app.to_owned(),
        title,
        artist,
        playing,
        position: position_now(reported, ago, playing, duration),
        duration,
        updated: Instant::now(),
        can_prev: c.IsPreviousEnabled().unwrap_or(false),
        can_toggle: c.IsPlayPauseToggleEnabled().unwrap_or(false) || c.IsPlayEnabled().unwrap_or(false) || c.IsPauseEnabled().unwrap_or(false),
        can_next: c.IsNextEnabled().unwrap_or(false),
        can_seek: c.IsPlaybackPositionEnabled().unwrap_or(false) && duration > 0.0,
        video,
        cover: None,
    };
    Some((media, props))
}

fn command(session: &Session, cmd: Command) {
    let op = match cmd {
        Command::MediaToggle => session.TryTogglePlayPauseAsync(),
        Command::MediaNext => session.TrySkipNextAsync(),
        Command::MediaPrev => session.TrySkipPreviousAsync(),
        Command::MediaSeek(secs) => {
            let start = session.GetTimelineProperties().and_then(|t| t.StartTime()).map(|s| s.Duration).unwrap_or(0);
            session.TryChangePlaybackPositionAsync(start + (secs.max(0.0) * 1e7) as i64)
        }
        _ => return,
    };
    if let Ok(op) = op {
        let _ = wait_async(op, CALL_SECONDS);
    }
}

/// The session we listen to, with the event registrations to undo when it changes.
struct Watched {
    session: Session,
    aumid: String,
    app: String,
    tokens: [EventRegistrationToken; 3],
}

impl Watched {
    fn new(session: Session, wake: &Sender<Msg>) -> Option<Watched> {
        let aumid = session.SourceAppUserModelId().ok()?.to_string();
        let w1 = wake.clone();
        let w2 = wake.clone();
        let w3 = wake.clone();
        // The handlers only queue a wake-up: no GSMTC call ever runs inside them.
        let tokens = [
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| { let _ = w1.send(Msg::Wake); Ok(()) })).ok()?,
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { let _ = w2.send(Msg::Wake); Ok(()) })).ok()?,
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| { let _ = w3.send(Msg::Wake); Ok(()) })).ok()?,
        ];
        Some(Watched { app: friendly_name(&aumid), session, aumid, tokens })
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

/// Waits for 150 ms without a wake-up, at most `DEBOUNCE_MAX` after the first one. Returns the
/// commands that came meanwhile, or None when the channel closed.
fn settle_wakes(rx: &Receiver<Msg>) -> Option<Vec<Command>> {
    let deadline = Instant::now() + DEBOUNCE_MAX;
    let mut cmds = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Some(cmds);
        }
        match rx.recv_timeout(DEBOUNCE.min(left)) {
            Ok(Msg::Wake) => {}
            Ok(Msg::Command(c)) => cmds.push(c),
            Err(RecvTimeoutError::Timeout) => return Some(cmds),
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
}

/// The manager's CurrentSessionChanged registration, removed also when the thread unwinds.
struct SessionChanged(Manager, EventRegistrationToken);

impl Drop for SessionChanged {
    fn drop(&mut self) {
        let _ = self.0.RemoveCurrentSessionChanged(self.1);
    }
}

/// The media thread's body; returns when stopped or replaced by a newer generation.
pub fn run(shared: &Shared, rx: &Receiver<Msg>, wake: &Sender<Msg>, generation: u64, lyrics: &Sender<Ask>) {
    let slot = &shared.media;
    let alive = || !shared.stopped() && slot.generation.load(Ordering::SeqCst) == generation;
    let beat = || slot.beat.store(shared.millis(), Ordering::SeqCst);
    beat();
    let manager = loop {
        if let Some(m) = Manager::RequestAsync().ok().and_then(|op| wait_async(op, CALL_SECONDS)) {
            break m;
        }
        // No GSMTC yet (rare, early at sign-in): try again.
        if !alive() {
            return;
        }
        std::thread::sleep(Duration::from_secs(5));
        beat();
    };
    let w = wake.clone();
    let _changed = manager
        .CurrentSessionChanged(&TypedEventHandler::new(move |_, _| { let _ = w.send(Msg::Wake); Ok(()) }))
        .ok()
        .map(|t| SessionChanged(manager.clone(), t));
    // Only the current generation writes: a replaced thread that wakes from a hang must not.
    let publish = |m: Option<Media>| shared.update(|s| if slot.generation.load(Ordering::SeqCst) == generation { s.media = m });

    let mut watched: Option<Watched> = None;
    let mut last: Option<Media> = None;
    let (mut shown_since, mut gone_at): (Option<Instant>, Option<Instant>) = (None, None);
    let (mut cover_key, mut cover, mut cover_until) = (String::new(), None::<Arc<Vec<u8>>>, Instant::now());
    let mut ask: Option<(Ask, Instant)> = None;
    let mut read_now = true;

    while alive() {
        beat();
        let busy = ask.is_some() || gone_at.is_some() || (cover.is_none() && Instant::now() < cover_until);
        match rx.recv_timeout(if busy { Duration::from_millis(250) } else { Duration::from_secs(1) }) {
            Ok(Msg::Wake) => {
                // Debounce: players fire bursts of events.
                let Some(cmds) = settle_wakes(rx) else { return };
                for c in cmds {
                    if let Some(w) = &watched {
                        command(&w.session, c);
                        beat();
                    }
                }
                read_now = true;
            }
            Ok(Msg::Command(c)) => {
                if let Some(w) = &watched {
                    command(&w.session, c);
                    beat();
                }
                read_now = true;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if !alive() {
            break;
        }
        beat();

        // Follow the current session.
        let current = manager.GetCurrentSession().ok();
        let current_id = current.as_ref().and_then(|s| s.SourceAppUserModelId().ok()).map(|a| a.to_string());
        if current_id.as_deref() != watched.as_ref().map(|w| w.aumid.as_str()) {
            watched = current.and_then(|s| Watched::new(s, wake));
            read_now = true;
        }

        let wants_cover = cover.is_none() && Instant::now() < cover_until;
        if read_now || wants_cover {
            read_now = false;
            let fresh = watched.as_ref().and_then(|w| read(&w.session, &w.app, &w.aumid));
            beat();
            match fresh {
                Some((mut m, props)) => {
                    if m.key != cover_key {
                        (cover_key, cover, cover_until) = (m.key.clone(), None, Instant::now() + COVER_WINDOW);
                        ask = Some((Ask { key: m.key.clone(), title: m.title.clone(), artist: m.artist.clone(), app: m.app.clone(), duration: m.duration, video: m.video }, Instant::now()));
                    }
                    if cover.is_none() && Instant::now() < cover_until {
                        cover = read_cover(&props).map(Arc::new);
                        beat();
                    }
                    if let Some((a, _)) = &mut ask {
                        a.duration = m.duration;
                    }
                    m.cover = cover.clone();
                    shown_since.get_or_insert_with(Instant::now);
                    gone_at = None;
                    last = Some(m.clone());
                    publish(Some(m));
                }
                None => {
                    if last.is_some() {
                        let gone = *gone_at.get_or_insert_with(Instant::now);
                        let shown = shown_since.unwrap_or(gone);
                        if Instant::now() >= (gone + LINGER).max(shown + MIN_SHOWN) {
                            (last, shown_since, gone_at) = (None, None, None);
                            cover_key.clear();
                            publish(None);
                        } else {
                            read_now = true;
                        }
                    }
                }
            }
        }

        if let Some((a, since)) = &ask {
            if a.duration > 0.0 || since.elapsed() >= ASK_WITHOUT_LENGTH {
                let _ = lyrics.send(a.clone());
                ask = None;
            }
        }
    }
    drop(watched);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn a_flood_of_wakes_is_cut_off_and_commands_are_kept() {
        let (tx, rx) = channel();
        let flood = std::thread::spawn(move || {
            for i in 0..60 {
                let _ = tx.send(if i == 3 { Msg::Command(Command::MediaNext) } else { Msg::Wake });
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let start = Instant::now();
        let cmds = settle_wakes(&rx).expect("channel open");
        assert!(start.elapsed() < Duration::from_millis(800), "took {:?}", start.elapsed());
        assert_eq!(cmds, vec![Command::MediaNext]);
        flood.join().unwrap();
    }
}
