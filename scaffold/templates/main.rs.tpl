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

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Default, Deserialize, Serialize)]
struct Note {
    text: String,
    theme: Theme,
}

#[tauri::command]
fn load_note(file: State<'_, PreferencesFile>) -> Result<Note, String> {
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
// #if tray
const TRAY: &str = "launcher";

#[tauri::command]
fn quit_app(app: tauri::AppHandle) {
    app.exit(0);
}

fn install_tray(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "open", "打开主窗口", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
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
            "quit" => app.exit(0),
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
        // #if tray
        .on_window_event(|win, event| {
            if win.label() != "main" {
                return;
            }
            let _ = tauri_desktop_kit::tray::hide_on_close(win, event, TRAY);
            // #if widget
            // 托盘不可用时主窗口会真正关闭，不让时钟单独留在后台。
            if matches!(event, tauri::WindowEvent::Destroyed) {
                win.app_handle().exit(0);
            }
            // #endif
        })
        // #endif
        .invoke_handler(tauri::generate_handler![
            load_note,
            save_note, // 读取失败时前端应禁用保存，以免覆盖原文件。
            // #if custom
            close_window,
            // #endif
            // #if tray
            quit_app,
            // #endif
            // #if widget
            clock::set_clock,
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
