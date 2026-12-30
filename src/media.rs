//! 当前系统媒体会话。保留同一个 Player，查询和控制均在宿主的阻塞任务中调用。

#[cfg(windows)]
mod native;

pub const SUPPORTED: bool = cfg!(windows);

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Play,
    Pause,
    Previous,
    Next,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    Unavailable,
    Changed,
    Disabled,
    Rejected,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    /// 仅用于本进程的当前快照。媒体来源或元数据变化后需要重新读取。
    pub token: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// 来自播放会话的 PNG 或 JPEG 数据地址，无可用缩略图时为空。
    pub cover: Option<String>,
    pub playing: bool,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_previous: bool,
    pub can_next: bool,
}

/// 首次调用时连接系统媒体服务。不会自行轮询，释放后解除订阅。
#[derive(Default)]
pub struct Player {
    #[cfg(windows)]
    worker: native::Worker,
}

impl Player {
    /// Ok(None) 表示系统当前未选择任何播放会话。
    pub fn current(&mut self) -> Result<Option<Track>, Error> {
        #[cfg(windows)]
        {
            self.worker.current()
        }
        #[cfg(not(windows))]
        {
            Err(Error::Unsupported)
        }
    }

    /// 仅控制最后一次读取的会话。收到 Changed 时刷新界面，不自动重放操作。
    pub fn control(&mut self, token: &str, action: Action) -> Result<(), Error> {
        #[cfg(windows)]
        {
            self.worker.control(token, action)
        }
        #[cfg(not(windows))]
        {
            let _ = (token, action);
            Err(Error::Unsupported)
        }
    }
}
