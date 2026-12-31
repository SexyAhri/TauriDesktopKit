#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod downloads;
mod overlay;
#[cfg(all(windows, debug_assertions))]
mod qa_webview;
mod settings;
mod sound;
mod text;
mod updates;
mod windows;

use serde::Serialize;
use settings::{Preferences, Settings, Theme};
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
    instance, tray, window,
};

const TRAY: &str = "control-center";

struct TrayMenu {
    show: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
}

#[tauri::command]
fn set_tray_language(menu: State<'_, TrayMenu>, english: bool) -> Result<(), CommandError> {
    let labels = if english {
        ("Preferences", "Quit")
    } else {
        ("偏好设置", "退出")
    };
    menu.show
        .set_text(labels.0)
        .and_then(|_| menu.quit.set_text(labels.1))
        .map_err(|_| CommandError::new("tray.language", "托盘语言未能更新。"))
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
    copy_supported: bool,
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
        copy_supported: cfg!(windows),
    })
}

// The secondary window may export a matching log entry only. It does not
// receive the main editor's general clipboard or filesystem permissions.
fn log_payload(entries: &[Entry], requested: &Entry) -> Result<String, CommandError> {
    let record = entries
        .iter()
        .find(|item| *item == requested)
        .ok_or(CommandError::new(
            "log.stale",
            "这条记录已过期，请刷新后重试。",
        ))?;
    serde_json::to_string_pretty(record)
        .map_err(|_| CommandError::new("log.export", "无法导出这条记录。"))
}

#[tauri::command]
async fn copy_log_entry(events: State<'_, Events>, entry: Entry) -> Result<(), CommandError> {
    let data = recent_events(events)?;
    text::copy_text(log_payload(&data.entries, &entry)?).await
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
    let context = tauri::generate_context!();
    #[cfg(windows)]
    let context = {
        let mut context = context;
        #[cfg(debug_assertions)]
        qa_webview::configure(context.config_mut());
        for window in &mut context.config_mut().app.windows {
            if matches!(window.label.as_str(), "main" | "logs") {
                window.transparent = true;
            }
        }
        context
    };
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
            app.state::<updates::Updates>().launch(app.handle());
            app.manage(window::ExitRequests::default());
            app.manage(windows::Windows::new(app.handle()));
            app.manage(text::Tools::default());
            app.manage(downloads::Downloads::new()?);
            app.manage(overlay::Clock::default());
            app.manage(sound::Sound::default());
            app.manage(Settings::new(app.handle())?);
            let show = MenuItem::with_id(app, "open", "偏好设置", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            app.manage(TrayMenu { show, quit });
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
            windows::list_displays,
            windows::move_to_display,
            windows::close_current_window,
            windows::window_appearance,
            windows::tool_active,
            windows::apply_material,
            windows::set_log_pin,
            updates::update_status,
            updates::set_update_policy,
            updates::check_update,
            updates::download_update,
            updates::cancel_update,
            updates::discard_update,
            updates::install_update,
            recent_events,
            copy_log_entry,
            startup_enabled,
            set_startup,
            settings::load_preferences,
            settings::preview_preferences,
            settings::restore_preferences,
            set_tray_language,
            confirm_exit,
            reveal_editor,
            settings::save_preferences,
            hide_to_tray
        ])
        .build(context)
        .expect("Desktop Kit 启动失败")
        .run(|app, event| match event {
            tauri::RunEvent::ExitRequested { .. } => windows::flush(app),
            tauri::RunEvent::Exit => {
                app.state::<downloads::Downloads>().shutdown();
                app.state::<sound::Sound>().stop(None);
                app.state::<text::Tools>().unregister();
            }
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_export_is_lossless_and_rejects_modified_or_stale_input() {
        let mut item = Entry {
            timestamp_ms: 1,
            level: Level::Info,
            code: "app.start".into(),
            message: "应用已启动".into(),
        };
        let recent = [item.clone()];
        let text = log_payload(&recent, &item).unwrap();
        assert_eq!(serde_json::from_str::<Entry>(&text).unwrap(), item);
        assert!(log_payload(&[], &item).is_err());
        item.message.push('!');
        assert!(log_payload(&recent, &item).is_err());
    }
}
