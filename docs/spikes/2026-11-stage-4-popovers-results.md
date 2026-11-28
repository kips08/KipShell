# Stage 4 results — bar popovers, Wi-Fi, macOS hover, dock label

Date: 2026-11-28. Plan: `docs/superpowers/plans/2026-11-28-bar-popovers.md`.
Spec: `docs/superpowers/specs/2026-11-28-bar-popovers-design.md`. Commits 2b9edf3..HEAD on `main`.

## What shipped

- **One shared popover window** (`popover/`): a page per bar item.
  - Opens with a fade and a slight scale (no bounce), closes in 0.18 s.
  - Switching pages slides the window to the new size (0.2 s) and crossfades the contents (0.12 s).
  - Moving onto another item while a popover is open switches to its page, like a macOS menu bar.
  - Pages: Wi-Fi, Sound, Battery, CPU/RAM, Weather, Control Center, Media (player and lyrics).
- **Wi-Fi page:**
  - the radio switch and the network in use;
  - other networks, scanned every 4 s only while the page is open, with wheel scroll;
  - a location-permission row when Windows denies the list.
  - Clicking a network:
    - open networks and saved ones connect at once;
    - a new WPA2/WPA3-Personal network opens a password field (show/hide, Ctrl+V, Enter, Esc, Batal, Sambung);
    - Enterprise networks open the Windows network flyout.
  - "Password salah" on a saved network opens the field for a new password. The saved profile is replaced only after the new password connects; otherwise the old XML is restored.
  - The password lives in a `Secret`: zeroed on drop, never in Debug output, logs or files other than the WLAN profile.
- **Bar:**
  - Wi-Fi, volume and battery are separate items.
  - New Control Center button.
  - Item order from `bar.items` in settings.json.
  - Hover is a 22 px rounded box (radius 5) that fades in over 0.09 s and darkens while pressed; the old squish is gone.
  - The bar fades in over 0.25 s and out over 0.2 s (ease-out); song and lyric changes take 0.3 s ease-out.
- **Weather page:** feels-like, humidity, wind, today's high/low and when it was read.
- **Battery page:** time left when Windows knows it.
- **Dock:**
  - the hovered icon's name in a label above it, following magnification;
  - the label hides on click and while the menu is open;
  - show/hide eased over 0.25/0.2 s instead of a spring.

## Measurements (release build, 1920 px screen, 125 % scale not used: 100 %)

| | Working set | Private |
|---|---|---|
| Fresh start, nothing opened | 44.8 MB | 15.8 MB |
| After the first popover (Control Center) opened and closed | 58.0 MB | 29.8 MB |
| After every page opened and closed once | 56.4 MB | 28.9 MB |
| After dock use, then every page (steady state) | 71.3 MB | 39.6 MB |
| Three more full open/close cycles | 72.1 MB | 40.5 MB |

- The first popover costs about 14 MB private, once. That is its window's own canvas: a D2D factory and software render target. The stage 3 control and media panels each paid the same, so opening both cost two of them.
- Later pages and repeated cycles add under 1 MB: no leak.
- Idle CPU: 0.68 s per minute over 2 minutes with nothing playing (stage 3: 0.78 s). Nothing ticks while the popovers are closed.

## Checked live

- Default order, and a custom `bar.items` (clock in the middle) after a restart.
- The hover box.
- Every page opens.
- Hover-switch Wi-Fi → Sound → Battery → Control Center → CPU/RAM → Weather.
- Password field: typed dots, Sambung disabled under 8 characters, Esc collapses the field, a second Esc closes the popover.
- The chevron closes the popover and opens the tray grid.
- The dock label follows a magnified icon; the context menu hides it.

Screenshots: `img/stage-4-bar.png`, `img/stage-4-bar-hover.png`. The popover screenshots stay out of the repo because they show nearby network names and screen contents.

## Not tested

- A real connect with a password, right or wrong. No passwords were tried on other people's networks, and the user's saved network was not changed. The connect, replace and restore flow is covered by fake-WLAN unit tests.
- IME input in the password field (only plain `WM_CHAR` input was exercised).
- Media ↔ lyrics hover-switch: nothing was playing during the live check.
- The bar fade over a maximized window: only its timing changed.
