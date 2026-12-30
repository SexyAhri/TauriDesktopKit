//! Windows 当前用户登录启动。查询不会创建登录项，设置仅由用户显式触发。

use std::io;
use tauri::{AppHandle, Runtime};

/// 查询本应用的登录项。系统禁止启动时返回 PermissionDenied，
/// 同名项指向另一命令时返回 AlreadyExists，其他平台返回 Unsupported。
pub fn is_enabled<R: Runtime>(app: &AppHandle<R>) -> io::Result<bool> {
    registration(app, None)
}

/// 设置并回读登录项。只管理当前应用标识对应的、带引号的当前程序路径。
pub fn set_enabled<R: Runtime>(app: &AppHandle<R>, enabled: bool) -> io::Result<bool> {
    registration(app, Some(enabled))
}

#[cfg(not(windows))]
fn registration<R: Runtime>(_: &AppHandle<R>, _: Option<bool>) -> io::Result<bool> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(windows)]
fn registration<R: Runtime>(app: &AppHandle<R>, requested: Option<bool>) -> io::Result<bool> {
    let name = &app.config().identifier;
    if name.is_empty() || name.contains('\0') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let path = std::env::current_exe()?;
    let executable = path.to_str().ok_or(io::ErrorKind::InvalidData)?;
    entry::apply(&mut registry::UserEntry(name), executable, requested)
}

#[cfg(any(windows, test))]
mod entry {
    use std::io;

    pub(super) trait Store {
        fn command(&self) -> io::Result<Option<String>>;
        fn allowed(&self) -> io::Result<bool>;
        fn write(&mut self, command: Option<&str>) -> io::Result<()>;
    }

    // 只识别常见的已启用状态。未知格式不视为可覆盖的授权。
    pub(super) fn approved(bytes: &[u8]) -> bool {
        matches!(bytes, [2 | 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
    }

    fn status(store: &impl Store, expected: &str) -> io::Result<bool> {
        let command = store.command()?;
        if command.as_deref().is_some_and(|value| value != expected) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        if !store.allowed()? {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(command.is_some())
    }

    pub(super) fn apply(
        store: &mut impl Store,
        executable: &str,
        requested: Option<bool>,
    ) -> io::Result<bool> {
        let command = format!("\"{executable}\"");
        let current = status(store, &command)?;
        let Some(enabled) = requested.filter(|&enabled| enabled != current) else {
            return Ok(current);
        };
        store.write(enabled.then_some(command.as_str()))?;
        if status(store, &command)? != enabled {
            return Err(io::Error::other("登录启动状态与请求不符"));
        }
        Ok(enabled)
    }
}

#[cfg(windows)]
mod registry {
    use super::entry::{approved, Store};
    use std::io;
    use windows_registry::{Type, Value, CURRENT_USER};

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVAL: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    // windows-registry 返回 HRESULT，io::ErrorKind 需要原始 Win32 错误码。
    fn win32<T>(result: windows_registry::Result<T>) -> io::Result<T> {
        result.map_err(|error| {
            let code = error.code().0;
            if code as u32 >> 16 == 0x8007 {
                io::Error::from_raw_os_error(code & 0xffff)
            } else {
                io::Error::from_raw_os_error(code)
            }
        })
    }

    pub(super) struct UserEntry<'a>(pub(super) &'a str);

    impl UserEntry<'_> {
        fn read(&self, path: &str) -> io::Result<Option<Value>> {
            match win32(
                CURRENT_USER
                    .open(path)
                    .and_then(|key| key.get_value(self.0)),
            ) {
                Ok(value) => Ok(Some(value)),
                Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(err) => Err(err),
            }
        }
    }

    impl Store for UserEntry<'_> {
        fn command(&self) -> io::Result<Option<String>> {
            let Some(value) = self.read(RUN)? else {
                return Ok(None);
            };
            if value.ty() != Type::String {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            win32(String::try_from(value)).map(Some)
        }

        fn allowed(&self) -> io::Result<bool> {
            Ok(self
                .read(APPROVAL)?
                .is_none_or(|value| value.ty() == Type::Bytes && approved(&value)))
        }

        fn write(&mut self, command: Option<&str>) -> io::Result<()> {
            match command {
                Some(value) => win32(
                    CURRENT_USER
                        .create(RUN)
                        .and_then(|key| key.set_string(self.0, value)),
                ),
                None => win32(
                    CURRENT_USER
                        .options()
                        .write()
                        .open(RUN)
                        .and_then(|key| key.remove_value(self.0)),
                ),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::entry::{apply, approved, Store};
    use std::io::{self, ErrorKind};

    const EXE: &str = r"C:\Program Files\示例\App.exe";

    #[derive(Default)]
    struct Memory {
        command: Option<String>,
        blocked: bool,
        ignore_writes: bool,
        writes: usize,
    }

    impl Store for Memory {
        fn command(&self) -> io::Result<Option<String>> {
            Ok(self.command.clone())
        }
        fn allowed(&self) -> io::Result<bool> {
            Ok(!self.blocked)
        }
        fn write(&mut self, command: Option<&str>) -> io::Result<()> {
            self.writes += 1;
            if !self.ignore_writes {
                self.command = command.map(str::to_owned);
            }
            Ok(())
        }
    }

    #[test]
    fn only_changes_an_explicitly_requested_state() -> io::Result<()> {
        let mut store = Memory::default();
        assert!(!apply(&mut store, EXE, None)?);
        assert!(!apply(&mut store, EXE, Some(false))?);
        assert_eq!(store.writes, 0);
        assert!(apply(&mut store, EXE, Some(true))?);
        assert_eq!(
            store.command.as_deref(),
            Some(r#""C:\Program Files\示例\App.exe""#)
        );
        assert!(apply(&mut store, EXE, Some(true))?);
        assert!(!apply(&mut store, EXE, Some(false))?);
        assert_eq!(store.writes, 2);
        assert_eq!(store.command, None);
        Ok(())
    }

    #[test]
    fn never_overwrites_or_removes_another_command() {
        let mut store = Memory {
            command: Some(r#""C:\Other\App.exe""#.into()),
            ..Memory::default()
        };
        for request in [None, Some(false), Some(true)] {
            assert_eq!(
                apply(&mut store, EXE, request).unwrap_err().kind(),
                ErrorKind::AlreadyExists
            );
        }
        assert_eq!(store.writes, 0);
    }

    #[test]
    fn respects_windows_disable_and_unknown_status() {
        assert!(approved(&[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(!approved(&[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(!approved(&[]));
        let mut store = Memory {
            blocked: true,
            ..Memory::default()
        };
        assert_eq!(
            apply(&mut store, EXE, Some(true)).unwrap_err().kind(),
            ErrorKind::PermissionDenied
        );
        assert_eq!(store.writes, 0);
    }

    #[test]
    fn reports_a_mismatched_readback() {
        let mut store = Memory {
            ignore_writes: true,
            ..Memory::default()
        };
        assert_eq!(
            apply(&mut store, EXE, Some(true)).unwrap_err().kind(),
            ErrorKind::Other
        );
        assert_eq!(store.writes, 1);
    }
}
