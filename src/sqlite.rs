//! 应用自有 SQLite 数据库和按版本顺序执行的迁移。

pub use rusqlite;
use rusqlite::{ffi, Connection, Error, Result, TransactionBehavior};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Manager, Runtime};

#[derive(Debug)]
pub struct Database(Connection);

impl Database {
    /// 创建宿主的本机应用数据目录并定位单个数据库文件。
    pub fn path_for_app<R: Runtime>(app: &AppHandle<R>, filename: &str) -> io::Result<PathBuf> {
        let path = Path::new(filename);
        if path.file_name() != Some(path.as_os_str()) || filename.contains(['/', '\\', ':']) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let dir = app.path().app_local_data_dir().map_err(io::Error::other)?;
        fs::create_dir_all(&dir)?;
        Ok(dir.join(path))
    }

    /// 打开已有目录中的数据库，启用外键并在同一事务中完成所有待执行的升级。
    ///
    /// 每个元素为一个版本的可信 SQL，首项对应版本 1。只追加版本，不在脚本中
    /// 自行提交事务或修改 user_version。已有版本更高时拒绝打开。
    pub fn open(path: &Path, migrations: &[&str]) -> Result<Self> {
        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "foreign_keys", true)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current: usize = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let pending = migrations.get(current..).ok_or_else(|| {
            Error::SqliteFailure(
                ffi::Error::new(ffi::SQLITE_SCHEMA),
                Some(format!("数据库版本 {current} 超出应用支持范围")),
            )
        })?;
        for sql in pending {
            tx.execute_batch(sql)?;
        }
        if !pending.is_empty() {
            tx.pragma_update(None, "user_version", migrations.len())?;
        }
        tx.commit()?;
        Ok(Self(conn))
    }

    pub fn connection(&self) -> &Connection {
        &self.0
    }

    pub fn connection_mut(&mut self) -> &mut Connection {
        &mut self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const V1: &str = "CREATE TABLE jobs (name TEXT PRIMARY KEY);";
    const V2: &str = "ALTER TABLE jobs ADD COLUMN bytes INTEGER NOT NULL DEFAULT 0;";

    #[test]
    fn upgrade_preserves_rows_and_reopening_skips_applied_scripts() -> Result<()> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("任务.sqlite");
        let db = Database::open(&path, &[V1])?;
        db.connection()
            .execute("INSERT INTO jobs (name) VALUES (?1)", ["文档"])?;
        drop(db);
        for _ in 0..2 {
            let db = Database::open(&path, &[V1, V2])?;
            let bytes: u64 = db.connection().query_row(
                "SELECT bytes FROM jobs WHERE name = ?1",
                ["文档"],
                |row| row.get(0),
            )?;
            assert_eq!(bytes, 0);
        }
        assert!(Database::open(&path, &[V1]).is_err());
        let db = Database::open(&path, &[V1, V2])?;
        let version: i32 = db
            .connection()
            .pragma_query_value(None, "user_version", |row| row.get(0))?;
        assert_eq!(version, 2);
        Ok(())
    }

    #[test]
    fn a_failed_upgrade_rolls_back_all_pending_schema_and_data_changes() -> Result<()> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite");
        let db = Database::open(&path, &[V1])?;
        db.connection()
            .execute("INSERT INTO jobs VALUES ('saved')", [])?;
        drop(db);
        let failing = "DELETE FROM jobs; INSERT INTO missing VALUES (1);";
        assert!(Database::open(&path, &[V1, V2, failing]).is_err());
        let db = Database::open(&path, &[V1])?;
        let name: String = db
            .connection()
            .query_row("SELECT name FROM jobs", [], |row| row.get(0))?;
        assert_eq!(name, "saved");
        drop(db);
        Database::open(&path, &[V1, V2])?;
        Ok(())
    }
}
