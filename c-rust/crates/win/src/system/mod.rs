//! System status on worker threads, never on the UI thread (spec section 7):
//! - `fast`: battery, CPU/RAM, volume and outputs; volume commands land here so sliders stay live.
//! - `slow`: Wi-Fi, radios, brightness and notifications (WlanAPI, WinRT, WMI can stall for seconds).
//! - `weather`: Open-Meteo every 30 minutes.
//! - `media`: the media session (GSMTC), replaced by a watchdog if a WinRT call hangs.
//! - `lyrics`: lrclib.net for the song the media worker reports.
//! - `store`: the notes and to-do database and reminder toasts (`store_worker`).
//!
//! Each thread writes its part of one shared `Snapshot` and posts `msg` to the bar when something
//! changed; the bar copies it with `latest()`. A panicking thread is started again.

mod audio;
pub mod battery;
mod brightness;
mod dnd;
mod http;
mod lyrics;
mod media;
mod notices;
mod radios;
mod store_worker;
mod weather;
mod wifi;

pub use audio::Output;
pub use store_worker::{snooze, wait_for_store};
pub use media::Media;
pub use notices::Notice;
pub use wifi::{ListError, Wifi};
pub use island_core::wifi::{ConnectState, Network, Secret};

use island_core::usage::{cpu_percent, CpuTimes, History};
use island_core::weather::Weather;
use island_core::lyrics::Found;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{FILETIME, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum WeatherState {
    #[default]
    Off,
    Waiting,
    Ready(Weather),
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum LyricsState {
    /// Lyrics are turned off, or nothing asked yet.
    #[default]
    Off,
    Searching,
    Found(Arc<Found>),
    NotFound,
    Instrumental,
    /// No network: tried again in a minute.
    Offline,
    /// Not a song worth a lookup (a video, missing tags, too short or long).
    Skipped,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// Percent and charging; None without a battery.
    pub battery: Option<(u8, bool)>,
    pub cpu: Option<f32>,
    pub ram: Option<f32>,
    pub cpu_history: Vec<f32>,
    pub ram_history: Vec<f32>,
    /// Level 0..1 and mute; None without an output.
    pub volume: Option<(f32, bool)>,
    pub outputs: Vec<Output>,
    pub wifi: Option<Wifi>,
    pub bluetooth: Option<bool>,
    pub brightness: Option<u8>,
    pub weather: WeatherState,
    pub media: Option<Media>,
    /// The song key the state belongs to (compare with `media.key`) and the state.
    pub lyrics: (String, LyricsState),
    /// Networks around, merged (read while the Wi-Fi popover is open); None: never listed.
    pub networks: Option<Result<Vec<Network>, ListError>>,
    /// The latest connect attempt from the popover: SSID and how it went.
    pub connect: Option<(String, ConnectState)>,
    /// Battery time left in seconds, when Windows knows it.
    pub battery_secs: Option<u32>,
    /// Windows' notifications, newest first; None when they can't be read (no access).
    pub notices: Option<Vec<Notice>>,
    /// Windows' Do Not Disturb; None when it can't be read here.
    pub dnd: Option<bool>,
    /// Notes and to-dos; None until loaded, or when `data.db` could not be opened.
    pub board: Option<Arc<island_core::todo::Board>>,
    /// `data.db` failed to open and is being tried again (no board until it opens).
    pub store_error: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    SetVolume(f32),
    ToggleMute,
    SetOutput(String),
    SetBrightness(u8),
    SetWifi(bool),
    SetBluetooth(bool),
    /// The control panel opened or closed: read the slow values now and more often while open.
    PanelOpen(bool),
    MediaToggle,
    MediaNext,
    MediaPrev,
    /// Seconds into the track.
    MediaSeek(f64),
    /// The Wi-Fi popover opened or closed: scan and list every 4 s while open.
    WifiList(bool),
    /// Connect to the SSID from the last list, with a password for a new or changed one.
    WifiConnect(String, Option<Arc<Secret>>),
    /// Remove one notification (by its id), or all of them.
    NoticeDismiss(u32),
    NoticeClear,
    SetDnd(bool),
    /// Fokus changed phase or stopped: the Do Not Disturb to set and the toast to show.
    FocusPhase { dnd: Option<bool>, toast: Option<(&'static str, &'static str)> },
    /// A change to notes and to-dos, for the store thread.
    Todo(island_core::todo::Edit),
    /// The PC woke from sleep: read Wi-Fi, radios and notifications now, weather shortly.
    Resumed,
}

pub struct Config {
    pub weather: bool,
    pub city: Option<String>,
    pub lyrics: bool,
}

pub struct System {
    fast: Sender<Command>,
    slow: Sender<Command>,
    store: Sender<island_core::todo::Edit>,
    weather: Sender<()>,
    state: Arc<Mutex<Snapshot>>,
    stop: Arc<AtomicBool>,
    media: Arc<MediaSlot>,
}

/// The current media thread: replaced (new generation, new channel) when its heartbeat stops.
#[derive(Default)]
struct MediaSlot {
    generation: AtomicU64,
    /// Milliseconds since `Shared::epoch` at the thread's last sign of life.
    beat: AtomicU64,
    tx: Mutex<Option<Sender<media::Msg>>>,
}

#[derive(Clone)]
struct Shared {
    state: Arc<Mutex<Snapshot>>,
    stop: Arc<AtomicBool>,
    notify: isize,
    msg: u32,
    media: Arc<MediaSlot>,
    epoch: Instant,
}

impl Shared {
    /// Applies `f` to the snapshot; tells the bar when it changed.
    fn update(&self, f: impl FnOnce(&mut Snapshot)) {
        let changed = {
            let Ok(mut s) = self.state.lock() else { return };
            let before = s.clone();
            f(&mut s);
            *s != before
        };
        if changed {
            // SAFETY: posts a plain message to the bar window; it may be gone at exit, then this fails.
            let _ = unsafe { PostMessageW(HWND(self.notify as _), self.msg, WPARAM(0), LPARAM(0)) };
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn millis(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }
}

/// Waits for a WinRT operation at most `secs`; None on failure or timeout (then it is cancelled).
fn wait_async<T: windows::core::RuntimeType>(op: windows::Foundation::IAsyncOperation<T>, secs: u64) -> Option<T> {
    use windows::Foundation::AsyncStatus;
    let deadline = Instant::now() + Duration::from_secs(secs);
    while op.Status().ok()? == AsyncStatus::Started {
        if Instant::now() > deadline {
            let _ = op.Cancel();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    op.GetResults().ok()
}

/// A media thread that has not beaten for this long is replaced; the wait doubles after each
/// replacement (up to `MEDIA_STALL_MAX_MS`) so a wedged GSMTC doesn't pile up threads.
const MEDIA_STALL_MS: u64 = 10_000;
const MEDIA_STALL_MAX_MS: u64 = 10 * 60_000;

/// Starts a media thread of a new generation with its own channel; an older one quits when it wakes.
fn start_media(shared: &Shared, lyrics: Sender<media::Ask>) {
    let generation = shared.media.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let (tx, rx) = channel();
    if let Ok(mut slot) = shared.media.tx.lock() {
        *slot = Some(tx.clone());
    }
    shared.media.beat.store(shared.millis(), Ordering::SeqCst);
    spawn("system-media", shared.clone(), move |s| media::run(s, &rx, &tx, generation, &lyrics));
}

fn media_watchdog(shared: &Shared, lyrics: &Sender<media::Ask>) {
    let mut limit = MEDIA_STALL_MS;
    while !shared.stopped() {
        std::thread::sleep(Duration::from_secs(2));
        if shared.millis().saturating_sub(shared.media.beat.load(Ordering::SeqCst)) > limit {
            island_core::log::write("system: media thread stalled, starting a new one");
            start_media(shared, lyrics.clone());
            limit = (limit * 2).min(MEDIA_STALL_MAX_MS);
        }
    }
}

/// Runs `body` on a named thread with COM (MTA); runs it again after a panic, until stopped.
fn spawn(name: &str, shared: Shared, body: impl Fn(&Shared) + Send + 'static) {
    let _ = std::thread::Builder::new().name(name.to_owned()).spawn(move || {
        // SAFETY: joins this worker thread to the multithreaded apartment for its lifetime.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        restarting(|| shared.stopped(), || body(&shared), Duration::from_secs(1));
    });
}

/// Calls `body` until it returns normally or `stopped`; after a panic, waits `pause` and calls it again.
fn restarting(stopped: impl Fn() -> bool, body: impl Fn(), pause: Duration) {
    while !stopped() {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(&body)).is_ok() {
            return;
        }
        // Not from tests: their deliberate panics would land in the owner's real log.
        #[cfg(not(test))]
        island_core::log::write("system: worker panicked, starting it again");
        std::thread::sleep(pause);
    }
}

/// Waits for commands until `deadline`; returns them, the last slider value of each kind only.
fn wait(rx: &Receiver<Command>, deadline: Instant) -> Option<Vec<Command>> {
    let mut cmds = Vec::new();
    match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(c) => cmds.push(c),
        Err(RecvTimeoutError::Timeout) => return Some(cmds),
        Err(RecvTimeoutError::Disconnected) => return None,
    }
    cmds.extend(rx.try_iter());
    Some(coalesce(cmds))
}

/// Keeps order but drops every SetVolume/SetBrightness that a later one replaces.
fn coalesce(cmds: Vec<Command>) -> Vec<Command> {
    let last_volume = cmds.iter().rposition(|c| matches!(c, Command::SetVolume(_)));
    let last_brightness = cmds.iter().rposition(|c| matches!(c, Command::SetBrightness(_)));
    cmds.into_iter()
        .enumerate()
        .filter(|(i, c)| match c {
            Command::SetVolume(_) => Some(*i) == last_volume,
            Command::SetBrightness(_) => Some(*i) == last_brightness,
            _ => true,
        })
        .map(|(_, c)| c)
        .collect()
}

/// Percent and charging, and the seconds left when Windows knows them.
fn battery() -> (Option<(u8, bool)>, Option<u32>) {
    let mut s = SYSTEM_POWER_STATUS::default();
    // SAFETY: fills a local struct.
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() {
        return (None, None);
    }
    let no_battery = s.BatteryFlag & 128 != 0 || s.BatteryFlag == 255 || s.BatteryLifePercent > 100;
    if no_battery {
        return (None, None);
    }
    let secs = (s.BatteryLifeTime != u32::MAX).then_some(s.BatteryLifeTime);
    (Some((s.BatteryLifePercent, s.ACLineStatus == 1)), secs)
}

fn cpu_times() -> Option<CpuTimes> {
    let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: fills three local FILETIMEs.
    unsafe { GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)) }.ok()?;
    let t = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    Some(CpuTimes { idle: t(i), kernel: t(k), user: t(u) })
}

fn memory_load() -> Option<f32> {
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: fills a local struct whose size field is set.
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some(m.dwMemoryLoad as f32 / 100.0)
}

fn fast_loop(shared: &Shared, rx: &Receiver<Command>) {
    let audio = audio::Audio::new();
    let (mut prev, mut cpu, mut ram) = (cpu_times(), History::default(), History::default());
    let mut panel_open = false;
    let (mut next_tick, mut next_usage, mut next_outputs) = (Instant::now(), Instant::now() + Duration::from_millis(500), Instant::now());
    while !shared.stopped() {
        let Some(cmds) = wait(rx, next_tick.min(next_usage)) else { return };
        for c in cmds {
            match (&audio, c) {
                (Some(a), Command::SetVolume(v)) => a.set_level(v),
                (Some(a), Command::ToggleMute) => a.toggle_mute(),
                (Some(a), Command::SetOutput(id)) => {
                    a.set_default(&id);
                    next_outputs = Instant::now();
                }
                (_, Command::PanelOpen(open)) => {
                    panel_open = open;
                    next_outputs = Instant::now();
                    next_usage = Instant::now();
                }
                _ => {}
            }
        }
        let now = Instant::now();
        let volume = audio.as_ref().and_then(|a| a.read());
        let outputs = (now >= next_outputs).then(|| {
            next_outputs = now + Duration::from_secs(if panel_open { 3 } else { 30 });
            audio.as_ref().map(|a| a.outputs()).unwrap_or_default()
        });
        let usage = (now >= next_usage).then(|| {
            next_usage = now + Duration::from_secs(if panel_open { 1 } else { 2 });
            let times = cpu_times();
            let busy = prev.zip(times).and_then(|(a, b)| cpu_percent(a, b));
            prev = times.or(prev);
            let mem = memory_load();
            busy.inspect(|&b| cpu.push(b));
            mem.inspect(|&m| ram.push(m));
            (busy, mem)
        });
        shared.update(|s| {
            (s.battery, s.battery_secs) = battery();
            s.volume = volume;
            if let Some(o) = outputs {
                s.outputs = o;
            }
            if let Some((busy, mem)) = usage {
                s.cpu = busy.or(s.cpu);
                s.ram = mem.or(s.ram);
                s.cpu_history = cpu.values();
                s.ram_history = ram.values();
            }
        });
        if now >= next_tick {
            next_tick = now + Duration::from_secs(1);
        }
    }
}

fn slow_loop(shared: &Shared, rx: &Receiver<Command>) {
    let wlan = wifi::Wlan::open();
    let screen = brightness::Brightness::new();
    let notices = notices::Notices::open();
    let mut next_notices = Instant::now();
    let mut panel_open = false;
    let (mut next_wifi, mut next_radios) = (Instant::now(), Instant::now());
    // While the Wi-Fi popover is open: when to list (and scan) next.
    let mut listing: Option<Instant> = None;
    let attempts = Arc::new(AtomicU64::new(0));
    while !shared.stopped() {
        let Some(cmds) = wait(rx, next_wifi.min(next_radios).min(next_notices).min(listing.unwrap_or(next_radios))) else { return };
        for c in cmds {
            match c {
                Command::SetBrightness(b) => {
                    if let Some(s) = &screen {
                        s.set(b);
                    }
                    shared.update(|s| s.brightness = Some(b));
                }
                Command::SetWifi(on) => {
                    radios::set(radios::Kind::WiFi, on);
                    next_wifi = Instant::now();
                }
                Command::SetBluetooth(on) => {
                    radios::set(radios::Kind::Bluetooth, on);
                    next_radios = Instant::now();
                }
                Command::Resumed => (next_wifi, next_radios, next_notices) = (Instant::now(), Instant::now(), Instant::now()),
                Command::PanelOpen(open) => {
                    panel_open = open;
                    if open {
                        (next_wifi, next_radios, next_notices) = (Instant::now(), Instant::now(), Instant::now());
                    }
                }
                Command::NoticeDismiss(id) => {
                    if let Some(n) = &notices {
                        n.remove(id);
                    }
                    shared.update(|s| s.notices.iter_mut().for_each(|list| list.retain(|x| x.id != id)));
                    next_notices = Instant::now();
                }
                Command::SetDnd(on) => {
                    if dnd::set(on).is_some() {
                        shared.update(|s| s.dnd = Some(on));
                    }
                }
                Command::FocusPhase { dnd: want, toast } => {
                    // Off before the toast and on after it, so Do Not Disturb never holds it back.
                    let set = |on: bool| {
                        if dnd::set(on).is_some() {
                            shared.update(|s| s.dnd = Some(on));
                            let path = island_core::settings::Settings::file(&island_core::paths::data_dir());
                            let _ = island_core::settings::write_key(&path, island_core::focus::DND_OWED, &on);
                        }
                    };
                    if want == Some(false) {
                        set(false);
                    }
                    if let Some((title, body)) = toast {
                        let _ = crate::toast::notice(title, body);
                    }
                    if want == Some(true) {
                        set(true);
                    }
                }
                Command::NoticeClear => {
                    if let Some(n) = &notices {
                        n.clear();
                    }
                    shared.update(|s| s.notices.iter_mut().for_each(Vec::clear));
                    next_notices = Instant::now();
                }
                Command::WifiList(open) => {
                    listing = open.then(Instant::now);
                    if let (true, Some(w)) = (open, &wlan) {
                        w.scan();
                    }
                    if !open {
                        shared.update(|s| s.connect = island_core::wifi::pending_only(s.connect.take()));
                    }
                }
                Command::WifiConnect(ssid, pw) => {
                    let found = shared.state.lock().ok().and_then(|s| match &s.networks {
                        Some(Ok(list)) => list.iter().find(|n| n.ssid == ssid).cloned(),
                        _ => None,
                    });
                    match found {
                        Some(net) => connect_in_background(shared, &attempts, net, pw),
                        // It left the list since the click: say so instead of doing nothing.
                        None => shared.update(|s| s.connect = Some((ssid, ConnectState::Failed))),
                    }
                }
                _ => {}
            }
        }
        let now = Instant::now();
        if let (Some(at), Some(w)) = (listing, &wlan) {
            if now >= at {
                listing = Some(now + Duration::from_secs(4));
                let list = w.networks().map(island_core::wifi::merge);
                shared.update(|s| s.networks = Some(list));
                w.scan();
            }
        }
        if now >= next_wifi {
            next_wifi = now + Duration::from_secs(if panel_open { 3 } else { 10 });
            let w = wlan.as_ref().and_then(|w| w.read());
            shared.update(|s| s.wifi = w);
        }
        if now >= next_notices {
            // 5 s while closed: the bar's banner announces a new one soon after it arrives.
            next_notices = now + Duration::from_secs(if panel_open { 3 } else { 5 });
            if let Some(list) = notices.as_ref().and_then(notices::Notices::list) {
                shared.update(|s| s.notices = Some(list));
            }
        }
        if now >= next_radios {
            next_radios = now + Duration::from_secs(if panel_open { 5 } else { 60 });
            let bt = radios::state(radios::Kind::Bluetooth);
            let quiet = dnd::read();
            let level = screen.as_ref().and_then(|s| s.read());
            shared.update(|s| {
                s.bluetooth = bt;
                s.dnd = quiet;
                s.brightness = level.or(s.brightness);
            });
        }
    }
}

/// One connect attempt on its own thread (it can wait 15 s); a newer attempt wins the snapshot.
fn connect_in_background(shared: &Shared, attempts: &Arc<AtomicU64>, net: Network, pw: Option<Arc<Secret>>) {
    let id = attempts.fetch_add(1, Ordering::SeqCst) + 1;
    shared.update(|s| s.connect = Some((net.ssid.clone(), ConnectState::Connecting)));
    let (shared, attempts) = (shared.clone(), attempts.clone());
    let _ = std::thread::Builder::new().name("system-wifi-connect".into()).spawn(move || {
        // The command was moved here, so this is the only reference and the password is not copied.
        let pw = pw.and_then(|p| Arc::try_unwrap(p).ok());
        let state = wifi::Wlan::open().map_or(ConnectState::Failed, |w| w.attempt(&net, pw));
        let now = wifi::Wlan::open().and_then(|w| w.read());
        if attempts.load(Ordering::SeqCst) == id {
            shared.update(|s| {
                s.connect = Some((net.ssid.clone(), state));
                s.wifi = now.or(s.wifi.take());
            });
        }
    });
}

/// After a wake-up the network needs a moment before the weather is fetched.
const RESUME_WEATHER_SECS: u32 = 15;

fn weather_loop(shared: &Shared, city: Option<&str>, resumed: &Receiver<()>) {
    let mut place = None;
    while !shared.stopped() {
        if place.is_none() {
            place = match weather::locate(city) {
                Ok(p) => Some(p),
                Err(e) => {
                    shared.update(|s| s.weather = WeatherState::Failed(e));
                    None
                }
            };
        }
        let next = match &place {
            Some(p) => match weather::fetch(p) {
                Ok(w) => {
                    shared.update(|s| s.weather = WeatherState::Ready(w));
                    30 * 60
                }
                Err(e) => {
                    // Keep showing the last weather if there was one.
                    shared.update(|s| {
                        if !matches!(s.weather, WeatherState::Ready(_)) {
                            s.weather = WeatherState::Failed(e);
                        }
                    });
                    5 * 60
                }
            },
            None => 5 * 60,
        };
        // Waits in short slices so stop is noticed; a wake-up cuts the wait short.
        let mut left: u32 = next;
        while left > 0 {
            if shared.stopped() {
                return;
            }
            match resumed.recv_timeout(Duration::from_secs(1)) {
                Ok(()) => left = left.min(RESUME_WEATHER_SECS),
                Err(RecvTimeoutError::Timeout) => left -= 1,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

impl System {
    /// Starts the workers from `seed` (the values so far); `msg` is posted to `notify` whenever
    /// the snapshot changes.
    pub fn start(notify: HWND, msg: u32, config: Config, seed: Snapshot) -> System {
        let state = Arc::new(Mutex::new(Snapshot {
            weather: if config.weather { WeatherState::Waiting } else { WeatherState::Off },
            ..seed
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let media = Arc::new(MediaSlot::default());
        let shared = Shared { state: state.clone(), stop: stop.clone(), notify: notify.0 as isize, msg, media: media.clone(), epoch: Instant::now() };
        let (fast, fast_rx) = channel();
        let (slow, slow_rx) = channel();
        spawn("system-fast", shared.clone(), move |s| fast_loop(s, &fast_rx));
        spawn("system-slow", shared.clone(), move |s| slow_loop(s, &slow_rx));
        let (store, store_rx) = channel();
        let dir = island_core::paths::data_dir();
        spawn("system-store", shared.clone(), move |s| store_worker::run(s, &store_rx, &dir));
        let (weather, weather_rx) = channel();
        if config.weather {
            let city = config.city.clone();
            spawn("system-weather", shared.clone(), move |s| weather_loop(s, city.as_deref(), &weather_rx));
        }
        // Without lyrics the receiver is dropped and the media worker's asks go nowhere.
        let (lyrics, lyrics_rx) = channel();
        if config.lyrics {
            spawn("system-lyrics", shared.clone(), move |s| lyrics::run(s, &lyrics_rx));
        }
        start_media(&shared, lyrics.clone());
        spawn("system-media-watch", shared, move |s| media_watchdog(s, &lyrics));
        System { fast, slow, store, weather, state, stop, media }
    }

    pub fn send(&self, cmd: Command) {
        if let Command::Todo(e) = cmd {
            let _ = self.store.send(e);
            return;
        }
        if matches!(cmd, Command::MediaToggle | Command::MediaNext | Command::MediaPrev | Command::MediaSeek(_)) {
            if let Some(tx) = self.media.tx.lock().ok().and_then(|t| t.clone()) {
                let _ = tx.send(media::Msg::Command(cmd));
            }
            return;
        }
        if matches!(cmd, Command::Resumed) {
            let _ = self.weather.send(());
        }
        let fast = matches!(cmd, Command::SetVolume(_) | Command::ToggleMute | Command::SetOutput(_));
        if matches!(cmd, Command::PanelOpen(_)) {
            let _ = self.fast.send(cmd.clone());
            let _ = self.slow.send(cmd);
        } else if fast {
            let _ = self.fast.send(cmd);
        } else {
            let _ = self.slow.send(cmd);
        }
    }

    pub fn latest(&self) -> Snapshot {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Asks the workers to finish; they are not waited for (process exit ends them).
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Only the store worker, on `dir`: tests need no radios, media or network.
    #[cfg(test)]
    pub(crate) fn store_only(dir: std::path::PathBuf) -> System {
        let (state, stop, media) = (Arc::new(Mutex::new(Snapshot::default())), Arc::new(AtomicBool::new(false)), Arc::new(MediaSlot::default()));
        let shared = Shared { state: state.clone(), stop: stop.clone(), notify: 0, msg: 0, media: media.clone(), epoch: Instant::now() };
        let (store, store_rx) = channel();
        spawn("system-store", shared, move |s| store_worker::run(s, &store_rx, &dir));
        System { fast: channel().0, slow: channel().0, store, weather: channel().0, state, stop, media }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worker_is_restarted_after_a_panic_and_ends_when_it_returns() {
        let calls = std::cell::Cell::new(0);
        restarting(
            || false,
            || {
                calls.set(calls.get() + 1);
                assert!(calls.get() > 1, "first run panics");
            },
            Duration::ZERO,
        );
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn coalesce_keeps_only_the_last_slider_value_of_each_kind() {
        let cmds = vec![
            Command::SetVolume(0.1),
            Command::ToggleMute,
            Command::SetVolume(0.2),
            Command::SetBrightness(10),
            Command::SetVolume(0.3),
            Command::SetBrightness(40),
        ];
        assert_eq!(coalesce(cmds), vec![Command::ToggleMute, Command::SetVolume(0.3), Command::SetBrightness(40)]);
    }
}
