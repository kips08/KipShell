# KipShell

A native Windows 11 shell (Rust, Direct2D) that gives one person's laptop a macOS-style top bar,
popovers, Control Center and dock, replacing the Windhawk "Mac Island & Dock" mod.

## Who and where

- The owner, daily, on a 1920×1080 laptop panel at 125 %: glanced at all day, opened for a few
  seconds at a time. (Inferred from the conversation, not interviewed.)
- Language: Indonesian UI copy.

## Mode

Operate. Every surface is a quick task: read the time, flip a toggle, drag a slider, pick a day.
Scanability and familiar macOS patterns outrank expression.

## Pinned direction

- macOS look and motion, currently macOS 26 "Tahoe": Liquid Glass panels (clear, specular rim),
  Control Center grid, Notification Center style calendar from the clock.
- Two appearances, chosen in Settings: Solid (dark panels) and Kaca blur (Liquid Glass).
- Motion smooth but light on CPU and RAM.
- Calendar weeks start on Monday.

## Constraints

- No copying from WacOS (source-available licence): ideas only.
- Windows notifications are not read (needs package identity); the panel links to Windows' own.
