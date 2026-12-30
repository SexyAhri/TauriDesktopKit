//! 可选的普通窗口位置记忆。宿主决定哪些窗口参与，以及何时写入磁盘。
mod geometry;

use crate::{preferences::PreferencesFile, window};
use geometry::{Placement, Screen};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io,
    sync::{Arc, Mutex},
};
use tauri::{
    AppHandle, Manager, Monitor, PhysicalPosition, PhysicalSize, Runtime, WebviewWindow,
    WindowEvent,
};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct Record {
    normal: Placement,
    maximized: bool,
}

type Records = BTreeMap<String, Record>;

#[derive(Default)]
struct Layouts {
    records: Records,
    dirty: bool,
}

impl Layouts {
    fn remember(&mut self, label: &str, normal: Placement) {
        let record = Record {
            normal,
            maximized: false,
        };
        if self.records.get(label) != Some(&record) {
            self.records.insert(label.to_owned(), record);
            self.dirty = true;
        }
    }

    fn maximize(&mut self, label: &str) {
        // 最大化时只更新标记，绝不能用铺满屏幕的外框替换普通布局。
        if let Some(record) = self.records.get_mut(label) {
            self.dirty |= !record.maximized;
            record.maximized = true;
        }
    }
}

/// 同一个配置文件只创建一个实例，用于管理多个不同标签的窗口。
pub struct WindowState {
    file: PreferencesFile,
    layouts: Arc<Mutex<Layouts>>,
    writer: Mutex<()>,
}

impl WindowState {
    /// 从应用配置目录读取 window-state.json。读取失败时宿主可退回 fit_configured。
    pub fn for_app<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Self> {
        let path = crate::paths::Directory::Config
            .resolve(app)?
            .join("window-state.json");
        Ok(Self::load(PreferencesFile::new(path))?)
    }

    /// 记录损坏时返回错误，不创建会覆盖原件的空实例。
    pub fn load(file: PreferencesFile) -> io::Result<Self> {
        let records: Records = file.load()?;
        if records.values().any(|record| !record.normal.valid()) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "窗口布局无效"));
        }
        Ok(Self {
            file,
            layouts: Arc::new(Mutex::new(Layouts {
                records,
                dirty: false,
            })),
            writer: Mutex::new(()),
        })
    }

    /// 每个新建的配置窗口在显示前调用一次。仅跟踪此窗口实例，不拦截关闭。
    pub fn restore_and_track<R: Runtime>(
        &self,
        win: &WebviewWindow<R>,
        margin: u32,
    ) -> tauri::Result<window::ShowState> {
        self.restore_with(win, margin, window::fit_configured)
    }

    /// 仅在首次启动或原屏找不到时调用宿主的默认布局函数。
    pub fn restore_with<R: Runtime>(
        &self,
        win: &WebviewWindow<R>,
        margin: u32,
        fallback: impl FnOnce(&WebviewWindow<R>, u32) -> tauri::Result<()>,
    ) -> tauri::Result<window::ShowState> {
        let saved = self
            .layouts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .records
            .get(win.label())
            .cloned();
        let mut restored = false;
        if let Some(record) = &saved {
            restored = restore_normal(win, &record.normal, margin)?;
        }
        if !restored {
            fallback(win, margin)?;
        }
        observe(win, &self.layouts)?;
        let layouts = Arc::clone(&self.layouts);
        let tracked = win.clone();
        win.on_window_event(move |event| {
            if matches!(
                event,
                WindowEvent::Moved(_)
                    | WindowEvent::Resized(_)
                    | WindowEvent::ScaleFactorChanged { .. }
            ) {
                // 窗口销毁过程中查询可能失败，保留最后一次有效的布局。
                let _ = observe(&tracked, &layouts);
            }
        });
        Ok(if saved.is_some_and(|record| record.maximized) {
            // setup 中的第一次最大化可能早于 Wry 的异步监听注册。
            // 此时普通布局仅是还原目标，继续保留上次的最大化状态。
            self.layouts
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .maximize(win.label());
            window::ShowState::Maximized
        } else {
            window::ShowState::Normal
        })
    }

    /// 在关闭或退出时调用。串行写入完整快照，磁盘操作期间仍允许移动窗口。
    pub fn flush(&self) -> io::Result<()> {
        let _writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let snapshot = {
            let layouts = self.layouts.lock().unwrap_or_else(|e| e.into_inner());
            if !layouts.dirty {
                return Ok(());
            }
            layouts.records.clone()
        };
        self.file.save(&snapshot)?;
        let mut layouts = self.layouts.lock().unwrap_or_else(|e| e.into_inner());
        layouts.dirty = layouts.records != snapshot;
        Ok(())
    }
}

fn screen(monitor: &Monitor) -> Screen {
    let area = monitor.work_area();
    Screen {
        name: monitor.name().cloned(),
        origin: (area.position.x, area.position.y),
        extent: (area.size.width, area.size.height),
        scale: monitor.scale_factor(),
    }
}

fn restore_normal<R: Runtime>(
    win: &WebviewWindow<R>,
    saved: &Placement,
    margin: u32,
) -> tauri::Result<bool> {
    let config = window::configured(win.app_handle(), win.label())?;
    let minimum = (
        config.min_width.unwrap_or(1.0).round() as u32,
        config.min_height.unwrap_or(1.0).round() as u32,
    );
    let screens: Vec<_> = win.available_monitors()?.iter().map(screen).collect();
    let Some(index) = geometry::select_screen(saved, &screens) else {
        return Ok(false);
    };
    let target = &screens[index];
    // 先切换到目标屏，待系统更新 DPI 后测量该屏上的非客户区。
    if win.current_monitor()?.as_ref().map(screen).as_ref() != Some(target) {
        win.set_position(PhysicalPosition::new(target.origin.0, target.origin.1))?;
    }
    let outer = win.outer_size()?;
    let inner = win.inner_size()?;
    let frame = (
        outer.width.saturating_sub(inner.width),
        outer.height.saturating_sub(inner.height),
    );
    let Some(bounds) = geometry::restore(saved, target, frame, minimum, margin) else {
        return Ok(false);
    };
    win.set_min_size(Some(window::logical_minimum(
        minimum,
        bounds.minimum,
        target.scale,
    )))?;
    win.set_size(PhysicalSize::new(bounds.inner.0, bounds.inner.1))?;
    win.set_position(PhysicalPosition::new(bounds.position.0, bounds.position.1))?;
    Ok(true)
}

fn observe<R: Runtime>(win: &WebviewWindow<R>, layouts: &Mutex<Layouts>) -> tauri::Result<()> {
    if win.is_minimized()? || win.is_fullscreen()? {
        return Ok(());
    }
    if maximized(win)? {
        layouts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .maximize(win.label());
        return Ok(());
    }
    if let Some(monitor) = win.current_monitor()? {
        let position = win.outer_position()?;
        let inner = win.inner_size()?;
        if let Some(normal) = geometry::capture(
            &screen(&monitor),
            (position.x, position.y),
            (inner.width, inner.height),
        ) {
            layouts
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remember(win.label(), normal);
        }
    }
    Ok(())
}

#[cfg(windows)]
fn maximized<R: Runtime>(win: &WebviewWindow<R>) -> tauri::Result<bool> {
    // WM_WINDOWPOSCHANGED 可先于 WM_SIZE，此时 tao 缓存的最大化标记尚未更新。
    let hwnd = win.hwnd()?;
    // SAFETY: 仅查询当前窗口的句柄，不保留它，也不读取调用方提供的指针。
    Ok(unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsZoomed(hwnd.0) } != 0)
}

#[cfg(not(windows))]
fn maximized<R: Runtime>(win: &WebviewWindow<R>) -> tauri::Result<bool> {
    win.is_maximized()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn placement(x: i32) -> Placement {
        let monitor = Screen {
            name: None,
            origin: (0, 0),
            extent: (1920, 1080),
            scale: 1.0,
        };
        geometry::capture(&monitor, (x, 24), (560, 440)).unwrap()
    }

    #[test]
    fn independent_labels_and_normal_bounds_survive_maximize_and_reload() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("layout.json");
        let file = PreferencesFile::new(&path);
        let state = WindowState::load(file.clone())?;
        state.flush()?;
        assert!(!path.exists());
        {
            let mut layouts = state.layouts.lock().unwrap();
            layouts.remember("main", placement(12));
            layouts.remember("logs", placement(780));
            layouts.maximize("logs");
            layouts.maximize("unknown");
        }
        assert!(!path.exists());
        state.flush()?;
        let reloaded = WindowState::load(file)?;
        let mut layouts = reloaded.layouts.lock().unwrap();
        assert_eq!(layouts.records.len(), 2);
        assert_eq!(layouts.records["main"].normal, placement(12));
        assert!(!layouts.records["main"].maximized);
        assert!(layouts.records["logs"].maximized);
        assert_eq!(layouts.records["logs"].normal, placement(780));
        layouts.remember("logs", placement(780));
        assert!(!layouts.records["logs"].maximized);
        Ok(())
    }

    #[test]
    fn rejects_bad_json_and_invalid_screen_without_overwriting() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("layout.json");
        let mut bad = serde_json::json!({"logs":{"normal":placement(12),"maximized":false}});
        bad["logs"]["normal"]["screen"]["scale"] = 0.into();
        for data in ["{".to_owned(), bad.to_string()] {
            fs::write(&path, &data)?;
            assert!(WindowState::load(PreferencesFile::new(&path)).is_err());
            assert_eq!(fs::read_to_string(&path)?, data);
        }
        Ok(())
    }

    #[test]
    fn failed_flush_is_retried() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("layout.json");
        let state = WindowState::load(PreferencesFile::new(&path))?;
        state
            .layouts
            .lock()
            .unwrap()
            .remember("main", placement(17));
        fs::create_dir(&path)?;
        assert!(state.flush().is_err());
        fs::remove_dir(&path)?;
        state.flush()?;
        assert_eq!(
            PreferencesFile::new(path).load::<Records>()?["main"].normal,
            placement(17)
        );
        Ok(())
    }
}
