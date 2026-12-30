use super::{Events, Preferences, Settings};
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_desktop_kit::{
    diagnostics::Level,
    errors::CommandError,
    updater::{Error, Phase, UpdateSession},
};

pub struct Updates(Result<Option<UpdateSession>, Error>);

impl Updates {
    pub fn register(app: &AppHandle, events: &Events) -> Self {
        let result = UpdateSession::register(app);
        if let Err(error) = result {
            events.report(public_error(error));
        }
        Self(result)
    }

    fn session(&self) -> Result<&UpdateSession, CommandError> {
        self.0
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .ok_or_else(|| public_error(Error::Configuration))
    }
}

fn public_error(error: Error) -> CommandError {
    match error {
        Error::Configuration => {
            CommandError::new("update.config", "更新配置不可用，请联系应用维护者。")
        }
        Error::Transport => {
            CommandError::new("update.transport", "更新包地址不受信任，已停止下载。")
        }
        Error::Check => CommandError::new("update.check", "无法获取更新信息，请检查网络后重试。"),
        Error::Download => {
            CommandError::new("update.download", "下载失败，请检查网络后重新检查更新。")
        }
        Error::Signature => CommandError::new(
            "update.signature",
            "更新包签名或版本校验失败，已丢弃该文件。",
        ),
        Error::InvalidState => CommandError::new("update.state", "更新状态已变化，请重新查看。"),
        Error::Unsaved => {
            CommandError::new("update.unsaved", "无法确认设置已保存，请先检查常规设置。")
        }
        Error::Install => {
            CommandError::new("update.install", "无法安装更新，请检查磁盘空间和安装权限。")
        }
    }
}

#[derive(Serialize)]
pub struct UpdateView {
    phase: Phase,
    version: Option<String>,
    notes: Option<String>,
    downloaded: u64,
    total: Option<u64>,
    error: Option<CommandError>,
}

#[tauri::command]
pub fn update_status(updates: State<'_, Updates>) -> Result<Option<UpdateView>, CommandError> {
    let session = updates.0.as_ref().map_err(|e| public_error(*e))?;
    Ok(session.as_ref().map(|session| {
        let status = session.status();
        UpdateView {
            phase: status.phase,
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
    let session = updates.session()?;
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
pub fn discard_update(updates: State<'_, Updates>) -> Result<(), CommandError> {
    updates.session()?.discard().map_err(public_error)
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
                .load::<Preferences>()
                .is_ok_and(|saved| saved == preferences);
            if saved {
                super::windows::flush(&app);
            }
            saved
        })
        .map_err(|e| events.report(public_error(e)))?;
    // Windows 拉起安装器时进程直接退出，其他平台安装成功后才会返回。
    app.restart()
}
