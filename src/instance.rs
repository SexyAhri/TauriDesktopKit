//! Register the official single-instance plugin before other plugins.

use tauri::{AppHandle, Builder, Runtime};

/// Start a builder with the single-instance plugin installed first.
/// The application owns the activation policy, including any lazy panel
/// creation and the handling of arguments from the second invocation.
pub fn builder<R, F>(on_relaunch: F) -> Builder<R>
where
    R: Runtime,
    F: FnMut(&AppHandle<R>, Vec<String>, String) + Send + Sync + 'static,
{
    Builder::<R>::new().plugin(tauri_plugin_single_instance::init(on_relaunch))
}
