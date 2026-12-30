//! 应用本地运行记录。调用方只传入可公开的错误码和摘要，避免包含路径、凭据和原始异常。

use crate::errors::CommandError;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::Manager;

const CURRENT: &str = "events.jsonl";
const PREVIOUS: &str = "events.previous.jsonl";
const MAX_BYTES: u64 = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub timestamp_ms: u64,
    pub level: Level,
    pub code: String,
    pub message: String,
}

/// 每个目录创建一个实例，在应用内使用克隆共享读写与轮换锁。
#[derive(Clone, Debug)]
pub struct EventLog {
    directory: Arc<Mutex<PathBuf>>,
}

impl EventLog {
    pub fn for_app<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> tauri::Result<Self> {
        Ok(Self::new(app.path().app_log_dir()?))
    }

    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: Arc::new(Mutex::new(directory.into())),
        }
    }

    /// 追加一条公开摘要。保留当前和上一份文件，各不超过 256 KiB。
    pub fn record(&self, level: Level, code: &str, message: &str) -> io::Result<()> {
        let dir = self.directory.lock().unwrap_or_else(|e| e.into_inner());
        append(&dir, level, code, message)
    }

    /// 仅在应用明确选择时安装进程级钩子。首次调用返回 true，后续调用保留首次配置。
    /// 在主线程初始化时调用。只记录固定摘要，并继续调用原钩子。
    pub fn install_panic_hook(&self) -> bool {
        static INSTALL: std::sync::Once = std::sync::Once::new();
        let mut installed = false;
        INSTALL.call_once(|| {
            let log = self.clone();
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                log.try_record_panic();
                previous(info);
            }));
            installed = true;
        });
        installed
    }

    pub fn record_error(&self, error: CommandError) -> io::Result<()> {
        self.record(Level::Error, error.code, error.message)
    }

    /// 崩溃可能发生在写入期间，不能等待当前线程持有的锁。
    fn try_record_panic(&self) {
        if let Ok(dir) = self.directory.try_lock() {
            let _ = append(&dir, Level::Error, "rust.panic", "应用发生内部异常。");
        }
    }

    /// 按写入顺序从新到旧读取，跳过损坏的行，保留文件系统错误。
    pub fn recent(&self, limit: usize) -> io::Result<Vec<Entry>> {
        let dir = self.directory.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = Vec::new();
        for name in [CURRENT, PREVIOUS] {
            if entries.len() == limit {
                break;
            }
            let mut file = match File::open(dir.join(name)) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            let start = file.metadata()?.len().saturating_sub(MAX_BYTES);
            file.seek(SeekFrom::Start(start))?;
            let mut bytes = Vec::new();
            file.take(MAX_BYTES).read_to_end(&mut bytes)?;
            let remaining = limit - entries.len();
            entries.extend(
                bytes
                    .rsplit(|&b| b == b'\n')
                    .filter_map(|line| serde_json::from_slice::<Entry>(line).ok())
                    .take(remaining),
            );
        }
        Ok(entries)
    }
}

fn append(dir: &Path, level: Level, code: &str, message: &str) -> io::Result<()> {
    let mut line = serde_json::to_vec(&Entry {
        timestamp_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
        level,
        code: code.into(),
        message: message.into(),
    })?;
    line.push(b'\n');
    if line.len() as u64 > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "单条运行记录过长",
        ));
    }

    fs::create_dir_all(dir)?;
    let path = dir.join(CURRENT);
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(&path)?;
    let size = file.metadata()?.len();
    // 上次进程可能只写了半行。隔开残行，避免下一条有效记录也无法解析。
    let mut last = *b"\n";
    if size > 0 {
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
    }
    let separator = last[0] != b'\n';
    if size + u64::from(separator) + line.len() as u64 > MAX_BYTES {
        drop(file);
        fs::rename(&path, dir.join(PREVIOUS))?;
        file = File::create_new(path)?;
    } else if separator {
        file.write_all(b"\n")?;
    }
    file.write_all(&line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hook_chains_once_without_recording_panic_payload() {
        // 在测试子进程安装钩子，避免改变同一测试套件其他线程的行为。
        const CHILD: &str = "DESKTOP_KIT_HOOK_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "diagnostics::tests::hook_chains_once_without_recording_panic_payload",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stdout)
            );
            return;
        }
        use std::sync::atomic::{AtomicUsize, Ordering};
        static CALLED: AtomicUsize = AtomicUsize::new(0);
        let root = tempfile::tempdir().unwrap();
        let log = EventLog::new(root.path());
        std::panic::set_hook(Box::new(|_| {
            CALLED.fetch_add(1, Ordering::SeqCst);
        }));
        assert!(log.install_panic_hook());
        assert!(!log.install_panic_hook());
        assert!(std::panic::catch_unwind(|| panic!("private payload")).is_err());
        assert_eq!(CALLED.load(Ordering::SeqCst), 1);
        let entries = log.recent(10).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].code, "rust.panic");
        assert!(!fs::read_to_string(root.path().join(CURRENT))
            .unwrap()
            .contains("private payload"));
    }

    #[test]
    fn newest_first_with_limit_and_public_json_fields() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let log = EventLog::new(root.path());
        assert!(log.recent(20)?.is_empty());
        log.record(Level::Info, "app.start", "第一行\n第二行")?;
        log.record(Level::Warn, "app.warn", "提醒")?;
        assert!(log.recent(0)?.is_empty());
        assert_eq!(log.recent(1)?[0].code, "app.warn");
        let data = fs::read_to_string(root.path().join(CURRENT))?;
        assert_eq!(data.lines().count(), 2);
        let first: serde_json::Value = serde_json::from_str(data.lines().next().unwrap())?;
        assert!(first["timestampMs"].is_u64());
        assert_eq!(first["level"], "info");
        assert_eq!(first["message"], "第一行\n第二行");
        Ok(())
    }

    #[test]
    fn rotation_bounds_files_and_reads_across_generations() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let log = EventLog::new(root.path());
        let message = "x".repeat(MAX_BYTES as usize / 2);
        for code in ["one", "two", "three"] {
            log.record(Level::Info, code, &message)?;
        }
        assert_eq!(fs::read_dir(root.path())?.count(), 2);
        for name in [CURRENT, PREVIOUS] {
            assert!(fs::metadata(root.path().join(name))?.len() <= MAX_BYTES);
        }
        let error = log
            .record(Level::Info, "too.long", &message.repeat(2))
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        let recent = log.recent(usize::MAX)?;
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].code, "three");
        assert_eq!(recent[1].code, "two");
        Ok(())
    }

    #[test]
    fn oversized_file_only_reads_the_bounded_tail() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let log = EventLog::new(root.path());
        log.record(Level::Info, "outside", "不在读取范围")?;
        let path = root.path().join(CURRENT);
        let old_line = fs::read(&path)?;
        let mut file = OpenOptions::new().append(true).open(path)?;
        file.write_all(&vec![b'x'; MAX_BYTES as usize])?;
        file.write_all(b"\n")?;
        file.write_all(&old_line)?;
        assert_eq!(log.recent(2)?.len(), 1);
        Ok(())
    }

    #[test]
    fn damaged_line_does_not_hide_neighboring_records() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let log = EventLog::new(root.path());
        log.record(Level::Info, "first", "已启动")?;
        OpenOptions::new()
            .append(true)
            .open(root.path().join(CURRENT))?
            .write_all(b"\xff\n{\"code\":")?;
        log.record(Level::Info, "last", "已恢复")?;
        let recent = log.recent(2)?;
        assert_eq!(recent[0].code, "last");
        assert_eq!(recent[1].code, "first");
        Ok(())
    }

    #[test]
    fn clones_serialize_concurrent_writes() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let log = EventLog::new(root.path());
        let threads: Vec<_> = (0..4)
            .map(|id| {
                let log = log.clone();
                std::thread::spawn(move || {
                    for index in 0..10 {
                        log.record(Level::Info, "test", &format!("{id}.{index}"))
                            .unwrap();
                    }
                })
            })
            .collect();
        for worker in threads {
            worker.join().unwrap();
        }
        let messages: std::collections::HashSet<_> = log
            .recent(100)?
            .into_iter()
            .map(|entry| entry.message)
            .collect();
        assert_eq!(messages.len(), 40);
        Ok(())
    }

    #[test]
    fn panic_recorder_skips_busy_lock_and_only_writes_fixed_summary() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let log = EventLog::new(root.path());
        {
            let _guard = log.directory.lock().unwrap();
            log.try_record_panic();
        }
        assert!(log.recent(1)?.is_empty());
        log.try_record_panic();
        let entry = &log.recent(1)?[0];
        assert_eq!(entry.level, Level::Error);
        assert_eq!(entry.code, "rust.panic");
        assert_eq!(entry.message, "应用发生内部异常。");
        Ok(())
    }
}
