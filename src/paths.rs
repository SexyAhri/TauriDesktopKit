//! Resolve only the host directory a service needs. Tauri's app identifier
//! and appDirectoriesOverride remain the single source of truth.
use std::{io, path::PathBuf};
use tauri::{AppHandle, Manager, Runtime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Directory {
    Config,
    Data,
    LocalData,
    Cache,
    Log,
}

impl Directory {
    /// Resolution is read-only. Callers decide when to create a directory.
    pub fn resolve<R: Runtime>(self, app: &AppHandle<R>) -> tauri::Result<PathBuf> {
        let paths = app.path();
        match self {
            Self::Config => paths.app_config_dir(),
            Self::Data => paths.app_data_dir(),
            Self::LocalData => paths.app_local_data_dir(),
            Self::Cache => paths.app_cache_dir(),
            Self::Log => paths.app_log_dir(),
        }
    }

    /// Append a single portable file name, never a subpath. This is not a
    /// filesystem sandbox. Only open files in a directory owned by the host.
    pub fn file<R: Runtime>(self, app: &AppHandle<R>, name: &str) -> io::Result<PathBuf> {
        check_name(name)?;
        Ok(self.resolve(app).map_err(io::Error::other)?.join(name))
    }
}

fn check_name(name: &str) -> io::Result<()> {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(
        stem.as_str(),
        "CON" | "PRN" | "NUL" | "AUX" | "CONOUT$" | "CONIN$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|s| {
            matches!(
                s,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    if name.is_empty()
        || name.ends_with([' ', '.'])
        || device
        || name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        || name.chars().any(char::is_control)
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_names_exclude_ambiguous_windows_paths() {
        for name in [
            "",
            ".",
            "..",
            "dir/log",
            "a\\b",
            "C:settings",
            "prefs:stream",
            "prefs.",
            "a\0b",
            "NUL.txt",
            "lPt1",
            "COM².json",
            "con .sqlite",
            "cache ",
            "?.json",
        ] {
            assert!(check_name(name).is_err(), "{name:?}");
        }
        for name in [
            "偏好.json",
            "work.db",
            "latest-cache",
            ".state",
            "COM10.csv",
        ] {
            check_name(name).unwrap();
        }
    }

    #[test]
    fn respects_host_overrides_without_creating_directories() {
        use tauri::test::{mock_builder, mock_context, noop_assets};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("isolated");
        let mut ctx = mock_context(noop_assets());
        ctx.config_mut().app.app_directories_override = Some(
            tauri::utils::config::AppDirectoriesOverride::Root(root.clone()),
        );
        let app = mock_builder().build(ctx).unwrap();
        for kind in [
            Directory::Config,
            Directory::Data,
            Directory::LocalData,
            Directory::Cache,
            Directory::Log,
        ] {
            let file = kind.file(app.handle(), "test.json").unwrap();
            assert!(file.starts_with(&root));
            assert_eq!(file.parent().unwrap(), kind.resolve(app.handle()).unwrap());
        }
        assert!(!root.exists());
    }
}
