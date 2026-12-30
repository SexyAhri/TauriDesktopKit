//! A versioned JSON file owned by a host. Reading and previewing never write.
//! Keep one instance per path. Pass the snapshot that the user actually edited
//! to `save`, never a freshly re-read value that could hide a concurrent change.

use crate::{paths::Directory, preferences::PreferencesFile};
use serde::{de::DeserializeOwned, Serialize};
pub use serde_json::Value;
use std::{
    fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

#[cfg(test)]
mod tests;

/// Step n converts version n to n+1. Unwrapped legacy JSON is version zero.
pub type Migration = fn(Value) -> Result<Value, &'static str>;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Json(serde_json::Error),
    InvalidFormat,
    Newer { found: u64, supported: u64 },
    Migration { from: u64, reason: &'static str },
    Validation(&'static str),
    Changed,
}

impl Error {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "settings.io",
            Self::Json(_) | Self::InvalidFormat => "settings.format",
            Self::Newer { .. } => "settings.newer",
            Self::Migration { .. } => "settings.migration",
            Self::Validation(_) => "settings.validation",
            Self::Changed => "settings.changed",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(source) => Some(source),
            Self::Json(source) => Some(source),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// The deserialized value and the exact on-disk revision from which it came.
pub struct Snapshot<T> {
    value: T,
    version: Option<u64>,
    path: PathBuf,
    bytes: Option<Vec<u8>>,
}

impl<T> Snapshot<T> {
    pub fn value(&self) -> &T {
        &self.value
    }

    /// None means the file did not exist. A legacy file returns Some(0).
    pub fn source_version(&self) -> Option<u64> {
        self.version
    }
}

/// Keep this on the native side. Only project selected summary fields into IPC.
pub struct RestorePoint<T> {
    backup: Snapshot<T>,
    current: Option<Vec<u8>>,
    damaged: bool,
}

impl<T> RestorePoint<T> {
    pub fn backup(&self) -> &Snapshot<T> {
        &self.backup
    }

    pub fn current_is_damaged(&self) -> bool {
        self.damaged
    }
}

pub struct Restored<T> {
    pub snapshot: Snapshot<T>,
    /// A damaged original is archived separately. If the backup cannot be
    /// rotated after restoring a valid file, this points to its saved copy.
    pub preserved: Option<PathBuf>,
}

pub struct SettingsFile<T> {
    path: PathBuf,
    backup: PathBuf,
    steps: &'static [Migration],
    validate: fn(&T) -> Result<(), &'static str>,
    writer: Mutex<()>,
}

impl<T: Default + DeserializeOwned + Serialize> SettingsFile<T> {
    pub fn for_app<R: tauri::Runtime>(
        app: &tauri::AppHandle<R>,
        name: &str,
        steps: &'static [Migration],
    ) -> io::Result<Self> {
        Ok(Self::new(Directory::Config.file(app, name)?, steps))
    }

    pub fn new(path: impl Into<PathBuf>, steps: &'static [Migration]) -> Self {
        let path = path.into();
        let mut backup = path.clone().into_os_string();
        backup.push(".bak");
        Self {
            path,
            backup: backup.into(),
            steps,
            validate: |_| Ok(()),
            writer: Mutex::new(()),
        }
    }

    pub fn with_validation(mut self, validate: fn(&T) -> Result<(), &'static str>) -> Self {
        self.validate = validate;
        self
    }

    pub fn version(&self) -> u64 {
        self.steps.len() as u64
    }

    pub fn load(&self) -> Result<Snapshot<T>, Error> {
        self.decode(read(&self.path)?)
    }

    fn decode(&self, bytes: Option<Vec<u8>>) -> Result<Snapshot<T>, Error> {
        let (value, version) = if let Some(raw) = &bytes {
            let mut json: Value = serde_json::from_slice(raw)?;
            let version = match json.get("$kitVersion") {
                None => 0,
                Some(marker) => {
                    let version = marker.as_u64().ok_or(Error::InvalidFormat)?;
                    if version > self.version() {
                        return Err(Error::Newer {
                            found: version,
                            supported: self.version(),
                        });
                    }
                    let object = json.as_object_mut().ok_or(Error::InvalidFormat)?;
                    if object.len() != 2 {
                        return Err(Error::InvalidFormat);
                    }
                    json = object.remove("data").ok_or(Error::InvalidFormat)?;
                    version
                }
            };
            for (from, migrate) in self.steps.iter().enumerate().skip(version as usize) {
                json = migrate(json).map_err(|reason| Error::Migration {
                    from: from as u64,
                    reason,
                })?;
            }
            (serde_json::from_value(json)?, Some(version))
        } else {
            (T::default(), None)
        };
        (self.validate)(&value).map_err(Error::Validation)?;
        Ok(Snapshot {
            value,
            version,
            path: self.path.clone(),
            bytes,
        })
    }

    /// Revalidate both the typed input and its serialized form before replacing
    /// either file. A failed migration, validation or stale edit changes nothing.
    pub fn save(&self, edited: &Snapshot<T>, value: &T) -> Result<Snapshot<T>, Error> {
        let _guard = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        if edited.path != self.path || read(&self.path)? != edited.bytes {
            return Err(Error::Changed);
        }
        // A snapshot from another schema for the same file is not an upgrade token.
        if let Some(bytes) = &edited.bytes {
            self.decode(Some(bytes.clone()))?;
        }
        let next = self.encode(value)?;
        let bytes = next.bytes.as_deref().ok_or(Error::InvalidFormat)?;
        if edited.bytes.as_deref() != Some(bytes) {
            if let Some(current) = &edited.bytes {
                replace(&self.backup, current)?;
            }
            replace(&self.path, bytes)?;
        }
        Ok(next)
    }

    fn encode(&self, value: &T) -> Result<Snapshot<T>, Error> {
        (self.validate)(value).map_err(Error::Validation)?;
        #[derive(Serialize)]
        struct Envelope<'a, T> {
            #[serde(rename = "$kitVersion")]
            version: u64,
            data: &'a T,
        }
        self.decode(Some(serde_json::to_vec_pretty(&Envelope {
            version: self.version(),
            data: value,
        })?))
    }

    /// Preview a validated backup, including whether recovery needs to preserve
    /// a damaged file. Future versions are never eligible for replacement.
    pub fn preview_restore(&self) -> Result<Option<RestorePoint<T>>, Error> {
        let _guard = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let Some(bytes) = read(&self.backup)? else {
            return Ok(None);
        };
        let backup = self.decode(Some(bytes))?;
        let current = read(&self.path)?;
        let damaged = self.damaged(&current)?;
        Ok(Some(RestorePoint {
            backup,
            current,
            damaged,
        }))
    }

    fn damaged(&self, bytes: &Option<Vec<u8>>) -> Result<bool, Error> {
        match self.decode(bytes.clone()) {
            Ok(_) => Ok(false),
            Err(Error::Json(_) | Error::InvalidFormat | Error::Validation(_))
                if bytes.is_some() =>
            {
                Ok(true)
            }
            Err(e) => Err(e),
        }
    }

    /// Commit only the previewed revision. A valid current value becomes the
    /// next backup, allowing the user to undo a restore.
    pub fn restore(&self, point: &RestorePoint<T>) -> Result<Restored<T>, Error> {
        let _guard = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        if point.backup.path != self.path
            || read(&self.path)? != point.current
            || read(&self.backup)? != point.backup.bytes
            || self.damaged(&point.current)? != point.damaged
        {
            return Err(Error::Changed);
        }
        let backup = self.decode(point.backup.bytes.clone())?;
        let snapshot = self.encode(backup.value())?;
        let bytes = snapshot.bytes.as_deref().ok_or(Error::InvalidFormat)?;
        let mut preserved = None;
        if let Some(current) = &point.current {
            if current == bytes {
                return Ok(Restored {
                    snapshot,
                    preserved,
                });
            }
            // Keep both revisions recoverable if replacing a locked destination
            // fails or the process exits between the two filesystem operations.
            let dir = self.path.parent().ok_or(Error::InvalidFormat)?;
            let prefix = if point.damaged {
                "damaged-"
            } else {
                "previous-"
            };
            let mut archive = tempfile::Builder::new()
                .prefix(prefix)
                .suffix(".json")
                .tempfile_in(dir)?;
            archive.write_all(current)?;
            archive.as_file().sync_all()?;
            preserved = Some(archive.keep().map_err(|e| e.error)?.1);
        }
        if let Err(error) = replace(&self.path, bytes) {
            if let Some(path) = preserved {
                let _ = fs::remove_file(path);
            }
            return Err(error.into());
        }
        if !point.damaged
            && preserved
                .as_ref()
                .is_some_and(|p| fs::rename(p, &self.backup).is_ok())
        {
            preserved = None;
        }
        Ok(Restored {
            snapshot,
            preserved,
        })
    }
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, Error> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    PreferencesFile::new(path).write(|file| file.write_all(bytes))
}
