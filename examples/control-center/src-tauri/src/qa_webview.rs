use std::{env, ffi::OsStr};
use tauri::utils::config::{AppDirectoriesOverride, Config};

fn is_qa_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn debug_arguments(config: &Config, port: &str) -> Option<String> {
    let name = config.identifier.strip_prefix("dev.kit.qa.")?;
    if !is_qa_name(name) {
        return None;
    }
    let Some(AppDirectoriesOverride::Root(root)) = &config.app.app_directories_override else {
        return None;
    };
    let isolated = if root.is_absolute() {
        // The installer rehearsal builds both versions with its own absolute
        // profile directory and a unique app identifier.
        name.strip_prefix("install-").is_some_and(|token| {
            token.len() == 16
                && token
                    .bytes()
                    .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        }) && root.file_name() == Some(OsStr::new("profile"))
    } else {
        root.to_str()
            .and_then(|path| path.strip_prefix("kit-qa-"))
            .is_some_and(is_qa_name)
    };
    if !isolated || !port.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let port = port.parse::<std::num::NonZeroU16>().ok()?;
    Some(format!(
        "--remote-debugging-address=127.0.0.1 --remote-debugging-port={port}"
    ))
}

pub(super) fn configure(config: &mut Config) {
    let Some(args) = env::var("DESKTOP_KIT_QA_WEBVIEW2_PORT")
        .ok()
        .and_then(|port| debug_arguments(config, &port))
    else {
        return;
    };
    // WebView2 ignores browser argument and profile environment overrides
    // in elevated processes. Tauri supplies the isolated app-local directory
    // to WebView2 and sends these flags through its environment options API.
    for window in &mut config.app.windows {
        window.additional_browser_args = Some(args.clone());
    }
}

pub(super) fn clock_arguments(config: &Config) -> Option<&str> {
    let port = env::var("DESKTOP_KIT_QA_WEBVIEW2_PORT").ok()?;
    let args = debug_arguments(config, &port)?;
    // WebViews that share a data directory need identical browser arguments.
    config
        .app
        .windows
        .iter()
        .find(|window| window.label == "main")?
        .additional_browser_args
        .as_deref()
        .filter(|configured| *configured == args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_isolated_qa_profiles_can_enable_a_loopback_port() {
        let mut config = Config {
            identifier: "dev.kit.qa.center".into(),
            ..Config::default()
        };
        assert_eq!(debug_arguments(&config, "43123"), None);
        config.app.app_directories_override =
            Some(AppDirectoriesOverride::Root("kit-qa-test".into()));
        assert_eq!(
            debug_arguments(&config, "43123").as_deref(),
            Some("--remote-debugging-address=127.0.0.1 --remote-debugging-port=43123")
        );
        for port in ["", "0", "65536", "43123 --disable-web-security"] {
            assert_eq!(debug_arguments(&config, port), None);
        }
        config.identifier = "dev.tauridesktopkit.controlcenter".into();
        assert_eq!(debug_arguments(&config, "43123"), None);
    }

    #[test]
    fn installer_rehearsal_uses_its_own_absolute_profile() {
        let mut config = Config {
            identifier: "dev.kit.qa.install-0123456789abcdef".into(),
            ..Config::default()
        };
        config.app.app_directories_override = Some(AppDirectoriesOverride::Root(
            r"C:\qa-install-run\profile".into(),
        ));
        assert!(debug_arguments(&config, "43123").is_some());
        config.identifier = "dev.kit.qa.center".into();
        assert_eq!(debug_arguments(&config, "43123"), None);
    }
}
