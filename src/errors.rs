//! Stable, public errors for the IPC boundary. Keep private causes on the native side.
use serde::Serialize;
use std::fmt;

/// Use a stable code and an actionable public message, never arbitrary exception text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct CommandError {
    pub code: &'static str,
    pub message: &'static str,
}

impl CommandError {
    pub const fn new(code: &'static str, message: &'static str) -> Self {
        Self { code, message }
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for CommandError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_exposes_only_public_fields() {
        let error = CommandError::new("config.read", "请检查配置文件。");
        assert_eq!(
            serde_json::to_value(error).unwrap(),
            serde_json::json!({"code":"config.read", "message":"请检查配置文件。"})
        );
        assert_eq!(error.to_string(), "请检查配置文件。 (config.read)");
    }
}
