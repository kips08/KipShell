# Bar Popovers, macOS Motion and Dock Label — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use `- [ ]`.

**Goal:** Every bar item gets a macOS-style hover and its own popover in one shared popover window. Motion is time-based with no bounce. Wi-Fi can scan and connect, with a password field. Item order comes from `bar.items`. The dock gets a hover name label.

**Architecture:**
- Pure logic in `island-core`:
  - `motion.rs` gains a time-based `Tween` and the popover curves.
  - New `bar_items.rs` parses the item order.
  - New `wifi.rs` merges networks, builds profile XML and holds the password `Secret`.
  - `weather.rs` gains the extra values.
- One new window module, `win/src/popover/`:
  - `mod.rs`: window, motion, page switching.
  - `ui.rs`: shared drawing helpers.
  - One file per page.
- `control_panel.rs` and `media_panel.rs` become pages and their window and motion code is deleted.
- The bar and the dock only change drawing, hit handling and timings.

**Tech Stack:** Rust (GNU), windows 0.58, Direct2D layered windows, WlanAPI.

**Spec:** `docs/superpowers/specs/2026-11-28-bar-popovers-design.md` (Indonesian). Main spec `docs/superpowers/specs/2026-11-26-island-dock-design.md` still binds.

**Test command (all tasks, from the repo root):** `powershell.exe -NoProfile -File tools/cargo.ps1 test --workspace` → all pass. Build the release exe with `cargo build --release` on the whole workspace, never `-p island-win` alone.

## Global Constraints

**Code rules**
- `unsafe` only in `island-win`, each block with `// SAFETY:`.
- Wndprocs wrapped in `catch_unwind`.
- No `RefCell` borrow held across calls that can pump messages.
- System work happens on worker threads. The UI thread never waits on Wi-Fi.

**Motion**
- No springs and no squish anywhere on the bar, in popovers or in dock show/hide. Every animation is a time curve.
- Hover: rounded rectangle, radius 5, height 22, bar text colour at alpha 0.18. Linear fade 0.09 s. Pressed alpha 0.26.
- Popover open: opacity 0→1 over 0.22 s ease-out cubic, and scale 0.94→1 over 0.32 s ease-out quint. The scale origin is the top centre.
- Popover close: opacity →0 and scale →0.97, 0.18 s ease-out cubic.
- Page switch: position and size move over 0.2 s ease-out cubic, with a 0.12 s content crossfade.
- Song title change: 0.3 s ease-out cubic. Lyric line change: 0.3 s ease-out cubic.
- Bar and dock: appear 0.25 s, disappear 0.2 s, both ease-out cubic.

**Resources and settings**
- At most +5 MB RAM over today. No timer runs while every popover is closed and nothing animates. One popover window and one canvas.
- `bar.items` is read at startup only.

**Privacy**
- The Wi-Fi password never reaches logs, files other than the WLAN profile, error text or `Debug` output.
- The password buffer is zeroed when dropped.
- A user's existing profile is never deleted. It is replaced only after a new password has connected. If that fails, the saved XML is restored as it was.

**UI**
- All UI text in Indonesian.

## Review Focus

1. **Wrong password, saved network:** a saved network whose password changed shows the password field. On failure, the original profile XML, with its original all-user or per-user scope, is back byte-for-byte. Task 5 test `restore_puts_back_the_saved_profile`, run against a fake WLAN.
2. **Location permission denied:** a denied list shows the location row, not an empty list and not a stuck "Menyambung…". Task 5 `access_denied_maps_to_denied`.
3. **Fast hovering across items while a popover is open:** no flicker. Crossfades restart from the current value, and the window never shows two pages at full alpha. Task 1 `retarget_starts_from_current_value`.
4. **The open item disappears (media stops) or the monitor/DPI changes while a popover is open:** the popover closes and nothing panics. Covered in Task 10's live checks.
5. **Password field input:** paste of text over 63 characters, non-ASCII and empty input. "Sambung" is disabled outside 8..63 bytes for WPA2/WPA3, and nothing panics on multibyte characters. Task 3 `password_length_rules`.

---

### Task 1: Time-based motion (`core/src/motion.rs`)
**Produces:**
- `ease_out_cubic(u)`, which already exists, plus `ease_out_quint(u)` and `linear(u)`. All are `fn(f32) -> f32` and clamp `u` to 0..1.
- `pub struct Tween { from: f32, to: f32, start: Instant, seconds: f32, ease: fn(f32) -> f32 }`:
  - `Tween::rest(v) -> Tween`: already done.
  - `value(now) -> f32`.
  - `done(now) -> bool`.
  - `to(&mut self, target, seconds, ease, now)`: no-op when `target == self.to`; otherwise `from` becomes the current value.
- `pub fn pop_open(t: f32) -> (f32, f32)`: (opacity, scale) at `t` seconds after opening, using the open curves above.
- `pub fn pop_close(t: f32, from: (f32, f32)) -> (f32, f32)`: from the values at close time to (0, 0.97) over 0.18 s.
- Constants:

  | Constant | Value |
  |---|---|
  | `HOVER_FADE` | 0.09 |
  | `HOVER_ALPHA` | 0.18 |
  | `PRESS_ALPHA` | 0.26 |
  | `OPEN_FADE` | 0.22 |
  | `OPEN_SCALE` | 0.32 |
  | `CLOSE` | 0.18 |
  | `SWITCH` | 0.2 |
  | `CROSSFADE` | 0.12 |
  | `TEXT_CHANGE` | 0.3 |
  | `APPEAR` | 0.25 |
  | `DISAPPEAR` | 0.2 |

- `press_amount`, `press_scale`, `HOVER_SECONDS`, `PRESS_*` and `settle` stay until their last caller is gone. The task that removes the last caller deletes them.

- [ ] Tests:
  - `tween_reaches_target_exactly_at_its_duration`
  - `retarget_starts_from_current_value`: halfway through 0→1, retarget to 0 starts at the halfway value.
  - `same_target_does_not_restart`
  - `pop_open_ends_at_one_and_never_overshoots`: sample every 1 ms; opacity and scale stay ≤ 1 and are monotonic.
  - `pop_close_reaches_zero_at_018`
- [ ] Watch them fail, implement, then run the suite green. Commit `feat(core): time-based tween and popover curves`.

### Task 2: Item order (`core/src/bar_items.rs`, `settings.rs`)
**Produces:**
- `#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)] pub enum ItemId { Tray, Lyrics, Media, Weather, Usage, Wifi, Volume, Battery, ControlCenter, Clock }`, with `ItemId::parse(&str) -> Option<ItemId>` for ids `tray lyrics media weather usage wifi volume battery controlCenter clock`.
- `pub const DEFAULT_ITEMS: [ItemId; 10]` in the spec's default order.
- `pub fn items(list: Option<&[String]>, weather: bool, usage: bool) -> Vec<ItemId>`, left to right:
  - `None` gives the default order.
  - Unknown ids are dropped, and only the first of each duplicate is kept.
  - `weather == false` removes Weather and `usage == false` removes Usage, even if they are listed.
  - An empty list gives an empty result.
- `Settings.items: Option<Vec<String>>` under `#[serde(rename = "bar.items")]`. A corrupt value falls back to defaults for the whole file, as today.

- [ ] Tests:
  - `default_order_when_missing`
  - `unknown_and_duplicate_ids`: `["clock","bogus","clock","wifi"]` → `[Clock, Wifi]`.
  - `legacy_flags_still_hide`
  - `empty_list_shows_nothing`
  - `settings_reads_bar_items`
- [ ] Commit `feat(core): bar.items order setting`.

### Task 3: Wi-Fi model (`core/src/wifi.rs`)
**Produces:**
- `pub enum Security { Open, Personal, Enterprise }`.
- `pub struct Network { ssid: String, signal: u32, security: Security, profile: Option<String>, connected: bool }`.
  - `ssid` is the raw-bytes SSID as lossy UTF-8.
  - An empty SSID means a hidden network and is dropped by `merge`.
- `pub fn merge(raw: Vec<Network>) -> Vec<Network>`:
  - One row per SSID, keeping the highest signal, any `profile`, and `connected` if any copy has it.
  - Sorted: connected first, then signal descending, then SSID.
- `pub struct Secret(Vec<u8>)`:
  - `Debug` prints `Secret(***)`.
  - `Drop` fills with 0 and passes the buffer through `std::hint::black_box`.
  - `Secret::new(String)` and `as_str()`.
  - No `Clone` and no `Display`.
- `pub fn password_ok(security: Security, pw: &str) -> bool`: Personal needs 8..=63 bytes, Open needs empty.
- `pub fn profile_xml(ssid: &str, security: Security, sae: bool, pw: Option<&Secret>) -> Option<String>`: a WLANProfile v1 document.
  - Fields: `name` = SSID, `SSIDConfig/SSID/hex` = SSID bytes as uppercase hex, `connectionMode` auto, `MSM/security`.
  - Open: authentication open, encryption none.
  - Personal: WPA2PSK/AES, or WPA3SAE/AES when `sae`, with `sharedKey` (`keyType` passPhrase, `protected` false, `keyMaterial` = pw).
  - Text is XML-escaped (`& < > " '`).
  - Enterprise gives `None`.
- `Network` also carries `sae: bool`.
- `pub enum ConnectState { Connecting, WrongPassword, Failed, Connected }`.

- [ ] Tests:
  - `merge_keeps_best_signal_and_orders_connected_first`
  - `hidden_ssids_are_dropped`
  - `secret_debug_hides_text`
  - `password_length_rules`: 7 and 64 ASCII rejected; 63 bytes of multibyte characters accepted; 64 bytes of multibyte characters rejected.
  - `profile_xml_escapes_and_hexes`: SSID `a&b<"` gives escaped `name` and hex `61263C2262`.
  - `enterprise_has_no_profile`
- [ ] Commit `feat(core): wifi network model and profile xml`.

### Task 4: Weather details (`core/src/weather.rs`)
**Produces:**
- `Weather` gains:
  - `feels_c: Option<f32>`, `humidity: Option<u8>`, `wind_kmh: Option<f32>`, `high_c: Option<f32>`, `low_c: Option<f32>`
  - `updated: String`: "HH.MM", taken from `current.time`.
- `forecast_url` adds:
  - `apparent_temperature,relative_humidity_2m,wind_speed_10m` to `current`
  - `&daily=temperature_2m_max,temperature_2m_min&forecast_days=1`
- `parse_forecast` reads the new fields. A missing new field becomes `None`, so the request still parses with only the old fields.

- [ ] Tests:
  - `parse_reads_details`, using a real-shaped JSON sample.
  - `parse_without_details_still_works`, which is the existing sample.
  - Update the existing URL test.
- [ ] Commit `feat(core): weather details for the popover`.

### Task 5: Wi-Fi and battery workers (`win/src/system/wifi.rs`, `system/mod.rs`)
**Produces:**

*`Wlan` (in `wifi.rs`)*
- `scan(&self)`: `WlanScan` on the first interface.
- `networks(&self) -> Result<Vec<Network>, ListError>`, where `ListError` is `Denied | Other`:
  - Calls `WlanGetAvailableNetworkList(flags 0)`.
  - Maps `dot11DefaultAuthAlgorithm`:
    - `RSNA_PSK` → Personal
    - `WPA3_SAE` → Personal with sae
    - `80211_OPEN` with `!bSecurityEnabled` → Open
    - anything else → Enterprise
  - `profile` comes from `WLAN_AVAILABLE_NETWORK_HAS_PROFILE` plus `strProfileName`.
  - `connected` comes from `WLAN_AVAILABLE_NETWORK_CONNECTED`.
  - `ERROR_ACCESS_DENIED` (5) → `Denied`.
- `profile(&self, name) -> Option<(String /*xml, key protected*/, u32 /*flags*/)>`.
- `set_profile(&self, xml, flags) -> Result<(), u32>`.
- `delete_profile(&self, name)`.
- `connect(&self, profile_name) -> Result<(), u32>`: `wlan_connection_mode_profile`.
- `state(&self) -> Option<Wifi>`: the existing `read`.

*Connect flow*
- A trait `WlanOps` covers the six calls above so the flow can run against a fake in tests.
- The flow is `fn connect_flow(ops: &impl WlanOps, net: &Network, pw: Option<Secret>, wait: impl Fn() -> Outcome) -> ConnectState`:
  - Known network without a password: `connect(profile)`.
  - New network: `set_profile(xml, WLAN_PROFILE_USER)` then `connect`. On failure, delete that new profile.
  - Known network with a new password:
    1. Save `profile(name)` with its flags.
    2. Write new XML with the same flags, then `connect`.
    3. On failure, `set_profile(saved_xml, saved_flags)`.
  - `wait` returns `Connected | WrongPassword | Failed`. In production it is a `WlanRegisterNotification` (ACM) channel with a 15 s deadline.
  - `WrongPassword` reason codes: `WLAN_REASON_CODE_MSMSEC_PSK_MISMATCH_SUSPECTED` and `WLAN_REASON_CODE_MSMSEC_AUTH_START_TIMEOUT`, read from the windows crate.
  - Any other failure, or the timeout, gives `Failed`.
- The flow runs on a short-lived thread spawned per attempt, so the slow loop is not blocked for 15 s. A new attempt while one runs replaces the shown state. The older thread's result is dropped by an attempt counter, the same pattern as the media generation.

*Snapshot and Command*
- `Snapshot` gains:
  - `networks: Option<Result<Vec<Network>, ListError>>`: `None` = never listed.
  - `connect: Option<(String /*ssid*/, ConnectState)>`.
  - `battery_secs: Option<u32>`: from `BatteryLifeTime`; `None` when it is `u32::MAX`.
- `Command` gains:
  - `WifiList(bool)`: the Wi-Fi page opened or closed. While open, the slow loop scans and lists every 4 s.
  - `WifiConnect(String /*ssid*/, Option<Secret>)`.
- `Command` derives `Debug` and `PartialEq` today. `Secret` therefore gets a `PartialEq` that always returns false, so `coalesce` never merges connects. `Clone` is removed from `Command` if nothing needs it; check the callers.

- [ ] Tests (win crate, fake `WlanOps`):
  - `new_network_failure_deletes_only_the_new_profile`
  - `restore_puts_back_the_saved_profile`: same XML, same flags.
  - `known_network_connects_without_touching_profiles`
  - `access_denied_maps_to_denied`: a pure mapping fn `list_error(code: u32)`.
- [ ] Probe `examples/wifi_probe.rs`: prints the merged list once after a scan. It never connects.
- [ ] Run the probe once and check the output looks like the real networks nearby, then commit `feat(system): wifi scan and connect, battery time`.

### Task 6: Popover window and Control Center page (`win/src/popover/{mod.rs,ui.rs,control.rs}`; delete `control_panel.rs`)
**Produces:**
- `pub enum PageId { Wifi, Sound, Battery, Usage, Weather, Control, Media(media_panel::View) }`. The media View moves into `popover/media.rs` in Task 7.
- `trait Page`, with every rect in page DIP:
  - `width() -> f32`
  - `height(&Snapshot) -> f32`
  - `draw(&mut self, ui: &mut Ui, v: &Snapshot)`
  - `hover(&mut self, pt: Option<(f32, f32)>) -> bool`
  - `down(&mut self, pt) -> bool`: true takes mouse capture.
  - `drag(&mut self, pt)`
  - `up(&mut self, pt, v: &Snapshot) -> Action`
  - `wheel(&mut self, pt, delta) -> bool`
  - `key(&mut self, vk: u32) -> bool`
  - `char(&mut self, c: char) -> bool`
  - `busy(&self, now) -> bool`: the page still animates.
  - `opened(&mut self, send: fn(Command))` and `closed(&mut self, send: fn(Command))`
- `Action` is `None | Close | Uri(&'static str) | QuickSettings | Run(String)`.
- `Ui` is a struct holding the canvas, scale, page origin, content alpha and `send`. `ui.rs` holds the helpers moved from `control_panel.rs`: `card`, `label`, `two_lines`, `tile`, `slider`, `graph`, and hover drawn as hover A (radius 5 inside pages too, alpha 0.18, linear 0.09 s Tween per spot).
- Public API, replacing `control_panel::{toggle, update, destroy}`:
  - `popover::toggle(page, slot, bar_bottom, screen, scale, snap, send, on_close) -> bool`
  - `popover::switch(page, slot) -> bool`: no-op when closed or already on that page.
  - `popover::open_page() -> Option<PageId>`
  - `popover::close()`
  - `popover::update(snap)`
  - `popover::destroy()`
- Motion uses Task 1 only:
  - The window rect is the final popover rect. Opacity goes to `present`; scale uses `canvas.scale_around(top_centre, k)`.
  - On switch, the window rect tweens and the old page is drawn at `1-u` over the new one at `u`.
  - Closing on `WA_INACTIVE`, Esc and a second click is kept from `control_panel.rs`.
- `control.rs` is the old panel's sections and devices view behind `Page`, width 340. Its springs become Tweens.
- The bar calls `popover::toggle(PageId::Control, …)` where it called `control_panel::toggle`. Weather, Usage and Status still open Control until Task 10.

- [ ] Tests (core, pure):
  - `popover_left_stays_on_screen`: reuses `panel_left`.
  - `switch_rect_interpolates`: a `lerp_rect(a, b, u)` added to `control_layout.rs`.
- [ ] Release build, deploy, and check live:
  - Control Center opens with the new motion.
  - Sliders, tiles and the output list work.
  - Esc and clicking outside close it.
- [ ] Commit `refactor(ui): shared popover window, control center as a page`.

### Task 7: Media page (`win/src/popover/media.rs`; delete `media_panel.rs`)
- Port the Player and Lyrics views behind `Page`, width 400.
- Remove the button and cover squish. Buttons use hover A with pressed alpha 0.26.
- `HEIGHT_SECONDS` and `SCROLL_SECONDS` springs become Tweens: height 0.2 s ease-out cubic, scroll 0.3 s ease-out cubic.
- Player ↔ Lyrics, from the in-page toggle or from the bar's media/lyrics items, is a 0.12 s crossfade inside the page with no window slide. `popover::switch(Media(v))` while on a Media page calls the page's own view change.
- The `LIVE` timer (seek bar and lyric follow) stays, armed only while the page is open and playing.
- `activate()` keeps its focus-then-Explorer fallback.
- Delete `press_amount`, `press_scale`, `settle`, `HOVER_SECONDS` and `PRESS_*` from core if no callers remain (the dock uses its own `follow`). Delete their tests with them.
- [ ] Live check: player, seek drag, wheel scroll, line click, Esc, and Player↔Lyrics crossfade.
- [ ] Suite green. Commit `refactor(ui): media panel as a popover page, no squish`.

### Task 8: Sound, battery, CPU/RAM and weather pages (`popover/{sound,battery,usage,weather}.rs`)

| Page | Width | Contents |
|---|---|---|
| Sound | 300 | Volume slider with a mute glyph button. Output list with a check mark: same `SetVolume`/`ToggleMute`/`SetOutput` commands and same `Wish` overlay as Control. Link "Pengaturan suara…" → `ms-settings:sound`. |
| Battery | 260 | Large percent. Status: "Mengisi daya", "Terisi penuh", or "Sisa ±h j m mnt" from `battery_secs`. Link "Pengaturan baterai…" → `ms-settings:batterysaver`. |
| CPU/RAM | 300 | Two `graph`s with current values. Link "Buka Task Manager" → `Action::Run("taskmgr.exe")`. |
| Weather | 300 | Emoji, temperature, `label(code)`, place. Then rows "Terasa", "Kelembapan", "Angin", "Tertinggi / terendah"; a row whose value is `None` is hidden. "Diperbarui HH.MM". When the weather is not Ready, its existing error text. |

- Layout rects for each page are pure fns in `core/src/control_layout.rs` (`sound_page(outputs)`, `battery_page()`, `usage_page()`, `weather_page(rows)`), each returning rects and a height.
- [ ] One test per layout fn: height grows with rows, and nothing overlaps.
- [ ] Commit `feat(ui): sound, battery, cpu/ram and weather popovers`.

### Task 9: Wi-Fi page (`popover/wifi.rs`)
- Width 300. Header "Wi-Fi" with an on/off switch (`SetWifi`).
- Current network row: SSID, signal glyph `wifi_glyph`, lock glyph when not Open, check mark.
- "Jaringan lain": up to 8 rows visible, with wheel scroll (Tween 0.3 s).
- When `networks` is `Some(Err(Denied))`, one row "Nyalakan akses lokasi untuk melihat jaringan" → `ms-settings:privacy-location`.
- When `networks` is `None`, a "Mencari…" row.
- Clicking a row:
  - Open network, or one with a profile → `WifiConnect(ssid, None)`.
  - Personal network without a profile → the row expands (height Tween 0.2 s) into a password field with show/hide, a "Sambung" button and Batal:
    - Typing goes through `char()`.
    - Backspace, Enter (connect when `password_ok`) and Esc (collapse; a second Esc closes the popover) go through `key()`.
    - Ctrl+V reads `CF_UNICODETEXT` in `ui.rs`: `clipboard_text() -> Option<String>`, newlines stripped.
  - Enterprise → `ms-availablenetworks:`.
- A known network's connect result of `WrongPassword` expands the same field for that row.
- The field's text lives in a `Secret`. It is moved into the command on connect, and dropped, which zeroes it, on collapse or close.
- Status text per row from `snap.connect`: "Menyambung…", "Password salah", "Tidak bisa tersambung".
- Link "Pengaturan Wi-Fi…" → `ms-settings:network-wifi`.
- `opened` sends `WifiList(true)`; `closed` sends `WifiList(false)` and drops the field.
- Row and field rects come from a pure `wifi_page(rows, expanded: Option<usize>, scroll) -> (Vec<Rect>, Option<Rect>, f32)` in `control_layout.rs`.
- [ ] Tests:
  - `wifi_rows_scroll_and_expand`
  - `location_row_when_denied`: layout with the single row.
- [ ] Live check on the real machine:
  - The list fills and matches the probe.
  - A wrong password shows "Password salah", and `netsh wlan show profiles` is unchanged afterwards.
  - Clicking the current network does nothing harmful.
  - Do not test a real password change on the user's own saved network.
- [ ] Commit `feat(ui): wifi popover with scan, connect and password field`.

### Task 10: Bar items, order, hover and timings (`bar_window.rs`, `canvas.rs` if needed)

*Items and order*
- `Hit` drops `Status` and gains `Wifi`, `Volume`, `Battery` and `ControlCenter`.
- `render` walks `items(…)` from Task 2 right to left. Each `ItemId` draws its existing piece:
  - Tray draws the pinned icons plus the chevron.
  - Battery draws its glyph plus the percent text when `battery_percent`.
  - ControlCenter is a new glyph item, `\u{E9E9}` (builder may pick another Fluent "settings/toggles" glyph).
- An item with nothing to show (no battery, no media, no lyric line) takes no room.

*Hover and press*
- The pill becomes hover A: `canvas.rounded`, radius 5, height 22, `HOVER_ALPHA`, with a per-hit linear Tween over 0.09 s.
- While pressed, the alpha is `PRESS_ALPHA`.
- Remove `scale_around` from `begin_item`, and remove `press`'s squish.

*Popover routing*

| Hit | Page |
|---|---|
| Wifi | Wifi |
| Volume | Sound |
| Battery | Battery |
| Usage | Usage |
| Weather | Weather |
| ControlCenter | Control |
| Media | Media(Player) |
| Lyrics | Media(Lyrics) |

- Clock, Logo, Tray and the chevron keep their actions. While a popover is open, clicking one of them calls `popover::close()` first.
- Hover switch: in `WM_MOUSEMOVE`, when `popover::open_page()` is `Some` and the new hit has a page different from the open one, call `popover::switch(page, slot)` and set `panel_origin`. Hits without a page change nothing.
- `MSG_PANEL_CLOSED` and `MSG_MEDIA_CLOSED` merge into one `MSG_POPOVER_CLOSED`.
- When the open item disappears from `items` after a snapshot (media gone), call `popover::close()`.

*Timings*
- Bar opacity: a Tween with 0.25 s in and 0.2 s out, ease-out cubic, replacing `Spring` with `APPEAR_SECONDS`/`DISAPPEAR_SECONDS`/`DAMPING`.
- `title_in`: a Tween over 0.3 s ease-out cubic.
- Lyric change: the existing 0.3 s, now eased with ease-out cubic.

- [ ] Tests (pure):
  - `items` covers ordering, from Task 2.
  - Add `page_for(hit)` as a pure fn on `ItemId` in core: `ItemId::page() -> Option<…>`. To keep core free of win types, return a core `PageKind` enum that the win crate maps to `PageId`.
  - Test `clock_tray_have_no_page`.
- [ ] Release build, deploy, and check live with screenshots:
  - Default order, and a custom `bar.items` after a restart.
  - Hover look.
  - Every popover opens.
  - Hover-switch between Wi-Fi → Sound → Battery, and Media ↔ Lyrics.
  - Chevron closes the popover and opens the overflow.
  - Bar appear/hide over a maximized window.
- [ ] Commit `feat(bar): separate status items, control center, bar.items order, macOS hover`.

### Task 11: Dock label and eased show/hide (`core/src/dock.rs`, `win/src/dock_window.rs`)
- `pub fn label_box(icon_center: f32, icon_top: f32, text_w: f32, win_w: f32, pad: f32, h: f32, gap: f32) -> (f32, f32, f32, f32)`: a pill centred above the icon, clamped inside `0..win_w`.
- The window grows upward by the label room: label height 22 + gap 6 DIP. Update `window_height`.
- The label shows the hovered icon's `item_name`:
  - Fade in over 0.09 s linear when hover starts.
  - Text swaps instantly when the hovered icon changes.
  - Fade out over 0.09 s when the cursor leaves, on click, and while the context menu is open.
- Show/hide uses `spring_out`, replaced by ease-out cubic: 0.25 s in, 0.2 s out (`SHOW_MS`/`HIDE_MS` become 250/200). Delete `spring_out` if it is unused.
- Magnification (`magnify`, `follow`) and `bounce` are unchanged.
- [ ] Tests:
  - `label_box_centres_and_clamps`: icon at the left edge and at the right edge.
- [ ] Live check: the label follows a magnified icon, and the context menu hides it.
- [ ] Commit `feat(dock): hover name label and eased show/hide`.

### Task 12: Verify, measure, document
- Release build and deploy with the elevated script.
- Measure RAM before and after with all popovers closed. Then measure after opening each popover and closing it again; the allowed growth is ≤ +5 MB.
- Confirm no timer ticks while idle: CPU seconds per minute is no higher than the stage 3 figure.
- Write `docs/spikes/2026-11-stage-4-popovers-results.md`: measurements, screenshots list, rulings, what was not tested (IME input, a real password change on a saved network).
- [ ] Commit `docs: stage 4 popover results`.
