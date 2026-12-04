//! Pure, testable logic for KipShell. No Win32 calls and no `unsafe` here.

pub mod calendar;
pub mod paths;
pub mod restart_policy;
pub mod taskbar_state;
pub mod tray_protocol;

pub use taskbar_state::{is_taskbar_class, RehideBudget, TaskbarState};
pub mod bar;
pub mod bar_items;
pub mod settings;
pub mod settings_form;
pub mod dock;
pub mod dock_bounce;
pub mod dock_model;
pub mod tray_pins;
pub mod status;
pub mod usage;
pub mod weather;
pub mod wifi;
pub mod motion;
pub mod glass;
pub mod banner;
pub mod control_layout;
pub mod chrome;
pub mod media;
pub mod lyrics;
pub mod lyrics_match;
pub mod media_layout;
pub mod todo;
pub mod search;
pub mod idle;
pub mod focus;
pub mod log;
pub mod sequoia;
pub mod symbols;
pub mod widgets;
