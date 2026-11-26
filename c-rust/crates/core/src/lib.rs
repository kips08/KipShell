//! Pure, testable logic for Island Dock. No Win32 calls and no `unsafe` here.

pub mod paths;
pub mod restart_policy;
pub mod taskbar_state;
pub mod tray_protocol;

pub use taskbar_state::TaskbarState;
pub mod bar;
pub mod settings;
pub mod dock;
pub mod dock_model;
pub mod tray_pins;
