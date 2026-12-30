//! Native tray activation. Applications keep their own menu and exit policy.

use tauri::{
    image::Image,
    menu::Menu,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, Runtime, Window, WindowEvent,
};

/// Left release opens the product UI, right click opens the supplied menu.
/// Add application menu handlers and call `.build(app)?` during setup.
pub fn launcher<R, F>(
    id: &str,
    tooltip: &str,
    icon: Image<'_>,
    menu: &Menu<R>,
    open: F,
) -> TrayIconBuilder<R>
where
    R: Runtime,
    F: Fn(&AppHandle<R>) + Send + Sync + 'static,
{
    TrayIconBuilder::with_id(id)
        .icon(icon)
        .tooltip(tooltip)
        .menu(menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(move |tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                open(tray.app_handle());
            }
        })
}

/// Call only for a window that opted into close-to-tray. When the tray
/// was removed or hiding fails, keep the normal close path available.
pub fn hide_on_close<R: Runtime>(
    window: &Window<R>,
    event: &WindowEvent,
    tray_id: &str,
) -> tauri::Result<()> {
    if let WindowEvent::CloseRequested { api, .. } = event {
        if window.app_handle().tray_by_id(tray_id).is_some() {
            window.hide()?;
            api.prevent_close();
        }
    }
    Ok(())
}
