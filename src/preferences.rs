use serde::{de::DeserializeOwned, Serialize};
use std::{fs, io, path::PathBuf};
use tempfile::NamedTempFile;

/// 设置文件的位置。应用自行定义设置类型与默认值。
#[derive(Clone, Debug)]
pub struct PreferencesFile {
    path: PathBuf,
}

impl PreferencesFile {
    /// 使用当前应用独立配置目录中的 `preferences.json`。
    pub fn for_app<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> tauri::Result<Self> {
        Ok(Self::new(
            crate::paths::Directory::Config
                .resolve(app)?
                .join("preferences.json"),
        ))
    }

    /// 使用调用方指定的文件路径。
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// 仅在文件不存在时返回默认值。读取或解析失败时保留原文件并返回错误。
    pub fn load<T: DeserializeOwned + Default>(&self) -> io::Result<T> {
        match fs::read(&self.path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
            Err(error) => Err(error),
        }
    }

    /// 在目标目录写完临时文件并同步后，原子替换旧设置。
    pub fn save<T: Serialize>(&self, value: &T) -> io::Result<()> {
        self.write(|file| Ok(serde_json::to_writer_pretty(file, value)?))
    }

    pub(crate) fn write(
        &self,
        write: impl FnOnce(&mut fs::File) -> io::Result<()>,
    ) -> io::Result<()> {
        let dir = self
            .path
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "设置路径需要包含文件名"))?;
        fs::create_dir_all(dir)?;
        let mut pending = NamedTempFile::new_in(dir)?;
        write(pending.as_file_mut())?;
        pending.as_file().sync_all()?;
        pending.persist(&self.path).map_err(|error| error.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn first_load_does_not_create_a_file() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("preferences.json");
        assert!(!PreferencesFile::new(&path).load::<bool>()?);
        assert!(!path.exists());
        Ok(())
    }

    #[test]
    fn saves_and_replaces_in_nested_directory() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("应用设置/preferences.json");
        let file = PreferencesFile::new(&path);
        file.save(&["深色", "紧凑"])?;
        assert_eq!(file.load::<Vec<String>>()?, ["深色", "紧凑"]);
        file.save(&["浅色"])?;
        assert_eq!(PreferencesFile::new(path).load::<Vec<String>>()?, ["浅色"]);
        Ok(())
    }

    #[test]
    fn corrupt_json_and_type_mismatches_are_preserved() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("preferences.json");
        let file = PreferencesFile::new(&path);
        for bad_input in ["{", "42"] {
            fs::write(&path, bad_input)?;
            assert!(file.load::<bool>().is_err());
            assert_eq!(fs::read_to_string(&path)?, bad_input);
        }
        Ok(())
    }

    #[test]
    fn serialization_failure_keeps_previous_value_and_removes_temporary_file() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let file = PreferencesFile::new(root.path().join("preferences.json"));
        file.save(&true)?;
        let invalid_json_keys = BTreeMap::from([((1, 2), "value")]);
        assert!(file.save(&invalid_json_keys).is_err());
        assert!(file.load::<bool>()?);
        assert_eq!(fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }
}
