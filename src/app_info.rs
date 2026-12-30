//! Metadata of the running product, independent of the kit's crate version.
use serde::Serialize;
use tauri::{AppHandle, Runtime};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub identifier: String,
    pub platform: &'static str,
    pub arch: &'static str,
    pub tauri_version: &'static str,
    pub debug: bool,
}

impl AppInfo {
    /// Reads the host's metadata. No paths, environment variables or account data.
    pub fn read<R: Runtime>(app: &AppHandle<R>) -> Self {
        Self {
            name: app.package_info().name.clone(),
            version: app.package_info().version.to_string(),
            identifier: app.config().identifier.clone(),
            platform: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            tauri_version: tauri::VERSION,
            debug: cfg!(debug_assertions),
        }
    }
}
