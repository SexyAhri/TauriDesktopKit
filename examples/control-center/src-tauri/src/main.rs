#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod downloads;
mod overlay;
mod sound;
mod text;
mod updates;
mod windows;

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{
    menu::{Menu, MenuItem},
    AppHandle, Manager, State, WebviewWindow,
};
use tauri_desktop_kit::{
    app_info::AppInfo,
    autostart,
    diagnostics::{Entry, EventLog, Level},
    errors::CommandError,
    instance,
    preferences::PreferencesFile,
    tray, window,
};

const TRAY: &str = "control-center";

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Theme {
    Light,
    Dark,
    #[default]
    System,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
struct Preferences {
    theme: Theme,
    close_to_tray: bool,
    compact: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            close_to_tray: true,
            compact: false,
        }
    }
}

struct Settings {
    file: PreferencesFile,
    close_to_tray: AtomicBool,
}

struct Events {
    log: Option<EventLog>,
    write_failed: AtomicBool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RecentEvents {
    entries: Vec<Entry>,
    write_failed: bool,
}

impl Events {
    fn record(&self, level: Level, code: &'static str, message: &'static str) {
        if let Some(log) = &self.log {
            let failed = log.record(level, code, message).is_err();
            self.write_failed.store(failed, Ordering::Relaxed);
        }
    }

    fn report(&self, error: CommandError) -> CommandError {
        self.record(Level::Error, error.code, error.message);
        error
    }
}

#[tauri::command]
fn application_info(app: AppHandle) -> AppInfo {
    AppInfo::read(&app)
}

#[tauri::command]
fn recent_events(events: State<'_, Events>) -> Result<RecentEvents, CommandError> {
    let log = events.log.as_ref().ok_or(CommandError::new(
        "log.unavailable",
        "无法定位应用日志目录，请重新启动应用。",
    ))?;
    let entries = log.recent(100).map_err(|_| {
        CommandError::new(
            "log.read",
            "无法读取运行记录，请检查应用日志目录的访问权限。",
        )
    })?;
    Ok(RecentEvents {
        entries,
        write_failed: events.write_failed.load(Ordering::Relaxed),
    })
}

fn startup_error(error: std::io::Error) -> CommandError {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::PermissionDenied => CommandError::new(
            "startup.denied",
            "系统限制了登录启动，请在 Windows 启动应用设置中检查权限。",
        ),
        ErrorKind::AlreadyExists => CommandError::new(
            "startup.conflict",
            "已有同名启动项指向其他程序，请先检查原安装位置。",
        ),
        ErrorKind::Unsupported => {
            CommandError::new("startup.unsupported", "此平台暂不支持登录启动。")
        }
        _ => CommandError::new("startup.unknown", "无法确认登录启动状态，请重新读取。"),
    }
}

#[tauri::command]
fn startup_enabled(app: AppHandle, events: State<'_, Events>) -> Result<bool, CommandError> {
    autostart::is_enabled(&app).map_err(|e| events.report(startup_error(e)))
}

#[tauri::command]
fn set_startup(
    app: AppHandle,
    events: State<'_, Events>,
    enabled: bool,
) -> Result<bool, CommandError> {
    let actual =
        autostart::set_enabled(&app, enabled).map_err(|e| events.report(startup_error(e)))?;
    events.record(
        Level::Info,
        "startup.changed",
        if actual {
            "已开启登录启动"
        } else {
            "已关闭登录启动"
        },
    );
    Ok(actual)
}

#[tauri::command]
fn load_preferences(
    exits: State<'_, window::ExitRequests>,
    requests: tauri::ipc::Channel<()>,
    settings: State<'_, Settings>,
    events: State<'_, Events>,
) -> Result<Preferences, CommandError> {
    exits.bind(requests);
    let prefs: Preferences = settings.file.load().map_err(|_| {
        events.report(CommandError::new(
            "preferences.read",
            "请检查 preferences.json 的格式与读取权限，原文件已保留。",
        ))
    })?;
    settings
        .close_to_tray
        .store(prefs.close_to_tray, Ordering::Relaxed);
    Ok(prefs)
}

#[tauri::command]
fn save_preferences(
    app: AppHandle,
    settings: State<'_, Settings>,
    events: State<'_, Events>,
    preferences: Preferences,
) -> Result<(), CommandError> {
    settings.file.save(&preferences).map_err(|_| {
        events.report(CommandError::new(
            "preferences.write",
            "设置未保存，请检查磁盘空间和配置目录的写入权限。",
        ))
    })?;
    settings
        .close_to_tray
        .store(preferences.close_to_tray, Ordering::Relaxed);
    events.record(Level::Info, "preferences.saved", "已保存偏好设置");
    windows::sync_appearance(&app, &preferences);
    Ok(())
}

#[tauri::command]
fn hide_to_tray(window: WebviewWindow, events: State<'_, Events>) -> Result<(), CommandError> {
    if window.app_handle().tray_by_id(TRAY).is_none() {
        return Err(events.report(CommandError::new(
            "tray.missing",
            "托盘不可用，窗口已保持打开。",
        )));
    }
    window
        .hide()
        .map_err(|_| events.report(CommandError::new("tray.hide", "隐藏窗口失败，请重试。")))
}

fn open(app: &AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        if window::reveal(&main).is_err() {
            app.state::<Events>()
                .report(CommandError::new("window.show", "无法恢复主窗口。"));
        }
    }
}

fn request_exit(app: &AppHandle) {
    match app.state::<window::ExitRequests>().request() {
        Ok(true) => {}
        Ok(false) => app.exit(0),
        Err(_) => {
            open(app);
            app.state::<Events>().report(CommandError::new(
                "window.exit",
                "无法确认编辑状态，请先保存工作。",
            ));
        }
    }
}

#[tauri::command]
fn confirm_exit(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
fn reveal_editor(app: AppHandle) {
    open(&app);
}

fn main() {
    instance::builder(|app, _, _| open(app))
        .setup(|app| {
            let events = Events {
                log: EventLog::for_app(app.handle()).ok(),
                write_failed: AtomicBool::new(false),
            };
            if let Some(log) = &events.log {
                log.install_panic_hook();
            }
            events.record(Level::Info, "app.start", "应用已启动");
            app.manage(updates::Updates::register(app.handle(), &events));
            app.manage(events);
            app.manage(window::ExitRequests::default());
            app.manage(windows::Windows::new(app.handle()));
            app.manage(text::Tools::default());
            app.manage(downloads::Downloads::default());
            app.manage(overlay::Clock::default());
            app.manage(sound::Sound::default());
            app.manage(Settings {
                file: PreferencesFile::for_app(app.handle())?,
                close_to_tray: AtomicBool::new(false),
            });
            let show = MenuItem::with_id(app, "open", "偏好设置", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            let icon = app.default_window_icon().ok_or("未找到应用图标")?.clone();
            tray::launcher(TRAY, "Desktop Kit", icon, &menu, open)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => open(app),
                    "quit" => request_exit(app),
                    _ => {}
                })
                .build(app)?;
            let main = app.get_webview_window("main").ok_or("未找到主窗口")?;
            app.state::<windows::Windows>()
                .prepare(&main)?
                .show(&main)?;
            Ok(())
        })
        .on_page_load(|webview, event| {
            if webview.label() == "main" {
                if matches!(event.event(), tauri::webview::PageLoadEvent::Started) {
                    if let Some(exits) = webview.try_state::<window::ExitRequests>() {
                        exits.clear();
                    }
                }
                if let Some(sound) = webview.try_state::<sound::Sound>() {
                    sound.stop(None);
                }
            }
        })
        .on_window_event(windows::on_event)
        .on_window_event(text::on_drop)
        .invoke_handler(tauri::generate_handler![
            application_info,
            overlay::overlay_status,
            overlay::set_overlay,
            sound::current_media,
            sound::control_media,
            sound::audio_devices,
            sound::adjust_output,
            sound::start_spectrum,
            sound::stop_spectrum,
            downloads::downloads_status,
            downloads::start_download,
            downloads::cancel_download,
            downloads::read_download,
            downloads::save_download,
            downloads::clear_download_cache,
            downloads::remove_downloads,
            text::text_shortcut,
            text::set_text_shortcut,
            text::paste_text,
            text::copy_text,
            text::open_text,
            text::save_text,
            text::set_text_drop_enabled,
            text::take_text_drop,
            windows::open_log_window,
            windows::close_current_window,
            windows::window_appearance,
            windows::set_log_pin,
            updates::update_status,
            updates::check_update,
            updates::download_update,
            updates::cancel_update,
            updates::discard_update,
            updates::install_update,
            recent_events,
            startup_enabled,
            set_startup,
            load_preferences,
            confirm_exit,
            reveal_editor,
            save_preferences,
            hide_to_tray
        ])
        .build(tauri::generate_context!())
        .expect("Desktop Kit 启动失败")
        .run(|app, event| match event {
            tauri::RunEvent::ExitRequested { .. } => windows::flush(app),
            tauri::RunEvent::Exit => {
                app.state::<sound::Sound>().stop(None);
                app.state::<text::Tools>().unregister();
            }
            _ => {}
        });
}
