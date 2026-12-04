# Dock: hide only when a window covers it, and a separator with the Recycle Bin

Owner's request (2026-12-04):
1. "The dock is always visible, but hides as soon as a window bumps into it", like the WacOS dock setting, chosen in Settings next to today's always-auto-hide.
2. A separator line in the dock with the Recycle Bin at the right end, like the macOS dock's Trash.

The owner said to decide by my own recommendation. Everything below is my call.

## 1. Dock hide mode

- **Setting:** `dock.hide`, either `"always"` (today's behaviour: hidden until the cursor touches the edge) or `"windows"` (shown while no window covers it).
  - The default is `"windows"`, because that is what the owner asked for.
  - The Settings row sits in Settings > Dock, after "Posisi di layar". It reads "Sembunyikan dock" with the options "Selalu" and "Saat ada jendela".
- **"Covers":** the dock's shelf rect on screen intersects the frame of any window the dock lists.
  - The dock lists windows that are visible, uncloaked, Alt+Tab-type, and not KipShell's own.
  - Minimized windows don't count.
  - The frame is DWM's extended frame bounds, so the invisible resize border doesn't count.
  - A maximized window covers the dock, because the taskbar is hidden and the work area reaches the bottom.
- **Behaviour in "windows" mode:**
  - **Nothing covers the shelf:** the dock slides in and stays.
  - **A window covers it:** the dock hides after the usual hide delay, unless the cursor is on it, a menu is open, or an app is launching.
  - **Revealing a covered dock:** the cursor at the screen edge reveals it, the same as "always" mode.
  - **Fullscreen apps:** the dock never shows for them. A fullscreen window covers the dock anyway, and the reveal keeps its fullscreen check.
- **Cost:** the covered test reads one rect per listed window, on the existing dock tick.
  - The tick now drops to the 100 ms slow rate while the dock just sits shown.
  - It stays fast while the dock animates or the cursor is on or near it.
  - Before this change, any shown dock ticked at 15 ms. A dock that stays shown would have burned CPU.

## 2. Separator and Recycle Bin

- **Last item:** a Recycle Bin item, after a thin separator.
  - The separator is a 1 DIP line at 25% white, the height of an icon. It adds one extra gap on top of the normal gap, as macOS does.
  - Order: Start, pins, running apps, separator, Recycle Bin.
- **Look:** a tile like the Start tile, with SF Symbols `trash` (U+100211) when the bin is empty and `trash.fill` (U+100212) when it has items.
  - The Segoe fallbacks are E74D and E107.
  - The label reads "Tong Sampah". There is no running dot.
- **Click:** a left click opens the Recycle Bin (`shell:RecycleBinFolder`) through Explorer, unelevated, like the app launches.
- **Right-click menu:**
  - "Buka" opens the bin.
  - "Kosongkan Tong Sampah…" calls `SHEmptyRecycleBinW` with Windows' own confirmation dialog, and is greyed out when the bin is empty.
- **Empty/full state:** a background thread polls `SHQueryRecycleBinW` every 3 s and posts a redraw when the state flips.
  - Measured here: the first call took about 600 ms, later calls about 17 ms. That is too slow for the UI thread.
- **Side docks:** the separator turns with the dock's local frame, and the bin sits at the bottom end.

## Not doing

- Dropping files onto the bin to delete them.
- A second separator between pinned and running apps.
- Downloads or folder stacks.
- Reserving screen space (a work area) for a shown dock.
