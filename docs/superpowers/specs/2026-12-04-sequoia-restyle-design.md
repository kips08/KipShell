# KipShell: macOS Sequoia look (stage 1)

Date: 2026-12-04. Status: draft for the owner's approval.

## Intent

The owner likes what KipShell does but not how it looks: the bar icons, the dock and the popovers read
as Windows, not macOS. They have been running WacOS (a different macOS-style shell) in its Sequoia
theme because of its look, and want to move back to KipShell for good once KipShell looks the part.
Success: KipShell's bar, dock and popovers look like macOS Sequoia in dark mode, with nothing that
works today lost, and no noticeable cost in RAM or smoothness.

## Goals

1. **Typography: SF Pro everywhere text is drawn** (bar, dock labels, popovers, search, settings,
   notes' D2D text, GDI controls in notes). SF Pro Text below 20 px, SF Pro Display from 20 px,
   weights as macOS uses them (menu bar Medium-ish 13, body Regular 13, secondary 11).
   Fallback, per family, when SF Pro is not available: the current Segoe UI Variable faces.
2. **Icons: SF Symbols** taken from the user-installed SF Pro font (Supplementary Private Use
   Area, U+100000..). One symbol table maps each icon KipShell uses to its SF code point and to
   the current Segoe Fluent Icons code point as the fallback. The fallback is used per icon when
   SF Pro is missing or the code point has no glyph in the installed font (checked once at start).
   Missing variants the font lacks (Wi-Fi strength 1..3 bars) are drawn by KipShell as D2D
   geometry in the SF style (arcs plus dot, dimmed bars).
   Weather emoji become SF weather symbols, rendered monochrome like the macOS menu bar.
3. **Material: live frosted glass (Sequoia, dark).** Each panel (popover, dock shelf, dock label,
   search, tray overflow, window preview) gets a DWM acrylic backdrop window behind it
   (SetWindowCompositionAttribute ACCENT_ENABLE_ACRYLICBLURBEHIND, clipped with a window region
   about 1 px inside the panel's rounded rect), with KipShell's existing layered D2D window on top
   for content, an anti-aliased rim and the shadow. This restores the `Backdrop` window that commit
   b303332 had (removed in 3b1f352 because it looked too frosted for the Tahoe target; for Sequoia
   frosted is the goal). The bar keeps its own acrylic path.
   Rim: 1 px inner white hairline (~0.15 alpha) plus 1 px outer dark hairline (~0.35 alpha); no
   Liquid-Glass refraction ring or sheen (`Canvas::glass_edge` is Tahoe and is replaced for these).
   Glass becomes the default (`appearance.glass` default true). The owner's stored `false` is
   switched to true once, recorded by a hidden marker key `appearance.glassVersion` (like the
   existing `bar.itemsVersion`); after that the owner's choice in Settings sticks (my call).
   Text on glass uses the fixed label alphas from the palette (goal 4); the acrylic tint is dark
   enough for them on any background. The brightness measurement (`glass::text_alpha`, dim layer)
   stays only in the capture fallback; no screen capture runs under live acrylic (my call).
   Fallback when Windows "Transparency effects" is off or the accent call fails: today's static
   capture blur (glass.rs), and below that a solid dark fill.
4. **One Sequoia palette and metric set** in a shared module (core, pure data, tested): label
   colours (primary white 0.85, secondary 0.55, tertiary 0.25), system colours in their dark-mode
   values (blue 10,132,255; red 255,69,58; orange 255,159,10; green 48,209,88; yellow 255,214,10),
   hover/selection fills, radii per surface, shadow parameters. Every surface reads from it instead
   of its own constants (today there are five different reds and four accents).
5. **Surfaces in this stage:** bar, dock (shelf, label, running dot, Start item), every popover
   page (control centre, calendar/notifications, battery, Wi-Fi, sound, media, weather, usage,
   to-do, KipShell menu), search, tray overflow, window preview, and the Settings window's panel
   (material, rim, palette for its toggles/selection/accent; it is draggable, so its acrylic is off
   during a drag). No Tahoe rim remains anywhere. Each keeps its layout, behaviour
   and hit-testing; only drawing changes (fonts, icons, colours, material, radii, shadow).

## Non-goals (this stage)

- Light mode. Windows here is in dark mode and KipShell is dark-only today; Sequoia dark is the
  target. (Builder: keep colours in the palette module so light mode can be added later.)
- Native Win32 context menus (dock right-click, notes), MessageBox confirmations, the Notes window's
  native EDIT/date controls beyond their font, and the Settings window's traffic-light buttons
  (only close exists today). Stage 2.
- Tahoe / Liquid Glass. WacOS-style themes or theme switching.
- Any change to what an item does, which items exist, their order, or settings keys other than
  the glass default and its hidden migration marker.
- Copying anything from WacOS's source or assets (its licence forbids reuse in other projects).
  macOS values come from Apple's public design knowledge and from looking at screenshots.

## Anti-goals

- Shipping, committing or embedding SF Pro / SF Symbols files or rendered images of them. The
  fonts are only read from the user's installed copy at run time. Never hard-depend on them.
- A look that breaks without SF Pro installed (tofu boxes, empty icons). Fallback must be complete.
- More RAM or less smoothness: no GPU D2D device, no WinRT composition; idle working set must stay
  within ~5 MB of today's (~68 MB measured 2026-12-02), animations no slower.
- Losing any existing function, keyboard path, tooltip, or fullscreen/hide behaviour, including the
  stability fixes of f88c8be and the launch/fullscreen fixes before it.

## Constraints

- Rust, `windows` 0.58, GNU toolchain (`tools/cargo.ps1`), software D2D into layered windows
  (canvas.rs). `unsafe` only in island-win with `// SAFETY:` comments. Source-available repo (see LICENSE).
- KipShell runs elevated (scheduled task, same user). Per-user fonts are expected to be visible in
  DirectWrite's system collection there, but unverified: load SF Pro through an explicit
  DirectWrite font set built from the font files in `%LOCALAPPDATA%\Microsoft\Windows\Fonts`
  (and `C:\Windows\Fonts`) when the family is not found by name.
- SF Symbols code points are not stable across SF Pro versions. The table is pinned to the
  installed version ("Version 16.0d18e1"); at start, each mapped code point is checked to have a
  glyph, else that icon falls back. A contact sheet of the installed glyphs exists at
  `<scratchpad>/sf_pua_sheet.png` from the recon (identifications by eye must be verified).
- Accent glass lags while a window is dragged: only apply it to windows that do not move, or turn
  it off during a drag.
- Tests: pure logic (palette, symbol table fallback rules, metrics) in island-core with unit tests;
  visual changes verified with the existing `examples/*_preview` renderers plus screenshots.

## Approaches considered

| | Material | Verdict |
|---|---|---|
| A | Keep static capture blur (today) | Stale behind the dock and video; weaker blur. Fallback only. |
| B | **Acrylic backdrop window under each layered panel** | **Chosen**: live, any radius, keeps AA rim and shadow, ~0 MB, reuses b303332. |
| C | DWM system backdrop on non-layered windows | Fixed 8 px corners, likely solid on never-active windows (bar, dock). |
| D | Windows.UI.Composition host backdrop | Best fidelity, +20-40 MB and a rewrite of every window. |

| | Icons | Verdict |
|---|---|---|
| 1 | **SF Symbols from installed SF Pro, Segoe fallback** | **Chosen by the owner**: exact macOS look; never bundled. |
| 2 | Fluent System Icons (MIT), embedded | Clean licence, close but not identical. |
| 3 | Hand-drawn D2D paths for everything | Most work; only used for gaps (Wi-Fi levels). |

## Decided

- Sequoia, dark mode (owner). SF Symbols with fallback (owner). SF Pro text (owner).
- Live acrylic backdrop windows; glass on by default (my call: the look is the point of the stage).
- Bar keeps its show/hide and colour logic (clear over the wallpaper, caption colour over a
  maximized window); its hard 1 px text shadow is replaced by a soft, low-alpha shadow used only
  when the bar is clear, so text stays legible on bright wallpapers (my call).
- Dock: frosted shelf with radius scaled from the icon size (~18 at 48 px), soft shadow, Sequoia
  tooltip-style label, white running dot as today. Start stays the first item and keeps its
  function; its icon becomes a monochrome rounded "grid" tile in the dock's style instead of the
  blue Windows logo (my call; Finder-like first slot).
- CPU/RAM meter and lyrics stay (they are features the owner uses); they get SF Pro and palette.

## Left to the builder

- Exact SF code point per icon (verify against the glyph sheet), weights and sizes per surface,
  radii and shadow values within the palette module, the D2D drawing of Wi-Fi levels, how the
  backdrop window follows popover open/close animations (move it with each present), and the
  order of work, as long as each step leaves KipShell usable and tested.
