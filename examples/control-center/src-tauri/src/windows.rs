use super::{Events, Preferences, Settings, Theme, TRAY};
use serde::Serialize;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager, Monitor, State, WebviewWindow, Window, WindowEvent};
use tauri_desktop_kit::{
    diagnostics::Level,
    errors::CommandError,
    events::Topic,
    tray,
    window::{self, IdleWindow, WindowLauncher},
    window_effects::{self, Applied, Material},
    window_state::{MissingDisplay, WindowState},
};

const LOGS: &str = "logs";
const REUSE: std::time::Duration = std::time::Duration::from_secs(8);

pub struct Windows {
    layouts: Option<WindowState>,
    logs: WindowLauncher,
    log_idle: IdleWindow,
    clock_idle: IdleWindow,
}

impl Windows {
    pub fn new(app: &AppHandle) -> Self {
        let layouts = WindowState::for_app(app)
            .map_err(|_| {
                app.state::<Events>().record(
                    Level::Warn,
                    "window.layout.read",
                    "无法读取窗口布局，已保留原文件并使用默认位置。",
                );
            })
            .ok();
        Self {
            layouts,
            logs: WindowLauncher::new(LOGS),
            log_idle: IdleWindow::default(),
            clock_idle: IdleWindow::default(),
        }
    }

    fn idle(&self, label: &str) -> Option<&IdleWindow> {
        match label {
            LOGS => Some(&self.log_idle),
            "clock" => Some(&self.clock_idle),
            _ => None,
        }
    }

    pub fn prepare(&self, win: &WebviewWindow) -> tauri::Result<window::ShowState> {
        fn initial(win: &WebviewWindow, margin: u32) -> tauri::Result<()> {
            if win.label() == LOGS {
                if let Some(main) = win.get_webview_window("main") {
                    return window::fit_configured_beside(win, &main, margin, 8);
                }
            }
            window::fit_configured(win, margin)
        }
        if let Some(layouts) = &self.layouts {
            if let Ok(state) =
                layouts.restore_with_policy(win, 16, MissingDisplay::Primary, initial)
            {
                return Ok(state);
            }
            win.state::<Events>().record(
                Level::Warn,
                "window.layout.restore",
                "无法恢复窗口布局，已使用默认位置。",
            );
        }
        initial(win, 16)?;
        Ok(window::ShowState::Normal)
    }
}

pub fn flush(app: &AppHandle) {
    if let Some(windows) = app.try_state::<Windows>() {
        if windows
            .layouts
            .as_ref()
            .is_some_and(|layouts| layouts.flush().is_err())
        {
            app.state::<Events>().record(
                Level::Warn,
                "window.layout.write",
                "未能保存窗口布局，请检查配置目录的写入权限。",
            );
        }
    }
}

#[derive(Serialize)]
pub struct Display {
    id: String,
    current: bool,
    width: u32,
    height: u32,
}

fn display_id(screen: &Monitor) -> String {
    let pos = screen.position();
    let size = screen.size();
    format!(
        "{}:{}:{}:{}:{}:{}",
        screen.name().map(String::as_str).unwrap_or_default(),
        pos.x,
        pos.y,
        size.width,
        size.height,
        screen.scale_factor()
    )
}

fn display_error() -> CommandError {
    CommandError::new("window.display", "显示器状态已变化，请重新选择。")
}

#[tauri::command]
pub fn list_displays(
    window: WebviewWindow,
    windows: State<'_, Windows>,
) -> Result<Vec<Display>, CommandError> {
    if windows.layouts.is_none() {
        return Ok(Vec::new());
    }
    let current = window
        .current_monitor()
        .map_err(|_| display_error())?
        .as_ref()
        .map(display_id);
    Ok(window
        .available_monitors()
        .map_err(|_| display_error())?
        .iter()
        .map(|screen| {
            let id = display_id(screen);
            Display {
                current: current.as_ref() == Some(&id),
                id,
                width: screen.size().width,
                height: screen.size().height,
            }
        })
        .collect())
}

#[tauri::command]
pub fn move_to_display(
    window: WebviewWindow,
    windows: State<'_, Windows>,
    id: String,
) -> Result<(), CommandError> {
    let target = window
        .available_monitors()
        .map_err(|_| display_error())?
        .into_iter()
        .find(|screen| display_id(screen) == id)
        .ok_or_else(display_error)?;
    let layouts = windows.layouts.as_ref().ok_or_else(display_error)?;
    if layouts
        .move_to_monitor(&window, &target, 16)
        .map_err(|_| display_error())?
    {
        Ok(())
    } else {
        Err(display_error())
    }
}

pub fn on_event(win: &Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    let app = win.app_handle();
    flush(app);
    if win.label() == LOGS {
        if let Some(logs) = app.get_webview_window(LOGS) {
            if logs.set_always_on_top(false).is_ok() && park(&logs).is_ok() {
                api.prevent_close();
            }
        }
        return;
    }
    if win.label() != "main" {
        return;
    }
    let close_to_tray = win
        .try_state::<Settings>()
        .is_some_and(|settings| settings.close_to_tray.load(Ordering::Relaxed));
    if close_to_tray && app.tray_by_id(TRAY).is_some() {
        if tray::hide_on_close(win, event, TRAY).is_ok() {
            return;
        }
        app.state::<Events>()
            .report(CommandError::new("tray.close", "关闭时无法收起到托盘。"));
    }
    // 关闭、Alt+F4 和托盘退出由同一编辑器确认。记录窗不决定进程寿命。
    api.prevent_close();
    super::request_exit(app);
}

// Native hiding alone does not update document.visibilityState in WebView2.
// The page unmounts its contents while parked, leaving one wake-up listener.
#[tauri::command]
pub fn tool_active(window: WebviewWindow, windows: State<'_, Windows>) -> bool {
    windows
        .idle(window.label())
        .is_some_and(|slot| !slot.pending())
}

pub fn park(window: &WebviewWindow) -> tauri::Result<()> {
    let app = window.app_handle();
    let windows = app.state::<Windows>();
    let slot = windows
        .idle(window.label())
        .ok_or(tauri::Error::WindowNotFound)?;
    let activity = Topic::new("tool-activity")?;
    if window.label() == LOGS {
        slot.park(window, REUSE)?;
    } else {
        // Overlay::hide already detached the clock and hid its WebView.
        slot.release_after(window, REUSE);
    }
    if let Err(error) = activity.send(app, window.label(), &false) {
        slot.cancel();
        return Err(error);
    }
    Ok(())
}

pub fn wake(app: &AppHandle, label: &str) -> tauri::Result<()> {
    let windows = app.state::<Windows>();
    let slot = windows.idle(label).ok_or(tauri::Error::WindowNotFound)?;
    let Some(window) = app.get_webview_window(label) else {
        slot.cancel();
        return Ok(());
    };
    let active = if label == LOGS {
        slot.resume(&window)
    } else {
        Ok(slot.cancel())
    };
    let result = active.and_then(|resumed| {
        if resumed {
            Topic::new("tool-activity")?.send(app, label, &true)?;
        }
        Ok(())
    });
    if result.is_err() {
        let _ = window.destroy();
    }
    result
}

#[tauri::command]
pub async fn open_log_window(
    app: AppHandle,
    windows: State<'_, Windows>,
) -> Result<(), CommandError> {
    let failed = |_| {
        app.state::<Events>().report(CommandError::new(
            "window.logs.open",
            "无法打开运行记录窗口，请重试。",
        ))
    };
    wake(&app, LOGS).map_err(failed)?;
    windows
        .logs
        .open(&app, |win| windows.prepare(win))
        .await
        .map_err(failed)
}

#[tauri::command]
pub async fn close_current_window(window: WebviewWindow) -> Result<(), CommandError> {
    // 关闭主窗可能导致进程退出，只允许关闭发出请求的窗口。
    window
        .close()
        .map_err(|_| CommandError::new("window.close", "无法关闭窗口，请重试。"))
}

#[tauri::command]
pub fn set_log_pin(window: WebviewWindow, enabled: bool) -> Result<(), CommandError> {
    if window.label() != LOGS {
        return Err(CommandError::new(
            "window.pin.denied",
            "仅运行记录窗口可以置顶。",
        ));
    }
    window
        .set_always_on_top(enabled)
        .map_err(|_| CommandError::new("window.pin", "无法切换置顶，请重试。"))
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Appearance {
    theme: Theme,
    material: Material,
    reduce_motion: bool,
    language: super::settings::Language,
    compact: bool,
}

impl From<&Preferences> for Appearance {
    fn from(value: &Preferences) -> Self {
        Self {
            theme: value.theme,
            material: value.material,
            reduce_motion: value.reduce_motion,
            language: value.language,
            compact: value.compact,
        }
    }
}

#[tauri::command]
pub fn apply_material(
    window: WebviewWindow,
    material: Material,
    dark: bool,
) -> Result<Applied, CommandError> {
    if !matches!(window.label(), "main" | LOGS) {
        return Err(CommandError::new(
            "window.material.denied",
            "此窗口不支持系统背景。",
        ));
    }
    window_effects::apply(&window, material, dark)
        .map_err(|_| CommandError::new("window.material", "无法应用系统背景，已使用实色。"))
}

#[tauri::command]
pub fn window_appearance(settings: State<'_, Settings>) -> Result<Appearance, CommandError> {
    let saved = settings
        .file
        .load()
        .map_err(|_| CommandError::new("preferences.read", "请检查偏好文件后重试。"))?;
    Ok(Appearance::from(saved.value()))
}

pub fn sync_appearance(app: &AppHandle, preferences: &Preferences) {
    let topic = Topic::new("appearance-changed").expect("valid application event name");
    let appearance = Appearance::from(preferences);
    for label in [LOGS, "clock"] {
        if app.get_webview_window(label).is_some() && topic.send(app, label, &appearance).is_err() {
            app.state::<Events>().record(
                Level::Warn,
                "window.appearance",
                "窗口外观同步失败，请重新打开。",
            );
        }
    }
}
