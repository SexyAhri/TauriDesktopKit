//! 活动音频端点与输出设备的主音量。同步操作应从工作线程调用。
//! 读取输入设备只查询端点属性，不打开录音流。

/// 当前平台是否提供原生实现。设备数量与可用性以 `devices()` 的结果为准。
pub const SUPPORTED: bool = cfg!(windows);

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Output,
    Input,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    /// 不透明的端点标识，不能用名称代替。
    pub id: String,
    /// 驱动未提供名称时为空。
    pub name: String,
    pub kind: Kind,
    /// 当前方向的默认多媒体设备。
    pub default: bool,
    /// 0 到 100 的主音量。无法读取时返回 None，与静音状态相互独立。
    pub volume: Option<u8>,
    pub muted: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    Unavailable,
    DeviceUnavailable,
    InvalidVolume,
    WriteFailed,
}

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub use native::{devices, set_mute, set_volume};

#[cfg(not(windows))]
pub fn devices() -> Result<Vec<Device>, Error> {
    Err(Error::Unsupported)
}

#[cfg(not(windows))]
pub fn set_volume(_: &str, _: u8) -> Result<(), Error> {
    Err(Error::Unsupported)
}

#[cfg(not(windows))]
pub fn set_mute(_: &str, _: bool) -> Result<(), Error> {
    Err(Error::Unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_level_is_distinct_from_zero_or_muted() {
        let input = Device {
            id: "mic".into(),
            name: "麦克风".into(),
            kind: Kind::Input,
            default: true,
            volume: None,
            muted: Some(false),
        };
        let json = serde_json::to_value(&input).unwrap();
        assert_eq!(json["kind"], "input");
        assert_eq!(json["default"], true);
        assert_eq!(json.get("volume"), Some(&serde_json::Value::Null));
        assert_eq!(json["muted"], false);
        assert_eq!(serde_json::to_value(Kind::Output).unwrap(), "output");
    }

    #[cfg(not(windows))]
    #[test]
    fn unsupported_platform_does_not_report_an_empty_list_or_success() {
        assert_eq!(devices(), Err(Error::Unsupported));
        assert_eq!(set_volume("speaker", 50), Err(Error::Unsupported));
        assert_eq!(set_mute("speaker", true), Err(Error::Unsupported));
    }
}
