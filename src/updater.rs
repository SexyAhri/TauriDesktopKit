//! 签名更新会话。由宿主注册、选择启动策略并在安装前确认当前工作已保存。
//! 除版本、发行说明和进度外，更新清单、地址和安装包都留在原生侧。

use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::{Config, Update, Updater, UpdaterExt};
use tokio::sync::oneshot;

#[cfg(test)]
mod tests;

#[cfg(feature = "update-cache")]
mod cache;
#[cfg(feature = "update-cache")]
pub use cache::{CacheError, UpdateCache};

/// Opt in per host. No mode performs an unattended installation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LaunchPolicy {
    #[default]
    Manual,
    Check,
    Download,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Configuration,
    Transport,
    Check,
    Download,
    Signature,
    InvalidState,
    Unsaved,
    Install,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Idle,
    Checking,
    Current,
    Available,
    Downloading,
    Ready,
    Installing,
    Installed,
    Cancelled,
    Failed,
}

#[derive(Debug)]
pub struct Status {
    pub phase: Phase,
    pub version: Option<String>,
    pub notes: Option<String>,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub error: Option<Error>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transport {
    Https,
    #[cfg(debug_assertions)]
    Loopback(u16),
}

impl Transport {
    fn validate(config: &Config) -> Result<Self, Error> {
        if config.pubkey.trim().is_empty()
            || config.endpoints.is_empty()
            || !config.require_signed_version
            || config.allow_downgrades
            || config.dangerous_insecure_transport_protocol
            || config.dangerous_accept_invalid_certs
            || config.dangerous_accept_invalid_hostnames
        {
            return Err(Error::Configuration);
        }
        let policy = Self::Https;
        #[cfg(debug_assertions)]
        let policy = match config.endpoints[0].port() {
            Some(port) if config.endpoints[0].scheme() == "http" => Self::Loopback(port),
            _ => policy,
        };
        if !config.endpoints.iter().all(|url| policy.accepts(url)) {
            return Err(Error::Transport);
        }
        Ok(policy)
    }

    fn accepts(self, url: &Url) -> bool {
        if !url.username().is_empty() || url.password().is_some() {
            return false;
        }
        match self {
            Self::Https => url.scheme() == "https",
            #[cfg(debug_assertions)]
            Self::Loopback(port) => {
                url.scheme() == "http"
                    && url.host_str() == Some("127.0.0.1")
                    && url.port() == Some(port)
            }
        }
    }
}

type Cancel = Option<oneshot::Sender<()>>;

enum State {
    Idle,
    Checking(Cancel),
    Current,
    Available(Box<Update>),
    Downloading {
        cancel: Cancel,
        downloaded: u64,
        total: Option<u64>,
    },
    Ready(Box<Update>, Arc<Vec<u8>>),
    Installing,
    Installed,
    Cancelled,
    Failed(Error),
}

impl State {
    fn status(&self) -> Status {
        let phase = match self {
            Self::Idle => Phase::Idle,
            Self::Checking(_) => Phase::Checking,
            Self::Current => Phase::Current,
            Self::Available(_) => Phase::Available,
            Self::Downloading { .. } => Phase::Downloading,
            Self::Ready(..) => Phase::Ready,
            Self::Installing => Phase::Installing,
            Self::Installed => Phase::Installed,
            Self::Cancelled => Phase::Cancelled,
            Self::Failed(_) => Phase::Failed,
        };
        let update = match self {
            Self::Available(u) | Self::Ready(u, _) => Some(u),
            _ => None,
        };
        let (downloaded, total) = match self {
            Self::Downloading {
                downloaded, total, ..
            } => (*downloaded, *total),
            Self::Ready(_, bytes) => (bytes.len() as u64, Some(bytes.len() as u64)),
            _ => (0, None),
        };
        Status {
            phase,
            downloaded,
            total,
            version: update.map(|u| u.version.clone()),
            notes: update.and_then(|u| u.body.clone()),
            error: if let Self::Failed(err) = self {
                Some(*err)
            } else {
                None
            },
        }
    }

    fn start_check(&mut self) -> Result<oneshot::Receiver<()>, Error> {
        if !matches!(
            self,
            Self::Idle | Self::Current | Self::Cancelled | Self::Failed(_)
        ) {
            return Err(Error::InvalidState);
        }
        let (sender, receiver) = oneshot::channel();
        *self = Self::Checking(Some(sender));
        Ok(receiver)
    }

    fn cancel(&mut self) -> Result<(), Error> {
        let sender = match self {
            Self::Checking(sender) | Self::Downloading { cancel: sender, .. } => sender,
            _ => return Err(Error::InvalidState),
        };
        if let Some(sender) = sender.take() {
            let _ = sender.send(());
        }
        Ok(())
    }

    fn finish(&mut self, result: Result<Self, Error>) -> Result<(), Error> {
        // 取消可能发生在同步验签期间，已确认的取消不能被随后返回的结果覆盖。
        if matches!(
            self,
            Self::Checking(None) | Self::Downloading { cancel: None, .. }
        ) {
            *self = Self::Cancelled;
            return Ok(());
        }
        match result {
            Ok(next) => {
                *self = next;
                Ok(())
            }
            Err(error) => {
                *self = Self::Failed(error);
                Err(error)
            }
        }
    }
}

/// 一个应用注册一次并共享此实例。只使用 Rust API，不向 WebView 授予 updater 插件权限。
pub struct UpdateSession {
    updater: Updater,
    transport: Transport,
    state: Mutex<State>,
}

// A caller can drop the future without calling cancel (timeout, task abort).
// Only the operation that claimed the slot may finish it, exactly once.
struct InFlight<'a> {
    session: &'a UpdateSession,
    finished: bool,
}

impl<'a> InFlight<'a> {
    fn new(session: &'a UpdateSession) -> Self {
        Self {
            session,
            finished: false,
        }
    }

    fn finish(mut self, result: Result<State, Error>) -> Result<(), Error> {
        self.finished = true;
        self.session.state().finish(result)
    }
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        if !self.finished {
            *self.session.state() = State::Cancelled;
        }
    }
}

impl UpdateSession {
    /// 在 setup 调用。未声明 plugins.updater 时无操作，返回 None。
    /// 此方法负责注册官方插件，宿主无需再次注册。
    pub fn register<R: Runtime>(app: &AppHandle<R>) -> Result<Option<Self>, Error> {
        let Some(value) = app.config().plugins.0.get("updater") else {
            return Ok(None);
        };
        let config: Config =
            serde_json::from_value(value.clone()).map_err(|_| Error::Configuration)?;
        let transport = Transport::validate(&config)?;
        app.plugin(tauri_plugin_updater::Builder::new().build())
            .map_err(|_| Error::Configuration)?;
        let updater = app
            .updater_builder()
            .timeout(Duration::from_secs(20))
            .configure_client(move |client| match transport {
                Transport::Https => client.https_only(true),
                #[cfg(debug_assertions)]
                Transport::Loopback(_) => client
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none()),
            })
            .build()
            .map_err(|_| Error::Configuration)?;
        Ok(Some(Self {
            updater,
            transport,
            state: Mutex::new(State::Idle),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|err| err.into_inner())
    }

    pub fn status(&self) -> Status {
        self.state().status()
    }

    /// Call once from the host's startup task after optional cache recovery.
    /// Only a fresh idle session can be claimed. A recovered download wins.
    pub async fn on_launch(&self, policy: LaunchPolicy) -> Result<(), Error> {
        if policy == LaunchPolicy::Manual {
            return Ok(());
        }
        let cancel = {
            let mut state = self.state();
            if !matches!(*state, State::Idle) {
                return Ok(());
            }
            state.start_check()?
        };
        self.run_check(cancel).await?;
        if policy == LaunchPolicy::Download && self.status().phase == Phase::Available {
            self.download().await?;
        }
        Ok(())
    }

    pub async fn check(&self) -> Result<(), Error> {
        let cancel = self.state().start_check()?;
        self.run_check(cancel).await
    }

    async fn run_check(&self, cancel: oneshot::Receiver<()>) -> Result<(), Error> {
        let operation = InFlight::new(self);
        let result = tokio::select! {
            _ = cancel => Ok(State::Cancelled),
            result = self.updater.check() => match result {
                Ok(None) => Ok(State::Current),
                Ok(Some(update)) if !self.transport.accepts(&update.download_url) => Err(Error::Transport),
                Ok(Some(update)) if update.signature.trim().is_empty() => Err(Error::Signature),
                Ok(Some(mut update)) => {
                    // 官方插件将清单超时和下载超时分开设置。
                    update.timeout = Some(Duration::from_secs(300));
                    Ok(State::Available(Box::new(update)))
                }
                Err(_) => Err(Error::Check),
            }
        };
        operation.finish(result)
    }

    pub async fn download(&self) -> Result<(), Error> {
        let (sender, cancel) = oneshot::channel();
        let update = {
            let mut state = self.state();
            if !matches!(*state, State::Available(_)) {
                return Err(Error::InvalidState);
            }
            let next = State::Downloading {
                cancel: Some(sender),
                downloaded: 0,
                total: None,
            };
            let State::Available(update) = std::mem::replace(&mut *state, next) else {
                unreachable!()
            };
            update
        };
        let operation = InFlight::new(self);
        let progress = |count: usize, length| {
            if let State::Downloading {
                downloaded, total, ..
            } = &mut *self.state()
            {
                *downloaded += count as u64;
                *total = length;
            }
        };
        // download 的完成回调早于签名验证，只有成功返回的字节才可交给安装阶段。
        let bytes = tokio::select! {
            _ = cancel => None,
            result = update.download(progress, || {}) => Some(result),
        };
        let result = match bytes {
            None => Ok(State::Cancelled),
            Some(Ok(bytes)) => Ok(State::Ready(update, Arc::new(bytes))),
            Some(Err(error)) => Err(download_error(error)),
        };
        operation.finish(result)
    }

    pub fn cancel(&self) -> Result<(), Error> {
        self.state().cancel()
    }

    /// 放弃未下载的版本或已验证的内存包，不影响正在安装的更新。
    pub fn discard(&self) -> Result<(), Error> {
        let mut state = self.state();
        if !matches!(*state, State::Available(_) | State::Ready(..)) {
            return Err(Error::InvalidState);
        }
        *state = State::Idle;
        Ok(())
    }

    /// 用户明确确认后调用。宿主先保证不再编辑，然后用 can_exit 核实保存结果。
    /// Windows 交接成功后退出当前进程，由安装器重启。其他平台成功返回后由宿主重启。
    pub fn install(&self, can_exit: impl FnOnce() -> bool) -> Result<(), Error> {
        self.handoff(can_exit, |update, bytes| {
            update.install(bytes).map_err(|_| Error::Install)
        })
    }

    fn handoff(
        &self,
        can_exit: impl FnOnce() -> bool,
        install: impl FnOnce(&Update, &[u8]) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if !can_exit() {
            return Err(Error::Unsaved);
        }
        let (update, bytes) = {
            let mut state = self.state();
            if !matches!(*state, State::Ready(..)) {
                return Err(Error::InvalidState);
            }
            let State::Ready(update, bytes) = std::mem::replace(&mut *state, State::Installing)
            else {
                unreachable!()
            };
            (update, bytes)
        };
        match install(&update, bytes.as_slice()) {
            Ok(()) => self.state().finish(Ok(State::Installed)),
            Err(error) => {
                *self.state() = State::Ready(update, bytes);
                Err(error)
            }
        }
    }
}

fn download_error(error: tauri_plugin_updater::Error) -> Error {
    use tauri_plugin_updater::Error as Plugin;
    match error {
        Plugin::Minisign(_)
        | Plugin::Base64(_)
        | Plugin::SignatureUtf8(_)
        | Plugin::MissingSignedVersion
        | Plugin::SignedVersionMismatch { .. } => Error::Signature,
        _ => Error::Download,
    }
}
