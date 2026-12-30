//! Small, independently selectable building blocks for Tauri desktop applications.
#[cfg(feature = "single-instance")]
pub mod instance;
#[cfg(feature = "preferences")]
pub mod preferences;
#[cfg(feature = "tray")]
pub mod tray;
pub mod window;
#[cfg(feature = "window-state")]
pub mod window_state;
