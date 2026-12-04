# macOS Sequoia look (stage 1) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** KipShell's bar, dock, popovers, search, tray overflow, window preview and Settings panel look like macOS Sequoia (dark): SF Pro text, SF Symbols icons, live frosted glass, one palette; nothing that works today changes.

**Architecture:** Pure data and choice rules go in island-core (palette, symbol table, font choice, settings migration) with unit tests. island-win gets one font resolver, a `Canvas::symbol` draw call, and a restored `glass::Backdrop` acrylic window under each layered panel; then each surface switches its constants and glyphs to the shared ones.

**Tech Stack:** Rust 2021, windows 0.58, software Direct2D + DirectWrite into layered windows, GNU toolchain via `tools/cargo.ps1`.

**Spec:** docs/superpowers/specs/2026-12-04-sequoia-restyle-design.md

## Global Constraints

- Never commit, embed or render-to-file SF Pro / SF Symbols; read only the user's installed copy at run time; every icon and text has a Segoe fallback.
- No GPU D2D device, no WinRT composition. Idle working set within ~5 MB of ~68 MB.
- `unsafe` only in island-win, each block with `// SAFETY:`.
- No change to what any item does, which items exist, order, hit-testing, or settings keys other than `appearance.glass` default and the hidden `appearance.glassVersion`.
- Dark mode only; colours only via `island_core::sequoia`.
- Nothing copied from WacOS source or assets.
- Build/test: `powershell -File tools/cargo.ps1 test` (from `c-rust`), release: `... build --release`.
- Runtime files of the elevated KipShell are read with PowerShell (the Bash tool shows a stale view).

## Review Focus

1. SF Pro absent (other PC, font removed): every icon and text must still render with Segoe, no tofu. → Task 2 test `every_symbol_has_a_segoe_fallback`, Task 3 test `missing_families_fall_back_to_segoe`.
2. SF Pro present but a mapped code point missing in this font version → that one icon falls back. → Task 2 test `a_missing_sf_glyph_falls_back`.
3. Windows "Transparency effects" off or the accent call failing → capture blur, then solid; never an unblurred see-through panel. → Task 4 test `material_falls_back_in_order`.
4. Owner later picks Solid in Settings → it sticks across restarts (migration runs once). → Task 4 test `glass_migration_runs_once`.
5. Popover opening/closing (scale + fade) and dock slide/magnify with the backdrop window → no blurred rectangle left on screen after close or hide. → Task 6/7 manual check steps.

---

### Task 1: Sequoia palette and metrics (core)

**Files:**
- Create: `c-rust/crates/core/src/sequoia.rs`; Modify: `c-rust/crates/core/src/lib.rs` (add `pub mod sequoia;`)

**Interfaces:**
- Produces: `pub mod sequoia` with `pub const` values of type `crate::bar::Rgb` / `f32`:
  `BLUE (10,132,255)`, `RED (255,69,58)`, `ORANGE (255,159,10)`, `GREEN (48,209,88)`, `YELLOW (255,214,10)`, `GRAY (142,142,147)`, `LABEL: f32 = 0.85`, `SECONDARY: f32 = 0.55`, `TERTIARY: f32 = 0.25`, `HOVER: f32 = 0.10`, `PRESSED: f32 = 0.16`, `SELECTION = BLUE`, `PANEL_TINT (30,30,30)` with `PANEL_TINT_ALPHA: f32 = 0.55`, `SOLID_PANEL (36,36,38)`, `RIM_INNER: f32 = 0.15`, `RIM_OUTER: f32 = 0.35`, `RADIUS_MENU: f32 = 10.0`, `RADIUS_POPOVER: f32 = 16.0`, `RADIUS_MODULE: f32 = 12.0`, `RADIUS_TOOLTIP: f32 = 6.0`, `SHADOW_ALPHA: f32 = 0.35`; and `pub fn dock_radius(icon: f32) -> f32` (icon × 0.375, clamped 10..=24: 18 at 48, 12 at 32).

- [ ] **Step 1: Failing tests** in `sequoia.rs`: `dock_radius_scales_with_icon_size` asserting `dock_radius(48.0) == 18.0`, `dock_radius(32.0) == 12.0`, `dock_radius(8.0) == 10.0`, `dock_radius(200.0) == 24.0`; `label_alphas_are_ordered` asserting `LABEL > SECONDARY && SECONDARY > TERTIARY`.
- [ ] **Step 2:** `powershell -File tools/cargo.ps1 test -p island-core sequoia` → FAIL (module missing).
- [ ] **Step 3:** Implement (`dock_radius = (icon * 0.375).clamp(10.0, 24.0)`).
- [ ] **Step 4:** Same command → PASS.
- [ ] **Step 5:** Commit `feat(core): Sequoia palette and metrics`.

### Task 2: Symbol table with fallback (core)

**Files:**
- Create: `c-rust/crates/core/src/symbols.rs`; Modify: `core/src/lib.rs`, `core/src/status.rs` (glyph fns return `Symbol`), callers of `wifi_glyph`/`volume_glyph` in island-win (mechanical: draw via Task 3's `Canvas::symbol`, until then via `Symbol::segoe()`).

**Interfaces:**
- Produces: `#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)] pub enum Symbol` with one variant per icon in the spec's inventory (bar, status, popovers, menu, search, tray overflow, settings panel), incl. `Wifi(u8)` (0..=3 strength), `WifiOff`, `Speaker(u8)` (0..=3), `SpeakerMuted`, weather variants replacing emoji (`Sun, Moon, CloudSun, Cloud, Rain, Drizzle, Snow, Thunder, Fog, Wind`).
  `impl Symbol { pub fn sf(self) -> Option<u32>; pub fn segoe(self) -> char; pub fn drawn(self) -> bool }` (`drawn`: Wi-Fi 1..=2 bars, which the SF font lacks).
  `pub enum Glyph { Sf(char), Segoe(char), Drawn(Symbol) }`; `pub fn pick(sym: Symbol, has_sf: impl Fn(u32) -> bool) -> Glyph`.
  `status::wifi_symbol(connected: bool, signal: u32) -> Symbol`, `status::volume_symbol(level: f32, muted: bool) -> Symbol` (old `*_glyph` kept as `.segoe()` wrappers only if still called).
- SF code points: from the installed font's glyph sheet (`<scratchpad>/sf_pua_sheet.png`, offsets from U+100000 listed in the recon: wifi 0x647, wifi.slash 0x648, speaker 0x2A0, speaker.slash 0x2A2, wave.1..3 0x2A4/0x2A6/0x2A8, bell 0x2D9, bell.slash 0x2DD, moon 0x1B9, bluetooth 0x45B, sun.max 0x1AD, sun.min 0x1AB, gear 0x8CB, play 0x283, pause 0x285, backward 0x289, forward 0x28B, chevrons 0x188-0x18B, checkmark 0x185, xmark 0x184, magnifyingglass 0x2A8?, lock 0x3A0, eye 0x2ED, eye.slash 0x2EF, power 0x1A8, arrow.clockwise 0x148, stopwatch 0x42F, calendar 0x249, trash 0x211, switch.2 0x70A, cpu 0xAE5, memorychip 0xAE6, quote.bubble 0x32E, weather 0x1C2-0x1E5). Each is verified by rendering it (Task 3 Step 5) before relying on it; an unverified one gets `sf: None`.

- [ ] **Step 1: Failing tests:** `every_symbol_has_a_segoe_fallback` (iterate an `ALL: &[Symbol]` const; `segoe()` is in U+E000..=U+F8FF); `a_missing_sf_glyph_falls_back` (`pick(Symbol::Bell, |_| false) == Glyph::Segoe(Symbol::Bell.segoe())`); `present_sf_glyph_is_used` (`pick(Symbol::Bell, |_| true) == Glyph::Sf(char::from_u32(0x100000 + 0x2D9).unwrap())`); `weak_wifi_is_drawn_when_sf_is_there` (`pick(Symbol::Wifi(1), |_| true) == Glyph::Drawn(Symbol::Wifi(1))`, and with `|_| false` → Segoe); `wifi_symbol_maps_signal` (0→`Wifi(0)`, 100→`Wifi(3)`, disconnected→`WifiOff`); `volume_symbol_maps_level` (muted→`SpeakerMuted`, 0.0→`Speaker(0)`, 1.0→`Speaker(3)`).
- [ ] **Step 2:** `... test -p island-core symbols status` → FAIL.
- [ ] **Step 3:** Implement; move existing Segoe code points from status.rs/bar_window.rs/popover/*.rs into `segoe()`.
- [ ] **Step 4:** `... test` (whole workspace) → PASS.
- [ ] **Step 5:** Commit `feat(core): one symbol table with SF Symbols and Segoe fallback`.

### Task 3: Fonts and symbol drawing (win)

**Files:**
- Create: `c-rust/crates/win/src/fonts.rs`; Modify: `win/src/canvas.rs:29-55,150-185,255-270`, `win/src/notes_window/controls.rs:91-98`, `win/src/lib.rs`; core: add `pub fn choose_family<'a>(wanted: &[&'a str], available: impl Fn(&str) -> bool) -> &'a str` to `core/src/sequoia.rs`.

**Interfaces:**
- Consumes: `Symbol`, `Glyph`, `pick` (Task 2).
- Produces: `fonts::text_family() -> &'static str` ("SF Pro Text" else "Segoe UI Variable Text"), `fonts::display_family()` ("SF Pro Display" else "Segoe UI Variable Display"), `fonts::symbol_family() -> Option<&'static str>` ("SF Pro" when it has the PUA glyphs), `fonts::has_sf(cp: u32) -> bool` (cached per code point). Resolution once per process: DirectWrite system collection `FindFamilyName`; if not found, a font set built from `%LOCALAPPDATA%\Microsoft\Windows\Fonts\SF-Pro*.{otf,ttf}` (IDWriteFactory3 `CreateFontSetBuilder` → `CreateFontCollectionFromFontSet`) and that collection is passed to `CreateTextFormat`.
  `Canvas::symbol(&mut self, sym: Symbol, rect: (f32,f32,f32,f32), size: f32, color: Rgb, alpha: f32)` draws Sf / Segoe / Drawn (Wi-Fi arcs: 3 concentric arcs + dot, lit up to strength, the rest at `TERTIARY`).
  `Font` docs/sizes: Text = text family Medium 13; Small Regular 10; Body Regular 13; Value Semibold 11; Title Regular 12.5; Sized Display ≥ 20 px uses display family. `Font::Emoji` stays for anything not migrated.

- [ ] **Step 1: Failing test (core):** `missing_families_fall_back_to_segoe`: `choose_family(&["SF Pro Text","Segoe UI Variable Text"], |_| false) == "Segoe UI Variable Text"` and with `|f| f == "SF Pro Text"` → `"SF Pro Text"`.
- [ ] **Step 2:** run → FAIL. **Step 3:** implement `choose_family` (last entry is the unconditional fallback), then `fonts.rs` and canvas changes. **Step 4:** `... test` → PASS; `... build --release` → OK.
- [ ] **Step 5: Verify rendering:** extend `examples/canvas_preview.rs` with a strip that draws every `Symbol::ALL` via `Canvas::symbol` plus a text sample; run it, look at the PNG; any wrong SF glyph gets its code point fixed or `sf: None`. Run it once with `KIPSHELL_NO_SF=1` (env read by `fonts.rs`, test-only switch) to see the Segoe fallback. Do not commit the PNG.
- [ ] **Step 6:** Commit `feat(win): SF Pro text and SF Symbols with Segoe fallback`.

### Task 4: Live frosted material (win + core)

**Files:**
- Modify: `win/src/glass.rs` (restore `Backdrop` from `git show b303332:c-rust/crates/win/src/glass.rs`: `Backdrop::new() -> Option<Backdrop>`, `place(&mut self, rect, radius, above: HWND)`, `hide(&mut self)`, Drop), `win/src/canvas.rs` (`sequoia_rim`), `core/src/settings.rs`, `core/src/glass.rs`.

**Interfaces:**
- Produces: `glass::Material { Live, Captured, Solid }`; `glass::material() -> Material` (Live when enabled, `EnableTransparency=1` and the accent API resolved; else Captured when enabled; else Solid). `glass::panel(...)` keeps its signature: Live → tint `PANEL_TINT @ PANEL_TINT_ALPHA` + `Canvas::sequoia_rim(shape, radius)` (inner white `RIM_INNER`, outer black `RIM_OUTER`); Captured → today's capture path but with `sequoia_rim` instead of `glass_edge`; Solid → `SOLID_PANEL` + `sequoia_rim`. `glass::text_alpha` returns the fixed alpha unless Captured.
  Core: `island_core::glass::material_order(enabled: bool, transparency: bool, accent: bool) -> Material`-equivalent pure fn (enum lives in core as `GlassMaterial`), `Settings.glass_version: u32` (`appearance.glassVersion`), `pub const GLASS_VERSION: u32 = 1`, `Settings::upgrade_glass(&mut self) -> bool` (sets `glass = true`, `glass_version = GLASS_VERSION` once). Default `glass: true`.
  `Canvas::glass_edge` is deleted when no caller remains (Task 9).

- [ ] **Step 1: Failing tests (core):** `material_falls_back_in_order` (all true → Live; transparency false → Captured; accent false → Captured; enabled false → Solid); `glass_migration_runs_once` (stored `{"appearance.glass": false}` → `upgrade_glass()` true and `glass` true; then `glass=false` saved with version 1 → reload → `upgrade_glass()` false, `glass` stays false); update `glass_is_off_by_default_and_read_from_its_key` → `glass_is_on_by_default_and_read_from_its_key`.
- [ ] **Step 2:** run → FAIL. **Step 3:** implement; call `upgrade_glass()` next to `upgrade_items()` at `win/src/bar_window.rs:1468` (same save rule). **Step 4:** `... test` → PASS.
- [ ] **Step 5:** Commit `feat(glass): live Sequoia frosted material with fallbacks`.

### Task 5: Bar

**Files:** Modify `win/src/bar_window.rs:103-141,280-760`, `win/src/canvas.rs:341-345,592-596` (text shadow).

**Interfaces:** Consumes `Canvas::symbol`, `Symbol`, `sequoia::*`.

- [ ] **Step 1:** Replace every bar glyph constant with `Symbol` and draw with `Canvas::symbol` at 15 px; weather emoji → weather `Symbol` (mapping fn `island_core::weather::symbol(code) -> Symbol` with test `weather_codes_map_to_symbols` covering clear day/night, cloudy, rain, snow, thunder, fog). Badge red → `sequoia::RED`, accent → `BLUE`, deadline colours → `ORANGE`/`RED`. Hover pill alphas → `HOVER`/`PRESSED`.
- [ ] **Step 2:** Text shadow: soft (2 px offset blur approximation: two passes at 0.18 and 0.10 alpha) only when the bar is clear; none on a solid bar.
- [ ] **Step 3:** `... test` → PASS (incl. new weather test written first and seen failing); release build OK; `examples/canvas_preview.rs` bar strip screenshot looked at.
- [ ] **Step 4:** Commit `feat(bar): Sequoia fonts, SF Symbols and colours`.

### Task 6: Dock

**Files:** Modify `win/src/dock_window.rs:41-64,236-320,700-760`.

- [ ] **Step 1:** Shelf: `glass::panel` with radius `sequoia::dock_radius(icon)`; a `glass::Backdrop` owned by the dock state, placed at the shelf's screen rect on each render while `shown > 0`, hidden when parked; soft shadow under the shelf (`Canvas::shadow`, alpha `SHADOW_ALPHA`), shelf window depth grown by the shadow margin if needed.
- [ ] **Step 2:** Label: tooltip style (`PANEL_TINT` solid at 0.9, radius `RADIUS_TOOLTIP`, `sequoia_rim`, text `LABEL`). Start item: rounded grey tile (`GRAY` at 0.35, radius 0.22×icon) with a white 2×2 rounded grid drawn in it; still the first item, same click/right-click.
- [ ] **Step 3:** `... test` → PASS; run `examples/dock_preview.rs`, look at the PNG; check: after hide no blurred rect remains (backdrop hidden), magnify/bounce unchanged.
- [ ] **Step 4:** Commit `feat(dock): Sequoia shelf, label and Start tile`.

### Task 7: Popover host and pages

**Files:** Modify `win/src/popover/mod.rs:47-50,240-250,540-610`, `popover/ui.rs`, `popover/{control,calendar,battery,wifi,sound,media,weather,usage,todo,menu}.rs`, `core/src/control_layout.rs:7-22` (radii only).

- [ ] **Step 1:** Host: `glass::Backdrop` placed at the panel's scaled rounded rect on each present (follows open scale/fade; hidden on close), radius `RADIUS_POPOVER` (Control Center and Calendar keep their larger outer radius 20 → modules `RADIUS_MODULE`); rounded clip instead of the axis-aligned one.
- [ ] **Step 2:** `ui.rs` helpers take colours from `sequoia` (`module` = white 0.06 + `sequoia_rim` inner only, `hover_box` HOVER/PRESSED, `tile` on = BLUE, slider fill white 0.92); glyph consts → `Symbol`; each page swaps glyphs/colours/fonts; menu page drops its coloured icon tiles for plain SF symbols in `SECONDARY`.
- [ ] **Step 3:** Keep every existing popover test green: `... test` → PASS; render each page with `examples/popover_preview.rs` and look at them; adjust spacing only where SF Pro metrics clip text.
- [ ] **Step 4:** Commit `feat(popover): Sequoia material, symbols and palette on every page`.

### Task 8: Search, tray overflow, window preview, Settings panel

**Files:** Modify `win/src/search_window.rs`, `win/src/tray_overflow.rs:31-34`, `win/src/window_preview.rs:31-33`, `win/src/settings_window.rs:33-39,100,188-221,632`, `core/src/settings_form.rs:37-43`.

- [ ] **Step 1:** Each: `glass::panel` + `Backdrop` (Settings: backdrop accent off between WM_ENTERSIZEMOVE and WM_EXITSIZEMOVE, drawn with the Captured path while dragging), `RADIUS_MENU` for tray overflow and window preview, `RADIUS_POPOVER` for search/settings, shadow, palette colours, glyphs → `Symbol`.
- [ ] **Step 2:** `... test` → PASS; `examples/settings_preview.rs` looked at.
- [ ] **Step 3:** Commit `feat(ui): Sequoia look for search, tray overflow, window preview and Settings`.

### Task 9: Cleanup, live check, review

- [ ] **Step 1:** Delete `Canvas::glass_edge` and now-unused Tahoe constants (`DIM`, refraction), grep for leftover local colour constants (`Rgb(255, 105, 97)`, `Rgb(76, 160, 255)`, `Rgb(100, 170, 255)`, `0xE9E9`-style glyph literals) and move them to `sequoia`/`Symbol`.
- [ ] **Step 2:** `... test` → PASS; `... build --release` → OK, no warnings.
- [ ] **Step 3:** Live check (announce to the owner first; WacOS must be stopped for it and restarted after): run the release `kipshell.exe` directly (not the task), screenshot bar, dock reveal, Control Center, Calendar, search; measure idle working set (target ≤ ~73 MB); quit cleanly; confirm the taskbar is back; restart WacOS.
- [ ] **Step 4:** Final whole-branch review by a fresh reviewer; fix Critical/Important with a failing test first.
- [ ] **Step 5:** Commit `chore(ui): drop Tahoe edge and stray colours`.
