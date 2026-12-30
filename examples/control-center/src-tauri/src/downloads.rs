use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_desktop_kit::{
    cache::Cache,
    downloads::{fetch, DownloadError},
    errors::CommandError,
    files,
    plugins::{self, Lease, Plugin, Registry},
    sqlite::{
        rusqlite::{self, params, Transaction},
        Database,
    },
    tasks::Task,
};

const LIMIT: u64 = 1024 * 1024;
const CAPACITY: u64 = 8 * LIMIT;
const MIGRATIONS: &[&str] = &[
    "CREATE TABLE downloads (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        repo TEXT UNIQUE NOT NULL,
        state TEXT NOT NULL,
        error TEXT
    );",
    "ALTER TABLE downloads ADD COLUMN received INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE downloads ADD COLUMN total INTEGER;
     ALTER TABLE downloads ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;",
];

const STORAGE: CommandError = CommandError::new(
    "download.storage",
    "无法访问下载记录，请检查本地存储后重试。",
);
const BUSY: CommandError = CommandError::new("download.busy", "请等待当前下载结束或先取消。");
type Response<T> = Result<T, CommandError>;

pub struct Downloads {
    lifecycle: Mutex<Option<Registry<Path>>>,
    store: Arc<Mutex<Option<Store>>>,
}

impl Downloads {
    pub fn new() -> Result<Self, plugins::Error> {
        let store = Arc::new(Mutex::new(None));
        let mut lifecycle = Registry::new();
        let db = store.clone();
        lifecycle.register(
            Plugin::new("readme.storage", move |path: &Path| {
                let opened = Store::open(path)?;
                *db.lock().unwrap_or_else(|e| e.into_inner()) = Some(opened);
                let db = db.clone();
                Ok(Lease::new(move || {
                    db.lock().unwrap_or_else(|e| e.into_inner()).take();
                }))
            })
            .lazy(),
        )?;
        let tasks = store.clone();
        lifecycle.register(
            Plugin::new("readme.downloads", move |_| {
                let tasks = tasks.clone();
                Ok(Lease::new(move || {
                    let mut slot = tasks.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(task) = slot.as_mut().and_then(|store| store.active.take()) {
                        task.cancel();
                    }
                }))
            })
            .requires(&["readme.storage"])
            .lazy(),
        )?;
        lifecycle.validate()?;
        Ok(Self {
            lifecycle: Mutex::new(Some(lifecycle)),
            store,
        })
    }

    fn access<T>(
        &self,
        path: impl FnOnce() -> Response<PathBuf>,
        action: impl FnOnce(&mut Store) -> Response<T>,
    ) -> Response<T> {
        let mut services = self.lifecycle.lock().map_err(|_| STORAGE)?;
        let registry = services.as_mut().ok_or(STORAGE)?;
        if !registry.is_active("readme.downloads") {
            registry
                .activate("readme.downloads", &path()?)
                .map_err(|_| STORAGE)?;
        }
        let mut slot = self.store.lock().map_err(|_| STORAGE)?;
        let store = slot.as_mut().ok_or(STORAGE)?;
        let result = action(store);
        // 下一次读取重新打开数据库，恢复未完成的记录。先释放锁再运行清理回调。
        let reopen = matches!(&result, Err(err) if *err == STORAGE) && store.active.is_none();
        drop(slot);
        if reopen {
            registry.shutdown();
        }
        result
    }

    pub fn shutdown(&self) {
        // A late network completion must not reactivate a closing database.
        let active = self
            .lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        drop(active);
    }
}

struct Store {
    db: Database,
    cache: Cache,
    active: Option<Task>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    repo: String,
    state: String,
    received: u64,
    total: Option<u64>,
    updated_at: u64,
    error: Option<String>,
    cached: bool,
}

#[derive(Serialize)]
pub struct Status {
    entries: Vec<Entry>,
    used: u64,
    capacity: u64,
}

fn repository(value: &str) -> Response<String> {
    const INVALID: CommandError =
        CommandError::new("download.repo", "请输入公开仓库名，例如 tauri-apps/tauri。");
    let (owner, name) = value.trim().split_once('/').ok_or(INVALID)?;
    if owner.is_empty()
        || owner.len() > 39
        || owner.starts_with('-')
        || owner.ends_with('-')
        || !owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || matches!(name, "" | "." | "..")
        || name.len() > 100
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err(INVALID);
    }
    Ok(format!("{owner}/{name}").to_ascii_lowercase())
}

fn source(repo: &str) -> String {
    #[cfg(debug_assertions)]
    if let Some(port) = std::env::var("DESKTOP_KIT_README_TEST_PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
    {
        return format!("http://127.0.0.1:{port}/{repo}/HEAD/README.md");
    }
    format!("https://raw.githubusercontent.com/{repo}/HEAD/README.md")
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn failure(error: DownloadError) -> &'static str {
    match error {
        DownloadError::Http(404) => "未找到公开仓库或根目录 README.md。",
        DownloadError::Http(403 | 429) => "访问受限，请稍后重试。",
        DownloadError::Http(_) => "服务器未返回可用内容，请稍后重试。",
        DownloadError::TooLarge => "文件超过 1 MiB。",
        DownloadError::Timeout => "连接超时，请重试。",
        _ => "下载失败，请检查网络后重试。",
    }
}

fn trim_history(cache: &Cache, tx: &Transaction<'_>) -> rusqlite::Result<()> {
    let mut removed = tx.prepare(
        "DELETE FROM downloads WHERE id IN (
             SELECT id FROM downloads ORDER BY id DESC LIMIT -1 OFFSET 20
         ) RETURNING repo",
    )?;
    let keys = removed
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for key in keys {
        cache.remove(tx, &key)?;
    }
    Ok(())
}

impl Store {
    fn open(path: &Path) -> rusqlite::Result<Self> {
        let mut db = Database::open(path, MIGRATIONS)?;
        let cache = Cache::new(CAPACITY, Duration::from_secs(7 * 86400));
        cache.init(db.connection())?;
        let tx = db.connection_mut().transaction()?;
        trim_history(&cache, &tx)?;
        tx.execute(
            "UPDATE downloads SET state='interrupted' WHERE state='running'",
            [],
        )?;
        tx.commit()?;
        Ok(Self {
            db,
            cache,
            active: None,
        })
    }

    fn idle(&self) -> Response<()> {
        if self.active.is_some() {
            Err(BUSY)
        } else {
            Ok(())
        }
    }

    fn begin(&mut self, repo: &str) -> Response<Task> {
        self.idle()?;
        self.record_start(repo).map_err(|_| STORAGE)?;
        let task = Task::new();
        self.active = Some(task.clone());
        Ok(task)
    }

    fn record_start(&mut self, repo: &str) -> rusqlite::Result<()> {
        let tx = self.db.connection_mut().transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO downloads (repo, state, updated_at) VALUES (?1, 'running', ?2)",
            params![repo, now()],
        )?;
        trim_history(&self.cache, &tx)?;
        tx.commit()
    }

    fn finish(
        &mut self,
        repo: &str,
        result: Result<Vec<u8>, DownloadError>,
    ) -> rusqlite::Result<()> {
        let progress = self.active.take().expect("download started").progress();
        let tx = self.db.connection_mut().transaction()?;
        let (state, error) = match result {
            Ok(bytes)
                if bytes.is_empty()
                    || bytes.contains(&0)
                    || std::str::from_utf8(&bytes).is_err() =>
            {
                ("failed", Some("未收到有效的 UTF-8 文本。"))
            }
            Ok(bytes) => {
                self.cache.put_in(&tx, repo, &bytes)?;
                ("ready", None)
            }
            Err(DownloadError::Cancelled) => ("cancelled", None),
            Err(error) => ("failed", Some(failure(error))),
        };
        tx.execute("UPDATE downloads SET state=?1, error=?2, received=?3, total=?4, updated_at=?5 WHERE repo=?6",
            params![state, error, progress.received, progress.total, now(), repo])?;
        tx.commit()
    }

    fn status(&self) -> rusqlite::Result<Status> {
        let conn = self.db.connection();
        let keys = self.cache.keys(conn)?;
        let mut rows = conn.prepare("SELECT repo,state,received,total,updated_at,error FROM downloads ORDER BY id DESC LIMIT 20")?;
        let entries = rows
            .query_map([], |row| {
                let repo = row.get(0)?;
                let mut entry = Entry {
                    cached: keys.contains(&repo),
                    repo,
                    state: row.get(1)?,
                    received: row.get(2)?,
                    total: row.get(3)?,
                    updated_at: row.get(4)?,
                    error: row.get(5)?,
                };
                if entry.state == "running" {
                    if let Some(task) = &self.active {
                        let progress = task.progress();
                        entry.received = progress.received;
                        entry.total = progress.total;
                    }
                }
                Ok(entry)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Status {
            entries,
            used: self.cache.usage(conn)?,
            capacity: CAPACITY,
        })
    }

    fn read(&self, repo: &str) -> Response<Vec<u8>> {
        self.cache
            .get(self.db.connection(), repo)
            .map_err(|_| STORAGE)?
            .ok_or(CommandError::new(
                "download.missing",
                "缓存已清理或过期，请重新下载。",
            ))
    }

    fn clear(&mut self, records: bool) -> Response<()> {
        self.idle()?;
        let tx = self
            .db
            .connection_mut()
            .transaction()
            .map_err(|_| STORAGE)?;
        self.cache.clear(&tx).map_err(|_| STORAGE)?;
        if records {
            tx.execute("DELETE FROM downloads", [])
                .map_err(|_| STORAGE)?;
        }
        tx.commit().map_err(|_| STORAGE)
    }
}

// 首次访问时才打开。数据库操作只在阻塞线程中串行执行，网络和系统对话框不占用锁。
async fn with_store<T: Send + 'static>(
    app: AppHandle,
    action: impl FnOnce(&mut Store) -> Response<T> + Send + 'static,
) -> Response<T> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Downloads>().access(
            || Database::path_for_app(&app, "downloads.sqlite3").map_err(|_| STORAGE),
            action,
        )
    })
    .await
    .map_err(|_| STORAGE)?
}

#[tauri::command]
pub async fn downloads_status(app: AppHandle) -> Response<Status> {
    with_store(app, |store| store.status().map_err(|_| STORAGE)).await
}

#[tauri::command]
pub async fn start_download(app: AppHandle, repo: String) -> Response<()> {
    let repo = repository(&repo)?;
    let key = repo.clone();
    let task = with_store(app.clone(), move |store| store.begin(&key)).await?;
    tauri::async_runtime::spawn(async move {
        let result = fetch(&source(&repo), LIMIT, &task).await;
        if with_store(app.clone(), move |store| {
            store.finish(&repo, result).map_err(|_| STORAGE)
        })
        .await
        .is_err()
        {
            app.state::<super::Events>().report(STORAGE);
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn cancel_download(app: AppHandle) -> Response<()> {
    with_store(app, |store| {
        if let Some(task) = &store.active {
            task.cancel();
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn read_download(app: AppHandle, repo: String) -> Response<String> {
    let repo = repository(&repo)?;
    let bytes = with_store(app, move |store| store.read(&repo)).await?;
    String::from_utf8(bytes).map_err(|_| STORAGE)
}

#[tauri::command]
pub async fn save_download(window: WebviewWindow, repo: String) -> Response<bool> {
    let repo = repository(&repo)?;
    let name = format!("{}-README.md", repo.replace('/', "-"));
    let bytes = with_store(window.app_handle().clone(), move |store| store.read(&repo)).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = files::save_file(&window, &name, &["md", "txt"])
            .map_err(|_| CommandError::new("download.dialog", "无法打开保存对话框。"))?
        else {
            return Ok(false);
        };
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("txt"))
        {
            return Err(CommandError::new(
                "download.format",
                "请选择 .md 或 .txt 文件。",
            ));
        }
        files::write_atomic(&path, &bytes)
            .map_err(|_| CommandError::new("download.save", "保存失败，请更换位置后重试。"))?;
        Ok(true)
    })
    .await
    .map_err(|_| STORAGE)?
}

#[tauri::command]
pub async fn clear_download_cache(app: AppHandle) -> Response<()> {
    with_store(app, |store| store.clear(false)).await
}

#[tauri::command]
pub async fn remove_downloads(app: AppHandle) -> Response<()> {
    with_store(app, |store| store.clear(true)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazy_registry_retries_then_cancels_before_closing_and_blocks_late_writes() {
        use tauri_desktop_kit::tasks::Phase;
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("history.sqlite3");
        let downloads = Downloads::new().unwrap();
        assert!(!path.exists());
        assert!(downloads
            .access(|| Ok(root.path().into()), |_| Ok(()))
            .is_err());
        assert!(downloads.store.lock().unwrap().is_none());
        let task = downloads
            .access(|| Ok(path.clone()), |s| s.begin("test/readme"))
            .unwrap();
        assert!(path.exists());
        assert_eq!(task.phase(), Phase::Pending);
        downloads
            .access(|| panic!("already active"), |_| Ok(()))
            .unwrap();
        downloads.shutdown();
        downloads.shutdown();
        assert_eq!(task.phase(), Phase::Cancelled);
        assert!(downloads.store.lock().unwrap().is_none());
        assert!(downloads
            .access(|| panic!("already closed"), |_| Ok(()))
            .is_err());
        let reopened = Store::open(&path).unwrap();
        assert_eq!(reopened.status().unwrap().entries[0].state, "interrupted");
    }

    #[test]
    fn repository_names_cannot_supply_a_url_or_extra_path() {
        assert_eq!(
            repository("  Team/Notes.V2_1-rc ").unwrap(),
            "team/notes.v2_1-rc"
        );
        for bad in [
            "https://x.org/n",
            "a/b/c",
            "a/..",
            "/file",
            "a/x?token",
            "a/b#ref",
            "a/b%2fc",
            "a/文档",
            "a\\b/c",
            "a/-/../n",
        ] {
            assert!(repository(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn upgrade_trims_old_records_and_cache_and_recovers_interrupted_tasks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("downloads.sqlite3");
        let mut old = Database::open(&path, &MIGRATIONS[..1]).unwrap();
        let cache = Cache::new(CAPACITY, Duration::from_secs(3600));
        cache.init(old.connection()).unwrap();
        for i in 0..25 {
            let repo = format!("owner/r{i}");
            let state = if i == 24 { "running" } else { "ready" };
            old.connection()
                .execute(
                    "INSERT INTO downloads (repo, state) VALUES (?1, ?2)",
                    [&repo, state],
                )
                .unwrap();
            cache.put(old.connection_mut(), &repo, b"old").unwrap();
        }
        drop(old);
        let mut store = Store::open(&path).unwrap();
        let before = store.status().unwrap();
        assert_eq!(before.used, 60);
        assert_eq!(before.entries.len(), 20);
        assert_eq!(before.entries[0].repo, "owner/r24");
        assert_eq!(before.entries[0].state, "interrupted");
        assert_eq!(before.entries[0].updated_at, 0);
        assert_eq!(before.entries[19].repo, "owner/r5");
        assert_eq!(store.read("owner/r24").unwrap(), b"old");
        store.begin("owner/next").unwrap();
        assert!(store.read("owner/r5").is_err());
        assert_eq!(store.status().unwrap().used, 57);
        assert_eq!(
            store
                .db
                .connection()
                .query_row("SELECT count(*) FROM downloads", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            20
        );
    }

    #[test]
    fn refresh_errors_keep_previous_bytes_and_cleanup_is_explicit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("downloads.sqlite3");
        let mut store = Store::open(&path).unwrap();
        let repo = "docs/repo";
        store.begin(repo).unwrap();
        assert_eq!(store.begin("another/repo").unwrap_err(), BUSY);
        assert_eq!(store.clear(true).unwrap_err(), BUSY);
        store.finish(repo, Ok("内容".as_bytes().to_vec())).unwrap();
        for invalid in [
            Err(DownloadError::Http(404)),
            Ok(vec![0xff]),
            Ok(vec![]),
            Ok(b"bad\0text".to_vec()),
        ] {
            store.begin(repo).unwrap();
            store.finish(repo, invalid).unwrap();
            let s = store.status().unwrap();
            assert_eq!(s.entries.len(), 1);
            assert_eq!(s.entries[0].state, "failed");
            assert!(s.entries[0].cached);
            assert_eq!(store.read(repo).unwrap(), "内容".as_bytes());
        }
        store.clear(false).unwrap();
        let after = store.status().unwrap();
        assert_eq!(after.entries.len(), 1);
        assert!(!after.entries[0].cached);
        assert_eq!(after.used, 0);
        store.clear(true).unwrap();
        assert!(store.status().unwrap().entries.is_empty());
    }

    #[test]
    fn failed_history_commit_rolls_back_the_cache_update() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("downloads.sqlite3");
        let mut store = Store::open(&path).unwrap();
        let repo = "docs/repo";
        store.begin(repo).unwrap();
        store.finish(repo, Ok(b"previous".to_vec())).unwrap();
        store.begin(repo).unwrap();
        store
            .db
            .connection()
            .execute_batch(
                "CREATE TEMP TRIGGER reject_result BEFORE UPDATE ON downloads
             BEGIN SELECT RAISE(ABORT, 'test write failure'); END;",
            )
            .unwrap();
        assert!(store.finish(repo, Ok(b"new".to_vec())).is_err());
        drop(store);
        let restored = Store::open(&path).unwrap();
        assert_eq!(restored.read(repo).unwrap(), b"previous");
        assert_eq!(restored.status().unwrap().entries[0].state, "interrupted");
    }
}
