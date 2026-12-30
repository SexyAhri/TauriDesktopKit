//! 当前进程的全局快捷键。只接收系统为指定组合键发送的消息。

use std::io;

/// 保留句柄以维持注册。改键时先注册新组合，成功后再替换原句柄。
#[derive(Debug)]
#[must_use = "释放句柄会注销快捷键"]
#[non_exhaustive]
pub struct GlobalShortcut {
    #[cfg(windows)]
    thread_id: u32,
    #[cfg(windows)]
    worker: Option<std::thread::JoinHandle<()>>,
}

impl GlobalShortcut {
    /// 例如 Ctrl+Alt+K。支持 Ctrl、Alt、Shift、Win 加一个字母或数字。
    /// 格式错误返回 InvalidInput，组合键已占用返回 AlreadyExists，其他平台返回 Unsupported。
    /// 回调在后台执行，界面操作可通过 AppHandle::run_on_main_thread 调度。
    pub fn register(
        shortcut: &str,
        on_press: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        #[cfg(windows)]
        {
            native::register(shortcut, on_press)
        }
        #[cfg(not(windows))]
        {
            let _ = (shortcut, on_press);
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

#[cfg(windows)]
mod native {
    use super::GlobalShortcut;
    use std::{
        io,
        ptr::null_mut,
        sync::{mpsc, Arc},
        thread,
    };
    use windows_sys::Win32::{
        Foundation::ERROR_HOTKEY_ALREADY_REGISTERED,
        System::Threading::GetCurrentThreadId,
        UI::{
            Input::KeyboardAndMouse::{
                RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
                MOD_WIN,
            },
            WindowsAndMessaging::{
                GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_HOTKEY, WM_QUIT,
            },
        },
    };

    // 使用空 HWND 时，注册标识只需在本线程内唯一。
    pub(super) const ID: i32 = 1;

    pub(super) fn parse(shortcut: &str) -> io::Result<(u32, u32)> {
        let invalid = io::ErrorKind::InvalidInput;
        let (prefix, key) = shortcut.rsplit_once('+').ok_or(invalid)?;
        let [key] = key.trim().as_bytes() else {
            return Err(invalid.into());
        };
        if !key.is_ascii_alphanumeric() {
            return Err(invalid.into());
        }
        let mut modifiers = 0;
        for part in prefix.split('+') {
            let flag = match part.trim().to_ascii_lowercase().as_str() {
                "ctrl" | "control" => MOD_CONTROL,
                "shift" => MOD_SHIFT,
                "alt" => MOD_ALT,
                "win" => MOD_WIN,
                _ => return Err(invalid.into()),
            };
            if modifiers & flag != 0 {
                return Err(invalid.into());
            }
            modifiers |= flag;
        }
        Ok((modifiers, key.to_ascii_uppercase().into()))
    }

    pub(super) fn register(
        shortcut: &str,
        on_press: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<GlobalShortcut> {
        let (modifiers, key) = parse(shortcut)?;
        let (ready, registered) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("desktop-kit-hotkey".into())
            .spawn(move || {
                let mut msg = MSG::default();
                // 在线程号交给宿主前先创建消息队列，确保立即释放也能收到 WM_QUIT。
                unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE) };
                if unsafe { RegisterHotKey(null_mut(), ID, modifiers | MOD_NOREPEAT, key) } == 0 {
                    let error = io::Error::last_os_error();
                    let _ = ready.send(Err(
                        if error.raw_os_error() == Some(ERROR_HOTKEY_ALREADY_REGISTERED as i32) {
                            io::ErrorKind::AlreadyExists.into()
                        } else {
                            error
                        },
                    ));
                    return;
                }
                if ready.send(Ok(unsafe { GetCurrentThreadId() })).is_ok() {
                    let callback = Arc::new(on_press);
                    while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
                        if msg.message == WM_HOTKEY && msg.wParam == ID as usize {
                            // 注销只等待消息线程。宿主回调即使正在等待主窗也不会阻塞注销。
                            let pending = Arc::downgrade(&callback);
                            tauri::async_runtime::spawn_blocking(move || {
                                if let Some(run) = pending.upgrade() {
                                    run();
                                }
                            });
                        }
                    }
                }
                unsafe { UnregisterHotKey(null_mut(), ID) };
            })?;
        let thread_id = registered.recv().map_err(io::Error::other)??;
        Ok(GlobalShortcut {
            thread_id,
            worker: Some(worker),
        })
    }

    impl Drop for GlobalShortcut {
        fn drop(&mut self) {
            if let Some(worker) = self.worker.take() {
                if !worker.is_finished()
                    && unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) } != 0
                {
                    let _ = worker.join();
                }
            }
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::{native, GlobalShortcut};
    use std::{io, sync::mpsc, time::Duration};
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, VK_9, VK_K},
        WindowsAndMessaging::{PostThreadMessageW, WM_HOTKEY},
    };

    #[test]
    fn parses_modifiers_and_virtual_keys() {
        assert_eq!(
            native::parse(" Alt + cTrL + k ").unwrap(),
            (MOD_CONTROL | MOD_ALT, VK_K.into())
        );
        assert_eq!(
            native::parse("Win+Shift+9").unwrap(),
            (MOD_WIN | MOD_SHIFT, VK_9.into())
        );
    }

    #[test]
    fn rejects_bare_keys_and_malformed_combinations() {
        for key in [
            "",
            "A",
            "+K",
            "Ctrl+",
            "Ctrl++K",
            "Ctrl+Control+K",
            "Alt+中文",
            "Ctrl+K+L",
        ] {
            assert_eq!(
                native::parse(key).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }

    #[test]
    #[ignore = "临时注册一组空闲的 Ctrl+Alt+Shift 组合键，需要可交互的 Windows 桌面"]
    fn windows_registration() -> io::Result<()> {
        let (tx, rx) = mpsc::channel();
        let mut available = None;
        for key in [
            "Ctrl+Alt+Shift+9",
            "Ctrl+Alt+Shift+K",
            "Ctrl+Alt+Shift+J",
            "Ctrl+Alt+Shift+W",
        ] {
            let sender = tx.clone();
            match GlobalShortcut::register(key, move || {
                let _ = sender.send(());
            }) {
                Ok(guard) => {
                    available = Some((key, guard));
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        let (key, guard) = available.ok_or_else(|| {
            io::Error::new(io::ErrorKind::AlreadyExists, "测试候选组合键都被占用")
        })?;
        let conflict = GlobalShortcut::register(key, || {}).unwrap_err();
        assert_eq!(conflict.kind(), io::ErrorKind::AlreadyExists);
        // 往本次注册的私有队列投递消息，验证冲突后回调仍可用，不产生系统键盘输入。
        let (flags, vk) = native::parse(key)?;
        let sent = unsafe {
            PostThreadMessageW(
                guard.thread_id,
                WM_HOTKEY,
                native::ID as usize,
                ((vk << 16) | flags) as isize,
            )
        };
        assert_ne!(sent, 0);
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        drop(guard);
        let _registered_again = GlobalShortcut::register(key, || {})?;
        Ok(())
    }
}

#[cfg(all(test, not(windows)))]
#[test]
fn unavailable_on_other_platforms() {
    let error = GlobalShortcut::register("Ctrl+Alt+K", || {}).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
}
