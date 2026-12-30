use super::{windows, Events};
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use tauri::{ipc::Channel, AppHandle, State};
use tauri_desktop_kit::{
    diagnostics::Level,
    errors::CommandError,
    settings::{Error, Migration, RestorePoint, SettingsFile, Snapshot, Value},
    window::ExitRequests,
    window_effects::Material,
};

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    Dark,
    #[default]
    System,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub enum Language {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "zh-CN")]
    Chinese,
    #[serde(rename = "en-US")]
    English,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Preferences {
    pub theme: Theme,
    pub language: Language,
    pub material: Material,
    pub reduce_motion: bool,
    pub close_to_tray: bool,
    pub compact: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            language: Language::System,
            material: Material::Solid,
            reduce_motion: false,
            close_to_tray: true,
            compact: false,
        }
    }
}

fn legacy(mut data: Value) -> Result<Value, &'static str> {
    data.as_object_mut()
        .ok_or("expected preferences object")?
        .entry("language")
        .or_insert_with(|| Value::String("system".into()));
    Ok(data)
}

fn with_material(mut data: Value) -> Result<Value, &'static str> {
    data.as_object_mut()
        .ok_or("expected preferences object")?
        .entry("material")
        .or_insert_with(|| Value::String("solid".into()));
    Ok(data)
}

fn with_motion(mut data: Value) -> Result<Value, &'static str> {
    data.as_object_mut()
        .ok_or("expected preferences object")?
        .entry("reduceMotion")
        .or_insert(Value::Bool(false));
    Ok(data)
}

const MIGRATIONS: &[Migration] = &[legacy, with_material, with_motion];

#[derive(Default)]
struct Editor {
    loaded: Option<Snapshot<Preferences>>,
    preview: Option<RestorePoint<Preferences>>,
}

pub struct Settings {
    pub file: SettingsFile<Preferences>,
    pub close_to_tray: AtomicBool,
    editor: Mutex<Editor>,
}

impl Settings {
    pub fn new(app: &AppHandle) -> std::io::Result<Self> {
        Ok(Self {
            file: SettingsFile::for_app(app, "preferences.json", MIGRATIONS)?,
            close_to_tray: AtomicBool::new(false),
            editor: Mutex::new(Editor::default()),
        })
    }

    fn accept(&self, editor: &mut Editor, loaded: Snapshot<Preferences>) -> Preferences {
        let value = *loaded.value();
        self.close_to_tray
            .store(value.close_to_tray, Ordering::Relaxed);
        editor.loaded = Some(loaded);
        editor.preview = None;
        value
    }
}

fn public(e: Error) -> CommandError {
    let message = match e {
        Error::Newer { .. } => "设置来自更新版本，请升级应用后再打开。原件已保留。",
        Error::Changed => "配置或备份已变化，请重新读取后再操作。",
        Error::Io(_) => "无法访问设置文件，请检查磁盘空间和配置目录权限。",
        Error::Migration { .. } => "无法迁移旧版设置，原件已保留。",
        _ => "设置文件格式不正确，请检查文件或恢复有效备份。",
    };
    CommandError::new(e.code(), message)
}

#[tauri::command]
pub fn load_preferences(
    exits: State<'_, ExitRequests>,
    requests: Channel<()>,
    settings: State<'_, Settings>,
    events: State<'_, Events>,
) -> Result<Preferences, CommandError> {
    exits.bind(requests);
    let mut editor = settings.editor.lock().unwrap_or_else(|e| e.into_inner());
    *editor = Editor::default();
    let loaded = settings.file.load().map_err(|e| events.report(public(e)))?;
    Ok(settings.accept(&mut editor, loaded))
}

#[tauri::command]
pub fn save_preferences(
    app: AppHandle,
    settings: State<'_, Settings>,
    events: State<'_, Events>,
    preferences: Preferences,
) -> Result<(), CommandError> {
    let mut editor = settings.editor.lock().unwrap_or_else(|e| e.into_inner());
    let original = editor
        .loaded
        .as_ref()
        .ok_or_else(|| public(Error::Changed))?;
    let next = settings
        .file
        .save(original, &preferences)
        .map_err(|e| events.report(public(e)))?;
    settings.accept(&mut editor, next);
    drop(editor);
    events.record(Level::Info, "preferences.saved", "已保存偏好设置");
    windows::sync_appearance(&app, &preferences);
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    value: Preferences,
    damaged: bool,
}

#[tauri::command]
pub fn preview_preferences(settings: State<'_, Settings>) -> Result<Option<Preview>, CommandError> {
    let mut editor = settings.editor.lock().unwrap_or_else(|e| e.into_inner());
    editor.preview = None;
    let Some(point) = settings.file.preview_restore().map_err(public)? else {
        return Ok(None);
    };
    let preview = Preview {
        value: *point.backup().value(),
        damaged: point.current_is_damaged(),
    };
    editor.preview = Some(point);
    Ok(Some(preview))
}

#[derive(Serialize)]
pub struct Restored {
    value: Preferences,
    preserved: bool,
}

#[tauri::command]
pub fn restore_preferences(
    app: AppHandle,
    settings: State<'_, Settings>,
    events: State<'_, Events>,
) -> Result<Restored, CommandError> {
    let mut editor = settings.editor.lock().unwrap_or_else(|e| e.into_inner());
    let point = editor
        .preview
        .take()
        .ok_or_else(|| public(Error::Changed))?;
    let restored = settings
        .file
        .restore(&point)
        .map_err(|e| events.report(public(e)))?;
    let value = settings.accept(&mut editor, restored.snapshot);
    drop(editor);
    events.record(Level::Info, "preferences.restored", "已恢复设置备份");
    windows::sync_appearance(&app, &value);
    Ok(Restored {
        value,
        preserved: restored.preserved.is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_v1_preferences_without_changing_close_policy_or_touching_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        let file = SettingsFile::<Preferences>::new(&path, MIGRATIONS);
        let raw = r#"{"closeToTray":false,"compact":true,"theme":"dark"}"#;
        std::fs::write(&path, raw).unwrap();
        let loaded = file.load().unwrap();
        assert!(loaded.value().theme == Theme::Dark && loaded.value().language == Language::System);
        assert!(loaded.value().compact && !loaded.value().close_to_tray);
        assert_eq!(loaded.value().material, Material::Solid);
        assert!(!loaded.value().reduce_motion);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);
        std::fs::write(&path, r#"{"$kitVersion":1,"data":{"language":"en-US"}}"#).unwrap();
        let migrated = file.load().unwrap();
        assert_eq!(migrated.value().material, Material::Solid);
        assert!(migrated.value().language == Language::English);
    }
}
