use super::{Layer, Rect};
use std::{
    io,
    ptr::{null, null_mut},
};
use tauri::{Runtime, WebviewWindow};
use windows_sys::{
    w,
    Win32::{
        Foundation::{GetLastError, SetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Gdi::ScreenToClient,
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
};

fn handle<R: Runtime>(window: &WebviewWindow<R>) -> io::Result<HWND> {
    window.hwnd().map(|h| h.0 as HWND).map_err(io::Error::other)
}

// 保留按下事件给 WebView，避免 Windows 先将浮窗激活。
unsafe extern "system" fn no_activate(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as LRESULT;
    }
    if msg == WM_NCDESTROY {
        unsafe { RemoveWindowSubclass(hwnd, Some(no_activate), id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

struct Desktop {
    parent: HWND,
    after: HWND,
    wallpaper: Option<HWND>,
}

impl Desktop {
    fn locate(prepare: bool) -> Option<Self> {
        unsafe {
            let shell = FindWindowW(w!("Progman"), null());
            if shell.is_null() {
                return None;
            }
            // Explorer 的壁纸层属于非公开约定。仅在显式挂载且找不到宿主时请求创建。
            if prepare {
                SendMessageTimeoutW(shell, 0x052c, 0xD, 1, SMTO_ABORTIFHUNG, 1000, null_mut());
            }
            let mut pid = 0;
            GetWindowThreadProcessId(shell, &mut pid);
            let visible = |hwnd| {
                let mut owner = 0;
                GetWindowThreadProcessId(hwnd, &mut owner);
                pid != 0 && pid == owner && IsWindowVisible(hwnd) != 0
            };
            let icons = |parent| FindWindowExW(parent, null_mut(), w!("SHELLDLL_DefView"), null());
            let worker = |parent, after| FindWindowExW(parent, after, w!("WorkerW"), null());

            // 新版 Explorer 将图标和壁纸置于同一 Progman 下。
            let view = icons(shell);
            let wallpaper = worker(shell, null_mut());
            if GetWindowLongW(shell, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP != 0
                && visible(view)
                && visible(wallpaper)
            {
                return Some(Self {
                    parent: shell,
                    after: view,
                    wallpaper: Some(wallpaper),
                });
            }
            // 旧版的壁纸宿主是图标所在顶层窗口之后的 WorkerW。
            let mut owner = if visible(view) {
                shell
            } else {
                worker(null_mut(), null_mut())
            };
            while !owner.is_null() {
                let next = worker(null_mut(), owner);
                if visible(icons(owner)) && visible(next) {
                    return Some(Self {
                        parent: next,
                        after: HWND_BOTTOM,
                        wallpaper: None,
                    });
                }
                owner = next;
            }
            None
        }
    }

    fn attached(&self, hwnd: HWND) -> bool {
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let required = WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
            if GetParent(hwnd) != self.parent
                || IsWindowVisible(hwnd) == 0
                || GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CHILD == 0
                || ex & (required | WS_EX_TOPMOST) != required
            {
                return false;
            }
            // 图标与壁纸可被 Explorer 重新排序，父句柄相同不足以证明层级正确。
            self.wallpaper.is_none_or(|wallpaper| {
                FindWindowExW(self.parent, hwnd, w!("WorkerW"), null()) == wallpaper
                    && FindWindowExW(self.parent, hwnd, w!("SHELLDLL_DefView"), null()).is_null()
            })
        }
    }
}

pub(super) fn desktop_attached<R: Runtime>(window: &WebviewWindow<R>) -> bool {
    handle(window).is_ok_and(|hwnd| Desktop::locate(false).is_some_and(|host| host.attached(hwnd)))
}

fn style(hwnd: HWND, index: WINDOW_LONG_PTR_INDEX, value: u32) -> io::Result<()> {
    unsafe {
        SetLastError(0);
        if SetWindowLongW(hwnd, index, value as i32) == 0 && GetLastError() != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn conceal(hwnd: HWND) -> io::Result<()> {
    let flags = SWP_HIDEWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER;
    if unsafe { SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, flags) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

// SetParent 不会自动切换 WS_CHILD 和 WS_POPUP。挂载前切换，解除后再恢复。
fn reparent(hwnd: HWND, parent: HWND) -> io::Result<()> {
    unsafe {
        let current = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let child = current & WS_CHILD != 0;
        if !child && parent.is_null() {
            // Tao 即使关闭装饰仍可能保留 WS_CAPTION。浮层的外框须与客户区一致。
            let popup = (current & !WS_OVERLAPPEDWINDOW) | WS_POPUP;
            if current != popup {
                style(hwnd, GWL_STYLE, popup)?;
            }
            return Ok(());
        }
        if child && GetParent(hwnd) == parent {
            return Ok(());
        }
        conceal(hwnd)?;
        let old = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        if !parent.is_null() {
            let flags = SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE;
            if !child && SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags) == 0 {
                return Err(io::Error::last_os_error());
            }
            style(
                hwnd,
                GWL_STYLE,
                (old & !(WS_POPUP | WS_OVERLAPPEDWINDOW)) | WS_CHILD,
            )?;
        }
        SetParent(hwnd, parent);
        let error = io::Error::last_os_error();
        // 原顶层窗口的旧父句柄为 NULL，成功时也可能返回 NULL。
        let actual = GetParent(hwnd);
        if actual != parent && !(parent.is_null() && actual == GetDesktopWindow()) {
            style(hwnd, GWL_STYLE, old)?;
            return Err(error);
        }
        if parent.is_null() {
            style(hwnd, GWL_STYLE, (old & !WS_CHILD) | WS_POPUP)?;
        }
    }
    Ok(())
}

pub(super) fn present<R: Runtime>(
    window: &WebviewWindow<R>,
    rect: Rect,
    layer: Layer,
    pass_through: bool,
) -> io::Result<()> {
    let hwnd = handle(window)?;
    let mut origin = POINT {
        x: rect.x,
        y: rect.y,
    };
    let mut flags = SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED;
    let host = match layer {
        Layer::Desktop => Some(
            Desktop::locate(false)
                .or_else(|| Desktop::locate(true))
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::Unsupported,
                        "找不到可用的 Windows 桌面图标后方图层",
                    )
                })?,
        ),
        _ => None,
    };
    unsafe {
        // 使用固定的过程与编号，同一窗口再次配置时更新已有的子类。
        if SetWindowSubclass(hwnd, Some(no_activate), 1, 0) == 0 {
            return Err(io::Error::other("无法设置非激活浮窗"));
        }
        if host.is_none() {
            reparent(hwnd, null_mut())?;
        }
        let old = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let mut ex = (old
            & !(WS_EX_APPWINDOW | WS_EX_WINDOWEDGE | WS_EX_TRANSPARENT | WS_EX_LAYERED))
            | WS_EX_NOACTIVATE
            | WS_EX_TOOLWINDOW;
        if pass_through || host.is_some() {
            ex |= WS_EX_TRANSPARENT | WS_EX_LAYERED;
        }
        if old != ex {
            style(hwnd, GWL_EXSTYLE, ex)?;
            if ex & WS_EX_LAYERED != 0 && SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        let after = if let Some(host) = &host {
            // 在顶层窗口上初始化透明样式，避免旧版应用清单拒绝分层子窗口。
            reparent(hwnd, host.parent)?;
            if ScreenToClient(host.parent, &mut origin) == 0 {
                return Err(io::Error::last_os_error());
            }
            host.after
        } else {
            let pinned = ex & WS_EX_TOPMOST != 0;
            let pin = layer == Layer::Topmost;
            if pin == pinned && IsWindowVisible(hwnd) != 0 {
                flags |= SWP_NOZORDER;
            }
            if pin {
                HWND_TOPMOST
            } else if pinned {
                HWND_NOTOPMOST
            } else {
                HWND_TOP
            }
        };
        if SetWindowPos(
            hwnd,
            after,
            origin.x,
            origin.y,
            rect.width as i32,
            rect.height as i32,
            flags,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    if host.is_some_and(|host| !host.attached(hwnd)) {
        conceal(hwnd)?;
        reparent(hwnd, null_mut())?;
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "无法确认桌面图层位置",
        ));
    }
    Ok(())
}

pub(super) fn hide<R: Runtime>(window: &WebviewWindow<R>) -> io::Result<()> {
    let hwnd = handle(window)?;
    if unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32 & WS_CHILD != 0 {
        reparent(hwnd, null_mut())
    } else {
        conceal(hwnd)
    }
}
