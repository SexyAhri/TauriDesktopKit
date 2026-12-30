//! 普通工作窗口的启动布局与显式唤起。
mod exit;
pub use exit::ExitRequests;
#[cfg(feature = "window-reuse")]
mod idle;
#[cfg(feature = "window-reuse")]
pub use idle::IdleWindow;

use tauri::{
    async_runtime::Mutex, utils::config::WindowConfig, AppHandle, LogicalSize, Manager,
    PhysicalPosition, PhysicalSize, Runtime, WebviewWindow, WebviewWindowBuilder,
};

#[derive(Debug, PartialEq)]
pub(crate) struct Axis {
    pub(crate) position: i32,
    pub(crate) inner: u32,
    pub(crate) minimum: u32,
}

// 工作区、边框和最终位置都用物理像素，每个逻辑尺寸只转换一次。
pub(crate) fn fit_axis(
    origin: i32,
    extent: u32,
    frame: u32,
    scale: f64,
    preferred: u32,
    minimum: u32,
    margin: u32,
) -> Axis {
    let pixels = |value: u32| (f64::from(value) * scale).round() as u32;
    let room = extent.saturating_sub(frame);
    let minimum = pixels(minimum).clamp(1, room.max(1));
    let available = room
        .saturating_sub(pixels(margin).saturating_mul(2))
        .max(minimum);
    let inner = pixels(preferred).clamp(minimum, available);
    Axis {
        position: origin.saturating_add_unsigned(room.saturating_sub(inner) / 2),
        inner,
        minimum,
    }
}

// 按逻辑单位提交约束，窗口拖到另一种 DPI 的屏幕时由系统重算像素。
pub(crate) fn logical_minimum(
    requested: (u32, u32),
    fitted: (u32, u32),
    scale: f64,
) -> LogicalSize<f64> {
    let axis = |value: u32, limit: u32| {
        let value = f64::from(value.max(1));
        if (value * scale).round() > f64::from(limit) {
            f64::from(limit) / scale
        } else {
            value
        }
    };
    LogicalSize::new(axis(requested.0, fitted.0), axis(requested.1, fitted.1))
}

/// 启动时在当前显示器的工作区内居中普通窗口，不显示或聚焦窗口。
///
/// `preferred` 和 `minimum` 是客户区逻辑宽高，`margin` 是每边的逻辑留白。
/// 屏幕较小时同步下调最小尺寸。当前显示器不可用时回退到主显示器，
/// 两者都不存在时保留原布局。只在首次创建时调用，避免覆盖用户调整。
pub fn fit_window<R: Runtime>(
    window: &WebviewWindow<R>,
    preferred: (u32, u32),
    minimum: (u32, u32),
    margin: u32,
) -> tauri::Result<()> {
    let monitor = match window.current_monitor()? {
        Some(monitor) => monitor,
        None => match window.primary_monitor()? {
            Some(monitor) => monitor,
            None => return Ok(()),
        },
    };
    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    // Tauri 设置的是客户区尺寸，定位的是外框左上角。实测标题栏和边框占用。
    let outer = window.outer_size()?;
    let inner = window.inner_size()?;
    let x = fit_axis(
        area.position.x,
        area.size.width,
        outer.width.saturating_sub(inner.width),
        scale,
        preferred.0,
        minimum.0,
        margin,
    );
    let y = fit_axis(
        area.position.y,
        area.size.height,
        outer.height.saturating_sub(inner.height),
        scale,
        preferred.1,
        minimum.1,
        margin,
    );

    window.set_min_size(Some(logical_minimum(
        minimum,
        (x.minimum, y.minimum),
        scale,
    )))?;
    window.set_size(PhysicalSize::new(x.inner, y.inner))?;
    window.set_position(PhysicalPosition::new(x.position, y.position))
}

fn adjacent_x(
    origin: i32,
    extent: u32,
    anchor: i32,
    width: u32,
    companion: u32,
    gap: u32,
) -> Option<i32> {
    let end = origin.checked_add_unsigned(extent.checked_sub(companion)?)?;
    let right = anchor
        .checked_add_unsigned(width)
        .and_then(|x| x.checked_add_unsigned(gap));
    let left = anchor
        .checked_sub_unsigned(companion)
        .and_then(|x| x.checked_sub_unsigned(gap));
    [right, left]
        .into_iter()
        .flatten()
        .find(|x| (origin..=end).contains(x))
}

/// 工具窗第一次创建时，优先在工作窗右侧、其次左侧对齐。两侧不足则在该屏居中。
/// margin 与 gap 均为逻辑像素。不移动或缩放工作窗。
pub fn fit_configured_beside<R: Runtime>(
    window: &WebviewWindow<R>,
    anchor: &WebviewWindow<R>,
    margin: u32,
    gap: u32,
) -> tauri::Result<()> {
    let Some(monitor) = anchor.current_monitor()? else {
        return fit_configured(window, margin);
    };
    let area = monitor.work_area();
    if window.current_monitor()?.as_ref().map(|m| *m.position()) != Some(*monitor.position()) {
        window.set_position(area.position)?;
    }
    fit_configured(window, margin)?;
    let pos = anchor.outer_position()?;
    let size = window.outer_size()?;
    let gap = (f64::from(gap) * monitor.scale_factor()).round() as u32;
    if let Some(x) = adjacent_x(
        area.position.x,
        area.size.width,
        pos.x,
        anchor.outer_size()?.width,
        size.width,
        gap,
    ) {
        let bottom = area
            .position
            .y
            .saturating_add_unsigned(area.size.height.saturating_sub(size.height));
        window.set_position(PhysicalPosition::new(
            x,
            pos.y.clamp(area.position.y, bottom),
        ))?;
    }
    Ok(())
}

/// 按 tauri.conf.json 中的初始逻辑尺寸适配已声明的窗口。
/// 动态创建的窗口使用 fit_window 并由调用方提供尺寸。
pub fn fit_configured<R: Runtime>(window: &WebviewWindow<R>, margin: u32) -> tauri::Result<()> {
    let config = configured(window.app_handle(), window.label())?;
    fit_window(
        window,
        (config.width.round() as u32, config.height.round() as u32),
        (
            config.min_width.unwrap_or(1.0).round() as u32,
            config.min_height.unwrap_or(1.0).round() as u32,
        ),
        margin,
    )
}

pub(crate) fn configured<'a, R: Runtime>(
    app: &'a AppHandle<R>,
    label: &str,
) -> tauri::Result<&'a WindowConfig> {
    app.config()
        .app
        .windows
        .iter()
        .find(|entry| entry.label == label)
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("窗口 {label} 未在配置中声明"),
            )
            .into()
        })
}

/// 完成普通布局后再显示。在 Windows 隐藏期最大化会丢失「还原」所需的普通坐标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum ShowState {
    Normal,
    Maximized,
}

impl ShowState {
    pub fn show<R: Runtime>(self, window: &WebviewWindow<R>) -> tauri::Result<()> {
        window.show()?;
        if self == Self::Maximized {
            window.maximize()?;
        }
        Ok(())
    }
}

/// 每个按需打开的交互窗口共享一个实例。标签由宿主指定，配置中设置 create: false。
/// 在异步命令或后台任务中调用，避免 Windows 同步事件回调等待 WebView2。
pub struct WindowLauncher {
    label: String,
    opening: Mutex<()>,
}

impl WindowLauncher {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            opening: Mutex::new(()),
        }
    }

    /// 串行处理打开请求，仅在新建且尚未展示时运行初始化。已有窗口只唤起。
    pub async fn open<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        initialize: impl FnOnce(&WebviewWindow<R>) -> tauri::Result<ShowState>,
    ) -> tauri::Result<()> {
        let _guard = self.opening.lock().await;
        if let Some(window) = app.get_webview_window(&self.label) {
            return reveal(&window);
        }
        let config = configured(app, &self.label)?;
        let window = WebviewWindowBuilder::from_config(app, config)?
            .visible(false)
            .build()?;
        if let Err(error) = initialize(&window)
            .and_then(|state| state.show(&window))
            .and_then(|_| window.set_focus())
        {
            let _ = window.destroy();
            return Err(error);
        }
        Ok(())
    }
}

/// 用户明确要求打开主窗口时调用，例如单击托盘或再次启动应用。
/// 会请求输入焦点，非激活浮层应保留自己的显示逻辑。
pub fn reveal<R: Runtime>(window: &WebviewWindow<R>) -> tauri::Result<()> {
    window.show()?;
    if window.is_minimized()? {
        window.unminimize()?;
    }
    window.set_focus()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centers_outer_frame_on_negative_origin_monitor() {
        let x = fit_axis(-1920, 1920, 24, 1.5, 1000, 600, 20);
        assert_eq!(x.position, -1722);
        assert_eq!(x.inner, 1500);
        assert_eq!(x.minimum, 900);
    }

    #[test]
    fn leaves_room_for_top_taskbar_and_title_bar_on_small_screen() {
        let y = fit_axis(48, 720, 60, 1.5, 800, 400, 16);
        assert_eq!(y.position, 72);
        assert_eq!(y.inner, 612);
        assert_eq!(y.minimum, 600);
        assert_eq!(y.position + 60 + y.inner as i32, 48 + 720 - 24);
    }

    #[test]
    fn preserves_minimum_before_margin_and_keeps_constraints_logical() {
        let axis = fit_axis(0, 360, 0, 1.0, 720, 340, 16);
        assert_eq!((axis.position, axis.inner, axis.minimum), (10, 340, 340));
        let small = fit_axis(48, 720, 60, 1.5, 800, 600, 16);
        assert_eq!((small.position, small.inner, small.minimum), (48, 660, 660));
        let size = logical_minimum((341, 600), (511, 660), 1.5);
        assert_eq!(size.height, 440.0);
        assert_eq!(logical_minimum((341, 400), (426, 500), 1.25).width, 341.0);
    }

    #[test]
    fn adjacent_tool_prefers_right_then_left_without_overflowing() {
        assert_eq!(adjacent_x(0, 1920, 592, 736, 576, 8), Some(1336));
        assert_eq!(adjacent_x(-1920, 1920, -780, 736, 576, 8), Some(-1364));
        assert_eq!(adjacent_x(0, 1366, 315, 736, 576, 8), None);
        assert_eq!(adjacent_x(0, 500, 4, 400, 576, 8), None);
    }

    #[test]
    fn honors_minimum_and_rounds_fractional_scale_once() {
        let x = fit_axis(0, 1000, 0, 1.25, 400, 510, 0);
        assert_eq!(x.inner, 638);
        assert_eq!(x.minimum, 638);
        assert_eq!(x.position, 181);
    }

    #[test]
    fn insufficient_space_never_creates_a_zero_sized_client() {
        let tiny = fit_axis(0, 40, 36, 2.0, 300, 120, 24);
        assert_eq!((tiny.inner, tiny.minimum), (4, 4));
        let axis = fit_axis(0, 40, 40, 2.0, 300, 120, 24);
        assert_eq!(axis.inner, 1);
        assert_eq!(axis.minimum, 1);
    }
}
