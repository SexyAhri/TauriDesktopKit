use serde::Serialize;
use std::{
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{AppHandle, DragDropEvent, Manager, State, WebviewWindow, Window, WindowEvent};
use tauri_desktop_kit::{
    clipboard, errors::CommandError, files, notification, shortcut::GlobalShortcut,
};

const LIMIT: usize = 1024 * 1024;
const EXTENSIONS: &[&str] = &["txt", "md"];
const KEYS: &[&str] = &["Ctrl+Alt+K", "Ctrl+Alt+J", "Ctrl+Alt+Shift+K"];

#[derive(Default)]
pub struct Tools {
    shortcut: Mutex<Option<(String, GlobalShortcut)>>,
    dropped: Mutex<DropSlot>,
}

impl Tools {
    pub fn unregister(&self) {
        if let Ok(mut current) = self.shortcut.lock() {
            current.take();
        }
    }
}

#[derive(Serialize)]
pub struct ShortcutState {
    choices: &'static [&'static str],
    selected: Option<String>,
}

fn unavailable() -> CommandError {
    CommandError::new("tools.unavailable", "操作暂时不可用，请重试。")
}

#[tauri::command]
pub fn text_shortcut(tools: State<'_, Tools>) -> Result<ShortcutState, CommandError> {
    let current = tools.shortcut.lock().map_err(|_| unavailable())?;
    Ok(ShortcutState {
        choices: KEYS,
        selected: current.as_ref().map(|(key, _)| key.clone()),
    })
}

#[tauri::command]
pub fn set_text_shortcut(
    app: AppHandle,
    tools: State<'_, Tools>,
    key: Option<String>,
) -> Result<(), CommandError> {
    let mut current = tools.shortcut.lock().map_err(|_| unavailable())?;
    let Some(key) = key else {
        current.take();
        return Ok(());
    };
    if !KEYS.contains(&key.as_str()) {
        return Err(CommandError::new(
            "shortcut.invalid",
            "请选择列表中的组合键。",
        ));
    }
    if current.as_ref().is_some_and(|(old, _)| *old == key) {
        return Ok(());
    }
    // 新组合键注册成功后再释放原句柄。
    let handle = GlobalShortcut::register(&key, move || {
        let target = app.clone();
        let _ = app.run_on_main_thread(move || super::open(&target));
    })
    .map_err(|error| match error.kind() {
        ErrorKind::AlreadyExists => {
            CommandError::new("shortcut.conflict", "该组合键已被占用，请换一个。")
        }
        ErrorKind::PermissionDenied => {
            CommandError::new("shortcut.denied", "系统禁止使用该组合键。")
        }
        _ => CommandError::new("shortcut.register", "无法启用快捷键，请换一个或重试。"),
    })?;
    *current = Some((key, handle));
    Ok(())
}

fn size_error() -> CommandError {
    CommandError::new("text.size", "文本不能超过 1 MiB。")
}

fn validate_text(text: &str) -> Result<(), CommandError> {
    if text.len() > LIMIT {
        return Err(size_error());
    }
    if text.contains('\0') {
        return Err(CommandError::new("text.nul", "文本中包含空字符。"));
    }
    Ok(())
}

fn clipboard_error(error: io::Error) -> CommandError {
    match error.kind() {
        ErrorKind::FileTooLarge => size_error(),
        ErrorKind::NotFound | ErrorKind::InvalidData => {
            CommandError::new("clipboard.text", "剪贴板中没有可用的文本。")
        }
        ErrorKind::WouldBlock => {
            CommandError::new("clipboard.busy", "剪贴板正被占用，请稍后重试。")
        }
        _ => CommandError::new("clipboard.access", "无法访问剪贴板，请检查系统权限。"),
    }
}

#[tauri::command]
pub async fn paste_text() -> Result<String, CommandError> {
    tauri::async_runtime::spawn_blocking(|| clipboard::read_text(LIMIT).map_err(clipboard_error))
        .await
        .map_err(|_| unavailable())?
}

#[tauri::command]
pub async fn copy_text(text: String) -> Result<(), CommandError> {
    validate_text(&text)?;
    tauri::async_runtime::spawn_blocking(move || {
        clipboard::write_text(&text).map_err(clipboard_error)
    })
    .await
    .map_err(|_| unavailable())?
}

#[derive(Serialize)]
pub struct Document {
    name: String,
    text: String,
}

fn filename(path: &Path) -> Result<String, CommandError> {
    if !path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e)))
    {
        return Err(CommandError::new("file.type", "请选择 .txt 或 .md 文件。"));
    }
    Ok(path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned())
}

fn load(path: PathBuf) -> Result<Document, CommandError> {
    let name = filename(&path)?;
    let text = files::read_text(&path, LIMIT).map_err(|error| match error.kind() {
        ErrorKind::FileTooLarge => size_error(),
        ErrorKind::InvalidData => CommandError::new("file.encoding", "请使用 UTF-8 编码的纯文本。"),
        _ => CommandError::new("file.read", "无法读取文件，请检查文件和权限。"),
    })?;
    Ok(Document { name, text })
}

fn dialog_error(_: io::Error) -> CommandError {
    CommandError::new("file.dialog", "系统文件选择器未能打开，请重试。")
}

#[tauri::command]
pub async fn open_text(window: WebviewWindow) -> Result<Option<Document>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        files::pick_file(&window, EXTENSIONS)
            .map_err(dialog_error)?
            .map(load)
            .transpose()
    })
    .await
    .map_err(|_| unavailable())?
}

#[derive(Serialize)]
pub struct Saved {
    name: String,
    warning: Option<&'static str>,
}

fn notify_failure(error: io::Error) -> &'static str {
    if error.kind() == ErrorKind::PermissionDenied {
        "文件已保存，系统通知已被禁用。"
    } else {
        "文件已保存，通知未能提交。"
    }
}

#[tauri::command]
pub async fn save_text(
    window: WebviewWindow,
    text: String,
    notify: bool,
    english: Option<bool>,
) -> Result<Option<Saved>, CommandError> {
    validate_text(&text)?;
    let (suggested, message) = if english.unwrap_or_default() {
        ("Note.txt", "Text file saved.")
    } else {
        ("随手记.txt", "文本文件已保存。")
    };
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = files::save_file(&window, suggested, EXTENSIONS).map_err(dialog_error)?
        else {
            return Ok(None);
        };
        let name = filename(&path)?;
        files::write_atomic(&path, text.as_bytes()).map_err(|_| {
            CommandError::new("file.write", "未能保存，请检查写入权限或选择其他位置。")
        })?;
        let warning = if notify {
            let app = window.app_handle();
            notification::send(&app.config().identifier, &app.package_info().name, message)
                .err()
                .map(notify_failure)
        } else {
            None
        };
        Ok(Some(Saved { name, warning }))
    })
    .await
    .map_err(|_| unavailable())?
}

// 只有原生拖放事件能写入槽位。WebView 只能凭本次序号领取一次，不能提交文件路径。
#[derive(Default)]
struct DropSlot {
    enabled: bool,
    id: u32,
    path: Option<PathBuf>,
}

impl DropSlot {
    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.path = None;
        }
    }

    fn put(&mut self, paths: &[PathBuf]) -> Option<u32> {
        if !self.enabled {
            return None;
        }
        self.id = self.id.wrapping_add(1);
        self.path = match paths {
            [one] => Some(one.clone()),
            _ => None,
        };
        Some(self.id)
    }

    fn take(&mut self, id: u32) -> Option<PathBuf> {
        if id == self.id {
            return self.path.take();
        }
        None
    }
}

#[tauri::command]
pub fn set_text_drop_enabled(tools: State<'_, Tools>, enabled: bool) -> Result<(), CommandError> {
    tools
        .dropped
        .lock()
        .map_err(|_| unavailable())?
        .set_enabled(enabled);
    Ok(())
}

pub fn on_drop(window: &Window, event: &WindowEvent) {
    if window.label() != "main" {
        return;
    }
    let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event else {
        return;
    };
    let tools = window.state::<Tools>();
    let id = match tools.dropped.lock() {
        Ok(mut slot) => slot.put(paths),
        Err(_) => return,
    };
    if let Some(id) = id {
        if tauri_desktop_kit::events::Topic::new("text-drop")
            .and_then(|topic| topic.send(window.app_handle(), "main", &id))
            .is_err()
        {
            if let Ok(mut slot) = tools.dropped.lock() {
                slot.take(id);
            }
        }
    }
}

#[tauri::command]
pub async fn take_text_drop(tools: State<'_, Tools>, id: u32) -> Result<Document, CommandError> {
    let path = tools
        .dropped
        .lock()
        .map_err(|_| unavailable())?
        .take(id)
        .ok_or(CommandError::new("file.drop", "请一次拖入一个文本文件。"))?;
    tauri::async_runtime::spawn_blocking(move || load(path))
        .await
        .map_err(|_| unavailable())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_supported_names_pass_and_no_directory_is_returned() {
        assert_eq!(filename(Path::new("private/日记.MD")).unwrap(), "日记.MD");
        for bad in ["note.txt.exe", "file", "a.json", "folder.txt/wrong"] {
            assert_eq!(filename(Path::new(bad)).unwrap_err().code, "file.type");
        }
    }

    #[test]
    fn dropped_paths_are_single_use_and_newer_drops_replace_older_ones() {
        let mut slot = DropSlot::default();
        slot.set_enabled(true);
        let a = slot.put(&["a.txt".into()]).unwrap();
        let b = slot.put(&["b.txt".into()]).unwrap();
        assert_eq!(slot.take(a), None);
        assert_eq!(slot.take(b), Some("b.txt".into()));
        assert_eq!(slot.take(b), None);
        let multi = slot.put(&["a.txt".into(), "b.txt".into()]).unwrap();
        assert_eq!(slot.take(multi), None);
    }

    #[test]
    fn inactive_tab_ignores_drops_and_forgets_unclaimed_paths() {
        let mut slot = DropSlot::default();
        let paths = ["note.txt".into()];
        assert_eq!(slot.put(&paths), None);
        slot.set_enabled(true);
        let id = slot.put(&paths).unwrap();
        slot.set_enabled(false);
        assert!(slot.path.is_none());
        assert_eq!(slot.put(&paths), None);
        slot.set_enabled(true);
        assert_eq!(slot.take(id), None);
    }

    #[test]
    fn text_limits_use_utf8_bytes() {
        let exact = "🌿".repeat(LIMIT / 4);
        validate_text(&exact).unwrap();
        assert_eq!(validate_text(&(exact + "a")).unwrap_err().code, "text.size");
        assert_eq!(validate_text("a\0b").unwrap_err().code, "text.nul");
    }
}
