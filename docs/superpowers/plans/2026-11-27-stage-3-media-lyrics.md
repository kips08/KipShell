# Stage 3: Media + Lyrics — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use `- [ ]`.

**Goal:** Media player on the bar (cover, title, play/pause) and in a panel (cover, title, artist, seek, prev/play/next), plus live LRCLIB lyrics: the current line on the bar and the full, auto-scrolling list in a panel.

**Architecture:**
- Pure logic in `island-core`: `media.rs` and `lyrics.rs`.
- Two new worker threads in `island-win/src/system/`:
  - `media.rs`: the only thread that touches GSMTC.
  - `lyrics.rs`: LRCLIB over the WinHTTP helper, which moves into `system/http.rs`.
- Both write into the existing `Snapshot` and take the existing `Command` path.
- The bar adds two items. One new window, `media_panel.rs`, has a Player view and a Lyrics view and uses the same morph as the control panel.

**Spec:** `docs/superpowers/specs/2026-11-26-island-dock-design.md` (sections 2 "Bar atas", 5 "Privasi", 7 "Thread dan isolasi").

**Mod reference values** (from `local@macbook-menubar-dock.wh.cpp`, read 27 Nov 2026): listed under each task.

## Global Constraints
- **Thread rules:**
  - GSMTC is touched only by the media thread (MTA). Event handlers only set a flag, never call the API.
  - Media property/timeline reads are debounced 150 ms.
  - The cover is re-read only when `app|title|artist` changes, plus retries for up to 6 s while it is missing.
- **Hung media thread:** no heartbeat for 10 s means a new thread is started with a new generation. The old thread exits when it sees the generation change. The UI never waits on it.
- **Snapshots:** plain values only (no COM/WinRT objects). The cover is raw bytes (`Arc<Vec<u8>>`, at most 8 MB) and is decoded on the UI thread with WIC.
- **Privacy:** title and artist go to lrclib.net only while `lyrics.enabled` (default true) is on.
- **UI language:** Indonesian.
- **Code rules:** `unsafe` only in island-win, each block with `// SAFETY:`. No RefCell borrow held across calls that pump messages.

## Review Focus
1. No session / a session that disappears mid-song / two players: the item hides 1.5 s after the session ends (and stays at least 2 s after it appears); nothing panics.
2. A GSMTC call that hangs: the UI keeps animating, and a new media thread takes over within ~10 s.
3. Seek drag and line-click seek on an app that can't seek (`canSeek` false): no seek is sent, and the bar doesn't fake progress.
4. Lyrics not found, offline, instrumental, or unsynced only: correct panel message, no bar line, a network failure retries after 60 s, "not found" is never retried.
5. Fast song skipping: stale lyrics results for the old song are dropped (keyed by song).

---

### Task 1: Core logic (`core/src/media.rs`, `core/src/lyrics.rs`, `settings.rs`)
**Produces:**
- **media.rs:**
  - `position_now(position, updated_ago_s, playing, duration) -> f64`: adds elapsed time only while playing and only if 0 < ago < 3600; clamped to 0..duration when duration > 0.
  - `clock(secs) -> String`: `m:ss`, or `h:mm:ss` from 1 h.
  - `remaining(pos, dur) -> String`: `-m:ss`.
  - `bar_title(title, artist, short: bool) -> String`: `"title · artist"` when short.
- **lyrics.rs:**
  - `Line { at: f64 /* -1 = unsynced */, text: String }`.
  - `parse_lrc(&str) -> Vec<Line>`: several stamps per line, empty lines kept, stable sort, cap 2000 lines × 500 chars.
  - `plain_lines(&str)`.
  - `current(lines, now) -> Option<usize>`: lead 0.25 + 0.05 s.
  - `clean_artist(&str)`: cut at " — " and " • ", strip " - Topic".
  - `fold(&str)`: letters and digits, lowercased.
  - `matches(result_title, result_artist, result_dur, title, artist, dur) -> bool`: folded title, or the title with " - "/" ("/" ["/" feat." removed; artist split on feat/ft/&/x/and/,/;, substring allowed when ≥ 3 chars; duration ±10 s when both are known.
  - `skip(title, artist, app, duration, video) -> bool`: true for video, empty fields, title == artist, either equal to app, duration outside 45 s..20 min (0 allowed).
  - `get_url`, `search_url`, `loose_url`: `/api/get?artist_name&track_name&duration`, `/api/search?artist_name&track_name`, `/api/search?q=`.
  - `parse_get(json) -> Option<Found>` and `parse_search(json, title, artist, dur) -> Option<Found>`: synced-first pass.
  - `Found { lines, synced, instrumental }`.
- **settings.rs:** `lyrics.enabled` (default true).
- **weather.rs:** `encode` becomes `pub(crate)` for reuse.
- **Tests:** one test per function above with the mod's values, including multi-stamp LRC, ±10 s boundaries, "feat." splitting, and clock at 59:59 / 1:00:00.
- [ ] Commit `feat(core): media timing and lyrics parsing, matching and urls`.

### Task 2: Workers (`system/http.rs`, `system/media.rs`, `system/lyrics.rs`, `system/mod.rs`)
- **`http.rs`:**
  - `get(url, max_bytes) -> Result<String, HttpError{Network, Status(u16)}>`, moved out of weather.rs.
  - Adds a status check (`WINHTTP_QUERY_STATUS_CODE`).
  - Weather uses it: a non-200 response now reads "Tidak bisa terhubung" instead of "Kota tidak ditemukan".
- **Snapshot:** gains `media: Option<Media>` and `lyrics: LyricsState { Off, Searching, Found(Arc<Found>), NotFound, Instrumental, Offline, Skipped }`.
  - `Media { key, app, title, artist, playing, position, duration, updated: Instant, can_prev, can_toggle, can_next, can_seek, video, cover: Option<Arc<Vec<u8>>> }`
  - `media` stays `Some` for 1.5 s after the session ends, and at least 2 s after it appeared.
- **Commands:** `MediaToggle`, `MediaNext`, `MediaPrev`, `MediaSeek(f64)`.
- **Media thread:**
  - RequestAsync once, then subscribe to CurrentSessionChanged and Properties/Playback/Timeline changed.
  - Handlers only set an `AtomicBool` and wake the loop through a channel.
  - The loop waits up to 1 s; a woken loop debounces 150 ms, then reads.
  - The session is re-subscribed when the current session changes.
  - Heartbeat is an `AtomicU64`. `System` checks it every 2 s (fast loop) and respawns past 10 s.
- **Lyrics thread:**
  - Takes the song key on a channel and drops queued keys older than the latest.
  - Runs the get → search → loose chain (timeouts 2 s, receive 3 s, max 512 KB).
  - Memory cache of 12 songs.
  - Network failure retries after 60 s.
  - Results are written only if the key still matches.
  - User-Agent `IslandDock/0.1`.
- **Probe:** `examples/media_probe.rs` prints the Snapshot `media` and `lyrics` fields for 20 s.
- [ ] Commit `feat(system): media session and lyrics workers`.

### Task 3: Bar items (`bar_window.rs`, `canvas.rs`, new `win/src/cover.rs`)
- **`cover.rs`:**
  - `decode(&Canvas, &[u8]) -> Option<(ID2D1Bitmap, Rgb)>` via WIC: decoder, frame 0, FormatConverter to 32bppPBGRA. Average colour via a 1×1 Fant scaler, with the brightest channel lifted to 255.
  - The bar keeps the last decoded cover by the `Arc` pointer.
  - Canvas adds `image_rounded(bitmap, rect, radius, alpha)`: aspect-fill, using a rounded clip.
- **Media item:**
  - Left of weather.
  - Cover 15 px, radius 4, its left edge at slot + 2.
  - Title Segoe UI Variable Text Normal 12.5, alpha 0.92. Text width clamped 60..150, `title · artist` under 90.
  - Then a play/pause glyph E768/E769 as its own hit target (press squish).
  - Clicking the cover/title opens the Player view; clicking the glyph sends `MediaToggle`.
- **Song change:** the old title rises 10 px and fades while the new one rises in from +10; spring 0.55 s, critical.
- **Lyrics item:** left of the media item.
  - Current line, Segoe UI Variable Text SemiBold 13, alpha 0.95, centred, max 360.
  - Line change: linear 0.3 s, old line up 10 and fading out, new line in from below.
  - Hidden while paused, in an empty line, or with unsynced/no lyrics.
  - Clicking it opens the Lyrics view.
  - Its line timer is the bar's ANIM timer while a transition runs; otherwise a one-shot timer at the next line `(next − now)·1000 + 30` ms, clamped 30..2000.
- **Hover:** both items get hover pills (existing `Hit` variants `Media`, `MediaToggle`, `Lyrics`).
- [ ] Commit `feat(bar): media and lyrics items with song-change animation`.

### Task 4: Media panel (`win/src/media_panel.rs`)
- **Window and motion:** one window, `View::{Player, Lyrics}`. Same morph and close behaviour as `control_panel`, so the shared spring code is factored only if it stays trivial. Width 400, padding 16, radius 16. Background filled with the cover's average colour at alpha 0.20 over the panel BG.
- **Player view:**
  - Cover 96, radius 10. With no cover: Fg 0.1 fill with note glyph E8D6, 26 px, alpha 0.6.
  - Text at cover.right + 14, top + 14, rows of 20:
    - title SemiBold 14, alpha 0.95;
    - artist 12.5, alpha 0.65;
    - app 11, alpha 0.4.
  - Progress bar at cover.bottom + 18 (only if duration > 0): 4 thick, 6 on hover; track Fg 0.18, fill Fg 0.9.
  - Times 4 below, font 11, alpha 0.5: elapsed `m:ss` left, `-m:ss` right.
  - Seek drag: SetCapture, the hit area padded ±8. Only the shown position moves; `MediaSeek` is sent on mouse-up. The panel shows the dragged position until the snapshot catches up (wish 2 s). Only when `can_seek`.
  - Buttons 28 below the bar: prev/next 44 px with an 18 px glyph, play 52 px with a 26 px glyph, gap 18, centred.
    - Hover circle alpha 0.12; press squish 18 %.
    - Disabled glyph alpha 0.3.
    - Glyphs E892 / E768 / E769 / E893.
  - Clicking the cover brings the player app to the front: `ShellExecute shell:AppsFolder\<AUMID>`.
- **Lyrics view:**
  - Header: title SemiBold 13 alpha 0.95 (row 20), artist 11.5 alpha 0.6 (row 18).
  - List 12 below the header, height 330.
  - Lines 15 Normal, wrapping, min height 21; current line Segoe UI Variable Display SemiBold 19, min 26. Gap 10, inset 8.
  - Alpha: past 0.4, upcoming 0.65, hover +0.2 with a pill (Fg 0.07, r 8). An empty line shows "♪".
  - Auto-scroll keeps the current line centred (0.45 s spring). The wheel scrolls 60 px per notch and pauses following for 3 s.
  - Clicking a line seeks to `at + 0.05` (synced lyrics and `can_seek` only).
  - Footer "Lirik dari lrclib.net", 11.5, alpha 0.4.
  - Empty states:
    - "Mencari lirik…"
    - "Lirik dimatikan (lyrics.enabled)"
    - "Lirik hanya dicari untuk lagu (dengan artis, 45 detik–20 menit)"
    - "Tidak bisa terhubung ke lrclib.net"
    - "Instrumental"
    - "Lirik tidak ditemukan"
- **Timers:** 16 ms while animating. Otherwise 1 s while the player is open (progress), and the next-line time while lyrics are open.
- **Exit:** `destroy()` called from `bar_window::run`.
- [ ] Commit `feat(media): media panel with player, seek and live lyrics`.

### Task 5: Verify, deploy, review, results
- **Live test with no sound:** play a generated silent WAV with title/artist tags of a real song (e.g. Queen – Bohemian Rhapsody, 354 s, so lyrics match) in Windows Media Player, then run the probe.
- **Deploy** with one UAC prompt. Drive the elevated island with a script: bar items, Player view, seek drag, Lyrics view, Esc.
- **RAM:** 1 minute.
- **Review:** fresh final review; fix Critical/Important.
- **Results:** `docs/spikes/2026-11-stage-3-results.md`.
