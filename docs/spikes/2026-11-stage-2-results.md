# Stage 2 results — quick controls, control center, bar motion

Date: 2026-11-27. Plan: `docs/superpowers/plans/2026-11-27-stage-2-quick-controls.md`.
Commits 1fcd6b3..HEAD on `main`.

## What shipped

- **Bar, right side:** pinned tray icons, weather (colour emoji + temperature), CPU/RAM (two lines), the Wi-Fi · volume · battery % group, and the clock.
  - Clicking the clock opens Windows' calendar and notifications (Win+N).
- **Hover pills:** the logo, the arrow, each tray icon, weather, CPU/RAM, the status group and the clock each get a pill.
  - Pill shape: 20 px tall, fully rounded, foreground at 16 %.
  - Fade: critical spring, 0.16 s.
- **Press squish:** the clicked item shrinks to 0.76× in 0.072 s, then springs back slightly past its normal size over 0.336 s.
- **Control Center:**
  - It grows out of the clicked item: x spring 0.396 s, y spring 0.468 s, contents appear after 45 %. It shrinks back into the item when it closes (0.336 s). The item's pill stays lit while the panel is open.
  - It closes on focus loss, Esc, or a second click on its item.
  - Contents:
    - Wi-Fi and Bluetooth tiles: the circle toggles the radio; the rest of the tile opens the Windows settings page.
    - Brightness slider (WMI) and volume slider. The glyph on the volume slider toggles mute.
    - Sound output list, with a check on the default output.
    - Battery.
    - CPU/RAM graphs covering the last minute.
    - Weather.
    - "Pengaturan Windows lainnya" (opens Win+A).
- **System workers:** three threads.
  - fast: battery, CPU/RAM, volume, outputs;
  - slow: Wi-Fi, radios, brightness;
  - weather: Open-Meteo every 30 min.
  - The UI thread never waits on them.
- **settings.json keys:** `bar.weather`, `bar.usage`, `bar.batteryPercent` (all on by default), `weather.city` (if unset, Windows location is used, rounded to about 1 km).

## Verified on this laptop

- **system_probe matches Windows:**
  - SSID "Kips Iphone" at 91 %, battery %, brightness 100, Bluetooth on;
  - output "Speakers (Realtek(R) Audio)";
  - weather for Jakarta and for the current location.
- **Tested in the elevated, deployed island** (driven by an elevated script):
  - open morph, captured mid-animation and fully open;
  - tile hover;
  - volume drag out and back to the original level (10 % → 9.5 %);
  - output list and back;
  - Esc close, with the pill fading as the panel shrinks.
- **RAM over 1 minute (shortened from 10 at your request):**
  - working set 56.2–56.6 MB, private 32–34 MB;
  - handles flat at about 545 (budget ≤ 60 MB).
- **Tests:** `cargo test --workspace` passes, 89 core + 5 win.

## Found live and fixed

- **WinHTTP timed out on every request** on this network: the IPv6 route (NAT64 on the phone hotspot) is dead. Turned on `WINHTTP_OPTION_IPV6_FAST_FALLBACK`.
- **Windows location could wait indefinitely.** It now has a 10 s limit, as the mod had.

## Final review (fresh reviewer): fixed

1. **A panicking worker spun one CPU core forever.** The receiver Mutex was poisoned, so every restart failed instantly. Fixed: receivers are moved into the threads, and a worker that returns normally ends. Test: `a_worker_is_restarted_after_a_panic_and_ends_when_it_returns`.
2. **The press animation never ended if the button was released off the bar** (16 ms timer forever). Fixed: leaving the bar counts as a release.
3. **Esc during a slider drag left mouse capture on the hidden panel**, so the bar lost its clicks. Fixed: capture is always released on button-up.
4. **The panel position used `clamp`, which panics on a screen narrower than the panel** (the island would quit). Fixed: `panel_left` is pinned to the left edge on narrow screens. Test: `panel_left_stays_on_screen_and_never_panics_on_a_narrow_one`.

## Deferred minors

- A brightness or radio wish can expire (1.5 s / 4 s) before a busy slow thread reports the new value back, so the slider jumps back for a moment.
- An unknown city is looked up again every 5 min. HTTP status codes aren't checked, so a 429/5xx shows as "kota tidak ditemukan" or "data tidak terbaca". The last weather has no stale marker.
- If WlanSvc, Winmgmt or audio isn't ready when the island starts, it is never retried until a restart.
- Listing outputs runs on the same thread as the volume commands. A slow Bluetooth endpoint can make the volume lag (the UI is never blocked).
- Right-click on weather, CPU/RAM or status also opens the panel. Clicking another item while the panel is open closes it instead of moving it. A desktop with no Wi-Fi, no audio and weather off has no item to open the panel from.
- Still open from Stage 1: no runtime proof of ABN_POSCHANGED.
