use serde::{Deserialize, Serialize};
use tauri::{async_runtime::Mutex, AppHandle, Manager, State, WebviewUrl};
use tauri_desktop_kit::{
    errors::CommandError,
    overlay::{self, Anchor, Layer, Overlay},
};

const LABEL: &str = "clock";
const SIZE: (u32, u32) = (228, 68);

#[derive(Default)]
pub struct Clock(Mutex<Session>);

#[derive(Default)]
struct Session {
    options: Options,
    controller: Option<Overlay>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Options {
    enabled: bool,
    display: Option<String>,
    anchor: Anchor,
    layer: Layer,
    pass_through: bool,
    avoid_fullscreen: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: false,
            display: None,
            anchor: Anchor::Top,
            layer: Layer::Topmost,
            pass_through: true,
            avoid_fullscreen: true,
        }
    }
}

impl Options {
    fn placement(&self) -> overlay::Options {
        overlay::Options {
            display: self.display.clone(),
            anchor: self.anchor,
            layer: self.layer,
            size: SIZE,
            margin: 16,
            pass_through: self.pass_through,
            avoid_fullscreen: self.avoid_fullscreen,
        }
    }
}

#[derive(Serialize)]
struct Screen {
    id: String,
    width: u32,
    height: u32,
    scale: f64,
    primary: bool,
}

#[derive(Serialize)]
pub struct View {
    options: Options,
    displays: Vec<Screen>,
    visible: bool,
    avoiding: bool,
    error: Option<&'static str>,
}

fn public(reason: overlay::Error) -> CommandError {
    let message = match reason {
        overlay::Error::Unsupported => "当前系统不支持浮窗。",
        overlay::Error::Display => "未找到可用显示器，请检查连接。",
        overlay::Error::Desktop => "桌面层不可用，请切换到普通或置顶。",
        overlay::Error::Window => "时钟窗口不可用，请重新打开。",
    };
    CommandError::new(reason.code(), message)
}

fn screens() -> Vec<Screen> {
    overlay::displays()
        .unwrap_or_default()
        .into_iter()
        .map(|s| Screen {
            id: s.id,
            width: s.bounds.width,
            height: s.bounds.height,
            scale: s.scale,
            primary: s.primary,
        })
        .collect()
}

fn unavailable() -> overlay::Error {
    if cfg!(windows) {
        overlay::Error::Display
    } else {
        overlay::Error::Unsupported
    }
}

impl Session {
    // 切换位置或层级时保留已断开屏幕的设备名，待相同设备名重新出现后自动恢复。
    fn validate_display(&self, options: &Options, displays: &[Screen]) -> Result<(), CommandError> {
        if options.enabled && displays.is_empty() {
            return Err(public(unavailable()));
        }
        if let Some(id) = &options.display {
            if self.options.display.as_ref() != Some(id) && !displays.iter().any(|s| &s.id == id) {
                return Err(CommandError::new(
                    "overlay.display",
                    "所选显示器已断开，请重新选择。",
                ));
            }
        }
        Ok(())
    }

    fn view(&self, displays: Vec<Screen>) -> View {
        let status = self
            .controller
            .as_ref()
            .map(Overlay::status)
            .unwrap_or_default();
        View {
            options: self.options.clone(),
            visible: status.visible,
            avoiding: status.avoiding,
            error: status
                .error
                .or_else(|| displays.is_empty().then(unavailable))
                .map(|e| public(e).message),
            displays,
        }
    }

    async fn apply(&mut self, app: &AppHandle, options: Options) -> Result<(), CommandError> {
        if !options.enabled {
            if let Some(controller) = self.controller.take() {
                let detached = controller.hide().await.is_ok();
                if let Some(win) = app.get_webview_window(LABEL) {
                    if !detached || super::windows::park(&win).is_err() {
                        win.destroy().map_err(|_| public(overlay::Error::Window))?;
                    }
                }
            }
        } else {
            super::windows::wake(app, LABEL).map_err(|_| public(overlay::Error::Window))?;
            if let Some(win) = app.get_webview_window(LABEL) {
                self.controller.get_or_insert_with(|| Overlay::new(win));
            } else {
                let builder =
                    overlay::builder(app, LABEL, WebviewUrl::App("index.html".into()), SIZE)
                        .map_err(public)?
                        .title("Desktop Kit Clock")
                        .disable_drag_drop_handler();
                #[cfg(all(windows, debug_assertions))]
                let builder = match crate::qa_webview::clock_arguments(app.config()) {
                    Some(args) => builder.additional_browser_args(args),
                    None => builder,
                };
                let win = overlay::build(builder).await.map_err(public)?;
                self.controller = Some(Overlay::new(win));
            }
            let controller = self
                .controller
                .as_ref()
                .ok_or_else(|| public(overlay::Error::Window))?;
            if let Err(error) = controller.show(options.placement()).await {
                // 切换桌面层失败时恢复上一次可以正常显示的层级。
                if self.options.enabled && error != overlay::Error::Display {
                    let _ = controller.show(self.options.placement()).await;
                } else if !self.options.enabled {
                    self.controller = None;
                    if let Some(win) = app.get_webview_window(LABEL) {
                        let _ = win.destroy();
                    }
                }
                return Err(public(error));
            }
        }
        self.options = options;
        Ok(())
    }
}

#[tauri::command]
pub async fn overlay_status(app: AppHandle, clock: State<'_, Clock>) -> Result<View, CommandError> {
    let mut active = clock.0.lock().await;
    if active.options.enabled && app.get_webview_window(LABEL).is_none() {
        active.controller = None;
        active.options.enabled = false;
    }
    Ok(active.view(screens()))
}

#[tauri::command]
pub async fn set_overlay(
    app: AppHandle,
    clock: State<'_, Clock>,
    options: Options,
) -> Result<View, CommandError> {
    let mut active = clock.0.lock().await;
    let displays = screens();
    active.validate_display(&options, &displays)?;
    active.apply(&app, options).await?;
    Ok(active.view(displays))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disconnected_choice_survives_other_edits_until_explicitly_changed() {
        let mut session = Session::default();
        session.options.display = Some("external".into());
        let screens = [Screen {
            id: "internal".into(),
            width: 1920,
            height: 1080,
            scale: 1.0,
            primary: true,
        }];
        let mut edit = session.options.clone();
        edit.anchor = Anchor::Left;
        assert!(session.validate_display(&edit, &screens).is_ok());
        assert_eq!(edit.display.as_deref(), Some("external"));
        edit.display = Some("unknown".into());
        assert!(session.validate_display(&edit, &screens).is_err());
        edit.display = Some("internal".into());
        assert!(session.validate_display(&edit, &screens).is_ok());
        edit.display = None;
        assert!(session.validate_display(&edit, &screens).is_ok());
    }

    #[test]
    fn display_enumeration_failure_still_allows_turning_the_clock_off() {
        let mut session = Session::default();
        session.options.enabled = true;
        session.options.display = Some("external".into());
        let view = session.view(vec![]);
        assert!(view.error.is_some());
        let mut edit = view.options;
        assert!(session.validate_display(&edit, &[]).is_err());
        edit.enabled = false;
        assert!(session.validate_display(&edit, &[]).is_ok());
        assert!(session.validate_display(&Options::default(), &[]).is_ok());
    }
}
