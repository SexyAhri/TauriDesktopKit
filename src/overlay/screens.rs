use std::io;

/// 物理像素，原点为虚拟桌面的屏幕坐标，允许负坐标。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    /// 当前系统的显示设备名，拓扑变化后可能重新分配。
    pub id: String,
    pub bounds: Rect,
    pub work: Rect,
    pub scale: f64,
    pub primary: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

/// 未指定或显示器已断开时优先选择主屏。
pub fn select<'a>(screens: &'a [Display], id: Option<&str>) -> Option<&'a Display> {
    id.and_then(|id| screens.iter().find(|screen| screen.id == id))
        .or_else(|| screens.iter().find(|screen| screen.primary))
        .or_else(|| screens.first())
}

/// 尺寸与边距用逻辑像素。空间不足时先收窄边距，再缩小浮窗。
pub fn placement(screen: &Display, anchor: Anchor, size: (u32, u32), margin: u32) -> Rect {
    use Anchor::*;
    let work = screen.work;
    let px = |value: u32| (f64::from(value) * screen.scale).round() as u32;
    let width = px(size.0).max(1).min(work.width);
    let height = px(size.1).max(1).min(work.height);
    let dx = work.width - width;
    let dy = work.height - height;
    let margin = px(margin);
    let x = match anchor {
        TopLeft | Left | BottomLeft => margin.min(dx / 2),
        Top | Bottom => dx / 2,
        TopRight | Right | BottomRight => dx - margin.min(dx / 2),
    };
    let y = match anchor {
        TopLeft | Top | TopRight => margin.min(dy / 2),
        Left | Right => dy / 2,
        BottomLeft | Bottom | BottomRight => dy - margin.min(dy / 2),
    };
    Rect {
        x: work.x.saturating_add_unsigned(x),
        y: work.y.saturating_add_unsigned(y),
        width,
        height,
    }
}

#[cfg(any(windows, test))]
impl Rect {
    fn contains_center(self, overlay: Rect) -> bool {
        let x = overlay.x.saturating_add_unsigned(overlay.width / 2);
        let y = overlay.y.saturating_add_unsigned(overlay.height / 2);
        self.x <= x
            && x.abs_diff(self.x) < self.width
            && self.y <= y
            && y.abs_diff(self.y) < self.height
    }

    fn covers(self, bounds: Rect) -> bool {
        self.x <= bounds.x
            && self.y <= bounds.y
            && self.x.saturating_add_unsigned(self.width)
                >= bounds.x.saturating_add_unsigned(bounds.width)
            && self.y.saturating_add_unsigned(self.height)
                >= bounds.y.saturating_add_unsigned(bounds.height)
    }
}

#[cfg(windows)]
pub use native::{displays, fullscreen};

#[cfg(not(windows))]
pub fn displays() -> io::Result<Vec<Display>> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(not(windows))]
pub fn fullscreen(_: &Display, _: Rect) -> bool {
    false
}

#[cfg(windows)]
mod native {
    use super::{io, Display, Rect};
    use std::{mem::size_of, ptr};
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT},
        Graphics::{
            Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
            Gdi::{
                ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
            },
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::{
                EnumWindows, GetClassNameW, GetClientRect, GetShellWindow, GetWindowLongW,
                GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE,
                MONITORINFOF_PRIMARY, WS_EX_TOOLWINDOW,
            },
        },
    };

    impl From<RECT> for Rect {
        fn from(rect: RECT) -> Self {
            Self {
                x: rect.left,
                y: rect.top,
                width: rect.right.abs_diff(rect.left),
                height: rect.bottom.abs_diff(rect.top),
            }
        }
    }

    /// 获取当前显示器快照，主屏在前。Tauri 的每屏 DPI 感知应保持启用。
    pub fn displays() -> io::Result<Vec<Display>> {
        let mut screens = Vec::<Display>::new();
        // 两个枚举 API 都同步回调，只在调用期间借用栈上的上下文。
        let ok = unsafe {
            EnumDisplayMonitors(
                ptr::null_mut(),
                ptr::null(),
                Some(collect),
                ptr::from_mut(&mut screens) as LPARAM,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        screens.sort_by_key(|d| (!d.primary, d.bounds.x, d.bounds.y));
        Ok(screens)
    }

    unsafe extern "system" fn collect(handle: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(handle, &mut info.monitorInfo) } == 0 {
            return 1;
        }
        let mut dpi = 0;
        let mut vertical = 0;
        let ok = unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut vertical) };
        let scale = if ok >= 0 && dpi != 0 {
            f64::from(dpi) / 96.0
        } else {
            1.0
        };
        let screens = unsafe { &mut *(data as *mut Vec<Display>) };
        screens.push(Display {
            id: String::from_utf16_lossy(&info.szDevice)
                .trim_end_matches('\0')
                .to_owned(),
            bounds: info.monitorInfo.rcMonitor.into(),
            work: info.monitorInfo.rcWork.into(),
            scale,
            primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        });
        1
    }

    struct Probe {
        bounds: Rect,
        overlay: Rect,
        covered: bool,
    }

    /// 按 Z 序找到覆盖浮窗中心的首个外部应用，判断其客户区是否覆盖显示器全屏。
    /// 不依赖当前焦点所在显示器，不读取窗口标题。
    pub fn fullscreen(screen: &Display, overlay: Rect) -> bool {
        let mut probe = Probe {
            bounds: screen.bounds,
            overlay,
            covered: false,
        };
        unsafe { EnumWindows(Some(inspect), ptr::from_mut(&mut probe) as LPARAM) };
        probe.covered
    }

    unsafe extern "system" fn inspect(window: HWND, data: LPARAM) -> i32 {
        let probe = unsafe { &mut *(data as *mut Probe) };
        let mut frame = RECT::default();
        let mut pid = 0;
        unsafe {
            if IsWindowVisible(window) == 0
                || IsIconic(window) != 0
                || GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
                || GetWindowRect(window, &mut frame) == 0
                || !Rect::from(frame).contains_center(probe.overlay)
                || GetWindowThreadProcessId(window, &mut pid) == 0
                || pid == std::process::id()
                || window == GetShellWindow()
            {
                return 1;
            }
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED as u32,
                ptr::from_mut(&mut cloaked).cast(),
                size_of::<u32>() as u32,
            );
            let mut class = [0; 64];
            let n = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32);
            if cloaked != 0
                || matches!(
                    String::from_utf16_lossy(&class[..n as usize]).as_str(),
                    "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
                )
            {
                return 1;
            }
            let mut client = RECT::default();
            let mut origin = POINT::default();
            if GetClientRect(window, &mut client) == 0 || ClientToScreen(window, &mut origin) == 0 {
                return 1;
            }
            let client = Rect {
                x: origin.x,
                y: origin.y,
                ..client.into()
            };
            probe.covered = client.covers(probe.bounds);
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display() -> Display {
        let bounds = Rect {
            x: -1920,
            y: -120,
            width: 1920,
            height: 1080,
        };
        Display {
            id: "external".into(),
            bounds,
            work: Rect {
                y: -60,
                height: 1020,
                ..bounds
            },
            scale: 1.5,
            primary: false,
        }
    }

    #[test]
    fn all_edges_respect_scaled_margin_and_top_taskbar() {
        use Anchor::*;
        for (anchor, x, y) in [
            (TopLeft, -1902, -42),
            (Top, -1110, -42),
            (TopRight, -318, -42),
            (Left, -1902, 405),
            (Right, -318, 405),
            (BottomLeft, -1902, 852),
            (Bottom, -1110, 852),
            (BottomRight, -318, 852),
        ] {
            let rect = placement(&display(), anchor, (200, 60), 12);
            assert_eq!(
                rect,
                Rect {
                    x,
                    y,
                    width: 300,
                    height: 90
                }
            );
        }
    }

    #[test]
    fn disconnect_falls_back_to_primary_and_recomputes_size() {
        let mut primary = display();
        primary.id = "primary".into();
        primary.primary = true;
        primary.scale = 1.25;
        primary.work = Rect {
            x: 36,
            y: 0,
            width: 180,
            height: 86,
        };
        let screens = [display(), primary];
        let target = Some("external");
        assert_eq!(select(&screens, target), Some(&screens[0]));
        assert_eq!(select(&screens, None), Some(&screens[1]));
        assert_eq!(select(&[], target), None);
        let next = select(&screens[1..], target).unwrap();
        assert_eq!(
            placement(next, Anchor::TopRight, (200, 60), 12),
            Rect {
                x: 36,
                y: 5,
                width: 180,
                height: 75
            }
        );
    }

    #[test]
    fn fullscreen_uses_monitor_bounds_and_visible_anchor_not_work_area() {
        let screen = display();
        let overlay = placement(&screen, Anchor::Top, (200, 60), 12);
        assert!(screen.work.contains_center(overlay));
        assert!(!screen.work.covers(screen.bounds));
        assert!(screen.bounds.covers(screen.bounds));
        assert!(!Rect {
            x: 0,
            ..screen.bounds
        }
        .contains_center(overlay));
        assert!(!Rect {
            y: 200,
            ..screen.work
        }
        .contains_center(overlay));
    }
}
