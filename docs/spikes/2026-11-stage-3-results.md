# Stage 3 results — media and lyrics

Date: 2026-11-27. Plan: `docs/superpowers/plans/2026-11-27-stage-3-media-lyrics.md`.
Commits adf0a48..HEAD on `main`.

## What shipped

- **Media worker (GSMTC):** its own MTA thread, the only code that touches GSMTC.
  - Event handlers only wake the loop. The loop waits for 150 ms of quiet, then reads plain values into the snapshot.
  - It follows the current session and re-subscribes when that session changes.
  - The cover is re-read for 6 s after a song change (some players add it late), capped at 8 MB.
  - The item stays 1.5 s after the session ends, and is shown at least 2 s.
  - A watchdog replaces the thread when its heartbeat stops for 10 s (new generation, new channel).
- **Lyrics worker (lrclib.net):** `/api/get`, then `/api/search`, then a loose search.
  - Timeouts 2 s / 3 s, answers capped at 512 KB.
  - The last 12 songs are cached. When offline it tries again after a minute.
  - An answer is written only while its song is still the one playing.
  - It sends only the title, artist and length. `lyrics.enabled: false` turns it off.
  - Skipped: videos, missing tags, and tracks under 45 s or over 20 min.
- **Shared WinHTTP GET** (`system/http.rs`), used by weather and lyrics, with IPv6 fast fallback.
- **Bar, left of the weather:**
  - Media item: 15 px cover (radius 4), the title ("title · artist" when the title is short) and a play/pause glyph that toggles playback.
  - A new song's title rises in as the old one rises out and fades (0.55 s spring).
  - Lyric line: the synced line being sung, centred, at most 360 px. It changes with a 0.3 s rise, driven by a one-shot timer at the next line, not a polling loop.
  - Hidden while paused, on an empty line, and when the lyrics are unsynced or missing.
- **Media panel:** grows out of the clicked item like the control center; closes on focus loss, Esc, a second click, or when the media session ends.
  - Player view:
    - 96 px cover, or a note placeholder;
    - title, artist and app;
    - progress bar with drag-to-seek, plus elapsed and remaining time;
    - previous / play / next with a hover circle and press squish;
    - clicking the cover brings the player app forward;
    - a lyrics button in the top-right corner.
  - Lyrics view:
    - title and artist header (click to go back to the player);
    - lines that wrap, with the current line larger, kept centred by a 0.45 s spring;
    - the wheel scrolls and pauses following for 3 s;
    - clicking a line seeks to it;
    - the "Lirik dari lrclib.net" footer;
    - an Indonesian message for every empty state.
  - The panel height eases between the two views. The panel background is tinted with the cover's average colour.
  - Clicking the bar's lyric line while the player is open switches the panel to the lyrics view.

## Verified on this laptop

- **media_probe:** used a silent 354 s WAV tagged "Bohemian Rhapsody — Queen", played through a WinRT MediaPlayer.
  - Title, artist, length, controls and position were read.
  - Synced lyrics were found: 56 lines from lrclib.
  - Seek to 100 s and pause both worked.
  - The item is gone about 1.5 s after the player closes.
- **Tested in the elevated, deployed island** (driven by an elevated script):
  - the bar showed the lyric line, the cover placeholder, the title and the pause glyph;
  - the player view opened from the title;
  - hovering the progress bar;
  - switching to the lyrics from the bar's line (current line centred and larger);
  - wheel scroll;
  - Esc to close, with the bar pill cleared.
- **Resources, 1 minute while playing:**
  - working set 55–60 MB, private 26–28 MB, handles steady at about 590;
  - CPU about 1.05 s per minute with media, against 0.78 s without.
- **Tests:** core 111 and win 9 pass.
- **Review fixes** (fresh reviewer): capped event debounce, non-ASCII app ids, watchdog backoff, unelevated cover click, lrclib 429/5xx retried. Redeployed and checked on the bar again.

## Not verified

- A real player's cover art on screen. The test player publishes no thumbnail to GSMTC; the WIC decode and tint are covered by unit tests on an embedded PNG.
- The cover click (focus the player's window, or launch it through Explorer) with real players such as Spotify or Chrome.
- Drag-to-seek and clicking a lyric line in the deployed island (seek itself was verified through the probe).
- A hung GSMTC call that triggers the watchdog (it cannot be forced from outside).
