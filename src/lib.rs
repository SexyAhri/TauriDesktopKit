//! Small, independently selectable building blocks for Tauri desktop applications.
#[cfg(feature = "app-info")]
pub mod app_info;
#[cfg(feature = "autostart")]
pub mod autostart;
#[cfg(feature = "diagnostics")]
pub mod diagnostics;
#[cfg(feature = "errors")]
pub mod errors;
#[cfg(feature = "single-instance")]
pub mod instance;
#[cfg(feature = "preferences")]
pub mod preferences;
#[cfg(feature = "tray")]
pub mod tray;
pub mod window;
#[cfg(feature = "window-state")]
pub mod window_state;
