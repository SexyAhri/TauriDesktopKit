#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// #if widget
mod clock;

// #endif
use serde::{Deserialize, Serialize};
// #if tray
use tauri::menu::{Menu, MenuItem};
// #endif
use tauri::{Manager, State};
// #if layout
use tauri_desktop_kit::window_state::WindowState;
// #endif
use tauri_desktop_kit::{preferences::PreferencesFile, window};
// #if legacy
mod exit;
// #else
use tauri_desktop_kit::window as exit;
// #endif

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Default, Deserialize, Serialize)]
enum Language {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "zh-CN")]
    Chinese,
    #[serde(rename = "en-US")]
    English,
}

#[derive(Default, Deserialize, Serialize)]
struct Note {
    text: String,
    theme: Theme,
    #[serde(default)]
    language: Language,
}

#[tauri::command]
fn load_note(
    file: State<'_, PreferencesFile>,
    exits: State<'_, exit::ExitRequests>,
    requests: tauri::ipc::Channel<()>,
) -> Result<Note, String> {
    exits.bind(requests);
    file.load().map_err(|_| {
        "无法读取便签，请检查 preferences.json 的格式与读取权限。原文件已保留。".into()
    })
}

#[tauri::command]
fn save_note(file: State<'_, PreferencesFile>, note: Note) -> Result<(), String> {
    if note.text.len() > 1024 * 1024 {
        return Err("便签正文超过 1 MiB，请缩短后再保存。".into());
    }
    file.save(&note)
        .map_err(|_| "便签未保存，请检查磁盘空间和配置目录的写入权限。".into())
}

// #if custom
#[tauri::command]
fn close_window(window: tauri::WebviewWindow) -> Result<(), String> {
    window.close().map_err(|_| "无法关闭窗口，请重试。".into())
}

// #endif
// #if single
fn open(app: &tauri::AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = window::reveal(&main);
    }
}

// #endif
fn request_exit(app: &tauri::AppHandle) {
    match app.state::<exit::ExitRequests>().request() {
        Ok(false) => app.exit(0),
        Ok(true) => {}
        Err(_) => {
            if let Some(main) = app.get_webview_window("main") {
                let _ = window::reveal(&main);
            }
        }
    }
}

#[tauri::command]
fn confirm_exit(app: tauri::AppHandle) {
    app.exit(0);
}

// #if tray
const TRAY: &str = "launcher";

struct TrayMenu {
    show: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
    // #if widget
    clock: std::sync::Mutex<(bool, Option<tauri::ipc::Channel<bool>>)>,
    // #endif
}

#[tauri::command]
fn set_tray_language(menu: State<'_, TrayMenu>, english: bool) -> Result<(), String> {
    let labels = if english { ("Open", "Quit") } else { ("打开主窗口", "退出") };
    menu.show.set_text(labels.0).and_then(|_| menu.quit.set_text(labels.1))
        .map_err(|_| "无法更新托盘菜单。".to_owned())?;
    // #if widget
    let mut state = menu.clock.lock().unwrap_or_else(|e| e.into_inner());
    state.0 = english;
    if let Some(listener) = &state.1 {
        let _ = listener.send(english);
    }
    // #endif
    Ok(())
}

// #if widget
#[tauri::command]
fn clock_language(menu: State<'_, TrayMenu>, changes: tauri::ipc::Channel<bool>) -> bool {
    let mut state = menu.clock.lock().unwrap_or_else(|e| e.into_inner());
    state.1 = Some(changes);
    state.0
}

// #endif
#[tauri::command]
fn reveal_editor(app: tauri::AppHandle) {
    open(&app);
}

fn install_tray(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "open", "打开主窗口", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    app.manage(TrayMenu {
        show, quit,
        // #if widget
        clock: std::sync::Mutex::default(),
        // #endif
    });
    let title = app
        .config()
        .product_name
        .as_deref()
        .unwrap_or(&app.package_info().name);
    let icon = app
        .default_window_icon()
        .ok_or_else(|| tauri::Error::AssetNotFound("icon".into()))?;
    tauri_desktop_kit::tray::launcher(TRAY, title, icon.clone(), &menu, open)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => open(app),
            "quit" => request_exit(app),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

// #endif
fn main() {
    // #if single
    tauri_desktop_kit::instance::builder(|app, _, _| open(app))
    // #else
    tauri::Builder::default()
    // #endif
        .setup(|app| {
            app.manage(PreferencesFile::for_app(app.handle())?);
            app.manage(exit::ExitRequests::default());
            // #if widget
            app.manage(clock::Clock::default());
            // #endif
            // #if tray
            install_tray(app)?;
            // #endif
            let main = app.get_webview_window("main").ok_or("未找到主窗口")?;
            // #if layout
            if let Ok(layouts) = WindowState::for_app(app.handle()) {
                if let Ok(state) = layouts.restore_and_track(&main, 16) {
                    app.manage(layouts);
                    state.show(&main)?;
                    return Ok(());
                }
            }
            // 布局不可用时仅调整本次窗口，保留原文件。
            // #endif
            window::fit_configured(&main, 16)?;
            main.show()?;
            Ok(())
        })
        .on_page_load(|page, event| {
            if page.label() == "main" && matches!(event.event(), tauri::webview::PageLoadEvent::Started) {
                if let Some(exits) = page.try_state::<exit::ExitRequests>() {
                    exits.clear();
                }
            }
        })
        .on_window_event(|win, event| {
            // #if widget
            if win.label() == "clock" && matches!(event, tauri::WindowEvent::Destroyed) {
                win.state::<TrayMenu>().clock.lock().unwrap_or_else(|e| e.into_inner()).1 = None;
            }
            // #endif
            if win.label() != "main" {
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // #if tray
                if win.app_handle().tray_by_id(TRAY).is_some()
                    && tauri_desktop_kit::tray::hide_on_close(win, event, TRAY).is_ok()
                {
                    return;
                }
                // #endif
                api.prevent_close();
                request_exit(win.app_handle());
            }
        })
        .invoke_handler(tauri::generate_handler![
            load_note,
            save_note, // 读取失败时前端应禁用保存，以免覆盖原文件。
            confirm_exit,
            // #if custom
            close_window,
            // #endif
            // #if tray
            reveal_editor,
            set_tray_language,
            // #endif
            // #if widget
            clock::set_clock,
            clock::clock_enabled,
            clock_language,
            // #endif
        ])
        // #if layout
        .build(tauri::generate_context!())
        .expect("应用启动失败")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::ExitRequested { .. }) {
                if let Some(layouts) = app.try_state::<WindowState>() {
                    let _ = layouts.flush();
                }
            }
        });
        // #else
        .run(tauri::generate_context!())
        .expect("应用启动失败");
        // #endif
}
