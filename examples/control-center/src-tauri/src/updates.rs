use super::{Events, Preferences, Settings};
use serde::Serialize;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tauri::{
    async_runtime::{spawn, spawn_blocking},
    AppHandle, Manager, State,
};
use tauri_desktop_kit::{
    diagnostics::Level,
    errors::CommandError,
    settings::{SettingsFile, Snapshot},
    updater::{CacheError, Error, LaunchPolicy, Phase, UpdateCache, UpdateSession},
};

const POLICY: CommandError =
    CommandError::new("update.policy", "无法保存更新方式，请检查配置文件。");
const CACHE: CommandError = CommandError::new("update.cache", "无法保存更新包，退出后需重新下载。");
const INVALID: CommandError = CommandError::new(
    "update.cache.invalid",
    "上次下载的更新包不可用，请重新检查。",
);

struct Runner {
    session: UpdateSession,
    cache: Option<UpdateCache>,
    notice: Mutex<Option<CommandError>>,
    loading: AtomicBool,
    preferences: SettingsFile<LaunchPolicy>,
    policy: Mutex<Option<Snapshot<LaunchPolicy>>>,
}

impl Runner {
    fn new(app: &AppHandle, session: UpdateSession) -> Result<Self, Error> {
        let preferences = SettingsFile::for_app(app, "update-policy.json", &[])
            .map_err(|_| Error::Configuration)?;
        let policy = preferences.load().ok();
        Ok(Self {
            session,
            cache: UpdateCache::for_app(app).ok(),
            notice: Mutex::new(None),
            loading: AtomicBool::new(true),
            preferences,
            policy: Mutex::new(policy),
        })
    }

    fn policy(&self) -> Option<LaunchPolicy> {
        self.policy
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|s| *s.value())
    }

    fn set_notice(&self, notice: Option<CommandError>) {
        *self.notice.lock().unwrap_or_else(|e| e.into_inner()) = notice;
    }

    async fn persist(self: &Arc<Self>) {
        let owner = Arc::clone(self);
        let saved = spawn_blocking(move || {
            owner
                .cache
                .as_ref()
                .is_some_and(|cache| cache.save(&owner.session).is_ok())
        })
        .await
        .unwrap_or(false);
        self.set_notice((!saved).then_some(CACHE));
    }

    async fn launch(self: Arc<Self>, app: AppHandle) {
        let policy = self.policy().unwrap_or_default();
        let owner = Arc::clone(&self);
        let recovery = spawn_blocking(move || {
            let Some(cache) = &owner.cache else {
                return Ok(false);
            };
            let result = cache.restore(&owner.session);
            if matches!(
                result,
                Err(CacheError::Format
                    | CacheError::Signature
                    | CacheError::Transport
                    | CacheError::Size)
            ) {
                let _ = cache.clear();
            }
            result
        })
        .await;
        let events = app.state::<Events>();
        match recovery {
            Ok(Ok(true)) => {
                events.record(Level::Info, "update.restored", "已重新验证上次下载的更新包")
            }
            Ok(Ok(false)) => {
                if let Err(error) = self.session.on_launch(policy).await {
                    events.report(public_error(error));
                } else if self.session.status().phase == Phase::Ready {
                    self.persist().await;
                    events.record(Level::Info, "update.ready", "更新包已通过签名验证");
                }
            }
            _ => self.set_notice(Some(events.report(INVALID))),
        }
        self.loading.store(false, Ordering::Release);
    }
}

pub struct Updates(Result<Option<Arc<Runner>>, Error>);

impl Updates {
    pub fn register(app: &AppHandle, events: &Events) -> Self {
        let result = UpdateSession::register(app).and_then(|session| {
            session
                .map(|session| Runner::new(app, session).map(Arc::new))
                .transpose()
        });
        if let Err(error) = result {
            events.report(public_error(error));
        }
        Self(result)
    }

    pub fn launch(&self, app: &AppHandle) {
        if let Ok(Some(runner)) = &self.0 {
            spawn(Arc::clone(runner).launch(app.clone()));
        }
    }

    fn runner(&self) -> Result<&Arc<Runner>, CommandError> {
        self.0
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .ok_or_else(|| public_error(Error::Configuration))
    }

    fn session(&self) -> Result<&UpdateSession, CommandError> {
        Ok(&self.runner()?.session)
    }
}

#[tauri::command]
pub fn set_update_policy(
    updates: State<'_, Updates>,
    policy: LaunchPolicy,
) -> Result<(), CommandError> {
    let runner = updates.runner()?;
    let mut selected = runner.policy.lock().map_err(|_| POLICY)?;
    let original = selected.as_ref().ok_or(POLICY)?;
    match runner.preferences.save(original, &policy) {
        Ok(saved) => {
            *selected = Some(saved);
            Ok(())
        }
        Err(_) => {
            *selected = runner.preferences.load().ok();
            Err(POLICY)
        }
    }
}

fn public_error(error: Error) -> CommandError {
    let message = match error {
        Error::Configuration => "更新配置不可用，请联系应用维护者。",
        Error::Transport => "更新包地址不受信任，已停止下载。",
        Error::Check => "无法获取更新信息，请检查网络后重试。",
        Error::Download => "下载失败，请检查网络后重新检查更新。",
        Error::Signature => "更新包签名或版本校验失败，已丢弃该文件。",
        Error::InvalidState => "更新状态已变化，请重新查看。",
        Error::Unsaved => "无法确认设置已保存，请先检查常规设置。",
        Error::Install => "无法安装更新，请检查磁盘空间和安装权限。",
    };
    CommandError::new(error.code(), message)
}

#[derive(Serialize)]
pub struct UpdateView {
    phase: Phase,
    loading: bool,
    policy: Option<LaunchPolicy>,
    notice: Option<CommandError>,
    version: Option<String>,
    notes: Option<String>,
    downloaded: u64,
    total: Option<u64>,
    error: Option<CommandError>,
}

#[tauri::command]
pub fn update_status(updates: State<'_, Updates>) -> Result<Option<UpdateView>, CommandError> {
    let session = updates.0.as_ref().map_err(|e| public_error(*e))?;
    Ok(session.as_ref().map(|runner| {
        let status = runner.session.status();
        UpdateView {
            phase: status.phase,
            loading: runner.loading.load(Ordering::Acquire),
            policy: runner.policy(),
            notice: *runner.notice.lock().unwrap_or_else(|e| e.into_inner()),
            version: status.version,
            notes: status.notes,
            downloaded: status.downloaded,
            total: status.total,
            error: status.error.map(public_error),
        }
    }))
}

#[tauri::command]
pub async fn check_update(
    updates: State<'_, Updates>,
    events: State<'_, Events>,
) -> Result<(), CommandError> {
    let runner = updates.runner()?;
    if runner.loading.load(Ordering::Acquire) {
        return Err(public_error(Error::InvalidState));
    }
    runner.set_notice(None);
    let session = &runner.session;
    session
        .check()
        .await
        .map_err(|e| events.report(public_error(e)))?;
    match session.status().phase {
        Phase::Available => events.record(Level::Info, "update.available", "发现新版本"),
        Phase::Current => events.record(Level::Info, "update.current", "当前已是最新版本"),
        _ => {}
    }
    Ok(())
}

#[tauri::command]
pub async fn download_update(
    updates: State<'_, Updates>,
    events: State<'_, Events>,
) -> Result<(), CommandError> {
    let session = updates.session()?;
    session
        .download()
        .await
        .map_err(|e| events.report(public_error(e)))?;
    if session.status().phase == Phase::Ready {
        updates.runner()?.persist().await;
        events.record(Level::Info, "update.ready", "更新包已通过签名验证");
    }
    Ok(())
}

#[tauri::command]
pub fn cancel_update(
    updates: State<'_, Updates>,
    events: State<'_, Events>,
) -> Result<(), CommandError> {
    updates.session()?.cancel().map_err(public_error)?;
    events.record(Level::Info, "update.cancelled", "已取消更新");
    Ok(())
}

#[tauri::command]
pub async fn discard_update(updates: State<'_, Updates>) -> Result<(), CommandError> {
    let runner = Arc::clone(updates.runner()?);
    spawn_blocking(move || {
        if let Some(cache) = &runner.cache {
            cache.discard(&runner.session).map_err(|_| {
                CommandError::new("update.cache.remove", "无法移除更新包，请稍后重试。")
            })?;
        } else {
            runner.session.discard().map_err(public_error)?;
        }
        runner.set_notice(None);
        Ok(())
    })
    .await
    .map_err(|_| public_error(Error::InvalidState))?
}

#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    updates: State<'_, Updates>,
    settings: State<'_, Settings>,
    events: State<'_, Events>,
    preferences: Preferences,
) -> Result<(), CommandError> {
    updates
        .session()?
        .install(|| {
            let saved = settings
                .file
                .load()
                .is_ok_and(|saved| *saved.value() == preferences);
            if saved {
                super::windows::flush(&app);
            }
            saved
        })
        .map_err(|e| events.report(public_error(e)))?;
    // Windows 拉起安装器时进程直接退出，其他平台安装成功后才会返回。
    app.restart()
}
