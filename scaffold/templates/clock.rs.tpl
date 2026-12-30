use tauri::{async_runtime::Mutex, AppHandle, Manager, State, WebviewUrl};
use tauri_desktop_kit::overlay::{self, Anchor, Layer, Overlay};

const LABEL: &str = "clock";
const SIZE: (u32, u32) = (168, 64);

#[derive(Default)]
pub struct Clock(Mutex<Option<Overlay>>);

#[tauri::command]
pub async fn clock_enabled(app: AppHandle, clock: State<'_, Clock>) -> Result<bool, String> {
    let active = clock.0.lock().await;
    Ok(active.is_some() && app.get_webview_window(LABEL).is_some())
}

fn message(error: overlay::Error) -> String {
    match error {
        overlay::Error::Unsupported => "桌面时钟仅支持 Windows。",
        overlay::Error::Display => "未找到可用显示器，请检查连接。",
        overlay::Error::Desktop => "桌面层不可用，请重新打开时钟。",
        overlay::Error::Window => "无法操作时钟窗口，请重试。",
    }
    .into()
}

#[tauri::command]
pub async fn set_clock(
    app: AppHandle,
    clock: State<'_, Clock>,
    enabled: bool,
) -> Result<bool, String> {
    let mut active = clock.0.lock().await;
    if !enabled {
        if let Some(controller) = active.as_ref() {
            let _ = controller.hide().await;
        }
        if let Some(window) = app.get_webview_window(LABEL) {
            window
                .destroy()
                .map_err(|_| message(overlay::Error::Window))?;
        }
        *active = None;
        return Ok(false);
    }

    let window = match app.get_webview_window(LABEL) {
        Some(window) => window,
        None => {
            *active = None;
            let builder = overlay::builder(&app, LABEL, WebviewUrl::App("index.html".into()), SIZE)
                .map_err(message)?
                .title("桌面时钟")
                .disable_drag_drop_handler();
            overlay::build(builder).await.map_err(message)?
        }
    };
    let controller = active.get_or_insert_with(|| Overlay::new(window.clone()));
    let options = overlay::Options {
        display: None,
        anchor: Anchor::TopRight,
        size: SIZE,
        margin: 16,
        layer: Layer::Topmost,
        pass_through: true,
        avoid_fullscreen: true,
    };
    if let Err(error) = controller.show(options).await {
        *active = None;
        let _ = window.destroy();
        return Err(message(error));
    }
    // 全屏应用前时钟暂时避让，开关仍应保持开启。
    Ok(true)
}
