//! A single, atomic, reverified package for restart/offline recovery.
//! File contents are never sufficient to authorize an installation.

use super::{State, UpdateSession};
use std::{
    fmt,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, Runtime};

const HEADER: &[u8; 8] = b"TDKUPD01";
const MANIFEST_LIMIT: u64 = 256 * 1024;
const PACKAGE_LIMIT: u64 = 512 * 1024 * 1024;

#[derive(Debug)]
#[non_exhaustive]
pub enum CacheError {
    Io(io::Error),
    Format,
    Size,
    State,
    Transport,
    Signature,
}

impl CacheError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "update.cache.io",
            Self::Format => "update.cache.format",
            Self::Size => "update.cache.size",
            Self::State => "update.cache.state",
            Self::Transport => "update.cache.transport",
            Self::Signature => "update.cache.signature",
        }
    }
}

impl fmt::Display for CacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for CacheError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(source) => Some(source),
            _ => None,
        }
    }
}

impl From<io::Error> for CacheError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Use a distinct, private path per host and update channel. Keep one instance
/// per session. All methods can perform blocking IO; run them on a worker.
pub struct UpdateCache {
    path: PathBuf,
    gate: Mutex<()>,
}

impl UpdateCache {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            gate: Mutex::new(()),
        }
    }

    pub fn for_app<R: Runtime>(app: &AppHandle<R>) -> io::Result<Self> {
        Ok(Self::new(
            crate::paths::Directory::Cache.file(app, "pending-update.bin")?,
        ))
    }

    /// Snapshot a verified package. The current process remains usable on
    /// write failure. Never store cancelled, partial or merely announced bytes.
    pub fn save(&self, session: &UpdateSession) -> Result<(), CacheError> {
        let _guard = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        let (manifest, package) = {
            let state = session.state();
            let State::Ready(update, bytes) = &*state else {
                return Err(CacheError::State);
            };
            (
                serde_json::to_vec(&update.raw_json).map_err(|_| CacheError::Format)?,
                Arc::clone(bytes),
            )
        };
        validate_sizes(manifest.len() as u64, package.len() as u64)?;
        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(HEADER)?;
        temp.write_all(&(manifest.len() as u64).to_le_bytes())?;
        temp.write_all(&manifest)?;
        temp.write_all(&package)?;
        temp.as_file().sync_all()?;
        let state = session.state();
        if !matches!(&*state, State::Ready(_, bytes) if Arc::ptr_eq(&package, bytes)) {
            return Err(CacheError::State);
        }
        temp.persist(&self.path)
            .map_err(|e| CacheError::Io(e.error))?;
        Ok(())
    }

    /// Restore only to an idle session. Missing or obsolete packages return
    /// false. Invalid packages never change the session, so a fresh check is safe.
    pub fn restore(&self, session: &UpdateSession) -> Result<bool, CacheError> {
        let _guard = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        if !matches!(*session.state(), State::Idle) {
            return Err(CacheError::State);
        }
        let mut file = match File::open(&self.path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            other => other?,
        };
        let mut prefix = [0; 16];
        read_exact(&mut file, &mut prefix)?;
        if &prefix[..8] != HEADER {
            return Err(CacheError::Format);
        }
        let meta = u64::from_le_bytes(prefix[8..].try_into().unwrap());
        let size = file
            .metadata()?
            .len()
            .checked_sub(16)
            .and_then(|n| n.checked_sub(meta))
            .ok_or(CacheError::Format)?;
        validate_sizes(meta, size)?;
        let mut manifest = vec![0; meta as usize];
        read_exact(&mut file, &mut manifest)?;
        let raw = serde_json::from_slice(&manifest).map_err(|_| CacheError::Format)?;
        let Some(mut update) = session
            .updater
            .restore_update(raw)
            .map_err(|_| CacheError::Format)?
        else {
            drop(file);
            remove(&self.path)?;
            return Ok(false);
        };
        if !session.transport.accepts(&update.download_url) {
            return Err(CacheError::Transport);
        }
        let mut bytes = vec![0; size as usize];
        read_exact(&mut file, &mut bytes)?;
        if file.read(&mut [0u8; 1])? != 0 {
            return Err(CacheError::Format);
        }
        update.verify(&bytes).map_err(|_| CacheError::Signature)?;
        // Notes are not authenticated by the package signature.
        update.body = None;
        let mut state = session.state();
        if !matches!(*state, State::Idle) {
            return Err(CacheError::State);
        }
        *state = State::Ready(Box::new(update), Arc::new(bytes));
        Ok(true)
    }

    /// Forget invalid cache data after showing or recording the recovery error.
    pub fn clear(&self) -> io::Result<()> {
        let _guard = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        remove(&self.path)
    }

    /// Serialize with pending writes. If deletion fails, keep the in-memory
    /// package so the caller can retry without claiming it was discarded.
    pub fn discard(&self, session: &UpdateSession) -> Result<(), CacheError> {
        let _guard = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        let mut state = session.state();
        if !matches!(*state, State::Ready(..) | State::Available(_)) {
            return Err(CacheError::State);
        }
        remove(&self.path)?;
        *state = State::Idle;
        Ok(())
    }
}

fn read_exact(file: &mut File, data: &mut [u8]) -> Result<(), CacheError> {
    file.read_exact(data).map_err(|e| match e.kind() {
        io::ErrorKind::UnexpectedEof => CacheError::Format,
        _ => CacheError::Io(e),
    })
}

fn validate_sizes(manifest: u64, package: u64) -> Result<(), CacheError> {
    if !(1..=MANIFEST_LIMIT).contains(&manifest) || !(1..=PACKAGE_LIMIT).contains(&package) {
        return Err(CacheError::Size);
    }
    Ok(())
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}
