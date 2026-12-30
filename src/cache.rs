//! 每个数据库共用一张缓存表。容量按值的字节数计算，命中时续期并刷新淘汰顺序。

use rusqlite::{ffi, params, Connection, Error, OptionalExtension, Result, Transaction};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy)]
pub struct Cache {
    max_bytes: i64,
    ttl_ms: i64,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

impl Cache {
    /// 有效期精确到毫秒。零时长的内容立即过期。
    pub fn new(max_bytes: u64, ttl: Duration) -> Self {
        Self {
            max_bytes: i64::try_from(max_bytes).unwrap_or(i64::MAX),
            ttl_ms: i64::try_from(ttl.as_millis()).unwrap_or(i64::MAX),
        }
    }

    /// 初始化独立缓存表，并按当前期限和容量清理旧内容。保留宿主的 user_version。
    pub fn init(&self, conn: &Connection) -> Result<()> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS desktop_kit_cache (
                seq INTEGER PRIMARY KEY,
                cache_key TEXT NOT NULL UNIQUE,
                value BLOB NOT NULL,
                used_ms INTEGER NOT NULL
            );",
        )?;
        self.prune(conn)
    }

    /// 写入或替换一个键。单项超出容量时拒绝写入并保留原值。
    pub fn put(&self, conn: &mut Connection, key: &str, value: &[u8]) -> Result<()> {
        let tx = conn.transaction()?;
        self.put_in(&tx, key, value)?;
        tx.commit()
    }

    /// 在宿主事务中同时更新缓存和业务数据，提交及回滚由宿主负责。
    pub fn put_in(&self, tx: &Transaction<'_>, key: &str, value: &[u8]) -> Result<()> {
        if value.len() as u64 > self.max_bytes as u64 {
            return Err(Error::SqliteFailure(
                ffi::Error::new(ffi::SQLITE_TOOBIG),
                Some("单项内容超过缓存容量".into()),
            ));
        }
        tx.execute(
            "INSERT OR REPLACE INTO desktop_kit_cache(cache_key, value, used_ms)
             VALUES (?1, ?2, ?3)",
            params![key, value, now_ms()],
        )?;
        self.prune(tx)
    }

    fn prune(&self, conn: &Connection) -> Result<()> {
        conn.execute(
            "DELETE FROM desktop_kit_cache WHERE used_ms <= ?1",
            [now_ms() - self.ttl_ms],
        )?;
        // 从最近使用的值开始累计，整批移除放不下的项和所有更旧的项。
        conn.execute(
            "WITH sizes AS (
                SELECT seq, SUM(length(value)) OVER (ORDER BY seq DESC) AS bytes
                FROM desktop_kit_cache
             )
             DELETE FROM desktop_kit_cache WHERE seq IN (SELECT seq FROM sizes WHERE bytes > ?1)",
            [self.max_bytes],
        )?;
        Ok(())
    }

    /// 命中时按独立递增序号刷新访问顺序，同一毫秒内的读取也有先后。
    pub fn get(&self, conn: &Connection, key: &str) -> Result<Option<Vec<u8>>> {
        let now = now_ms();
        conn.query_row(
            "UPDATE desktop_kit_cache
             SET used_ms = ?1, seq = (SELECT MAX(seq) + 1 FROM desktop_kit_cache)
             WHERE cache_key = ?2 AND used_ms > ?3 RETURNING value",
            params![now, key, now - self.ttl_ms],
            |row| row.get(0),
        )
        .optional()
    }

    /// 列出未过期的键，最近访问的在前。不会续期。
    pub fn keys(&self, conn: &Connection) -> Result<Vec<String>> {
        let mut stmt = conn.prepare(
            "SELECT cache_key FROM desktop_kit_cache WHERE used_ms > ?1 ORDER BY seq DESC",
        )?;
        let rows = stmt.query_map([now_ms() - self.ttl_ms], |row| row.get(0))?;
        rows.collect()
    }

    /// 未过期值的总字节数，不含数据库页、索引和键。
    pub fn usage(&self, conn: &Connection) -> Result<u64> {
        conn.query_row(
            "SELECT COALESCE(SUM(length(value)), 0) FROM desktop_kit_cache WHERE used_ms > ?1",
            [now_ms() - self.ttl_ms],
            |row| row.get(0),
        )
    }

    pub fn remove(&self, conn: &Connection, key: &str) -> Result<()> {
        conn.execute("DELETE FROM desktop_kit_cache WHERE cache_key = ?1", [key])?;
        Ok(())
    }

    pub fn clear(&self, conn: &Connection) -> Result<()> {
        conn.execute("DELETE FROM desktop_kit_cache", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_counts_bytes_preserves_oversized_replacement_and_skips_inspection() -> Result<()> {
        let mut conn = Connection::open_in_memory()?;
        let cache = Cache::new(6, Duration::from_secs(60));
        cache.init(&conn)?;
        cache.put(&mut conn, "a", b"ab")?;
        cache.put(&mut conn, "b", b"cdef")?;
        assert_eq!(cache.get(&conn, "a")?.unwrap(), b"ab");
        assert_eq!(cache.keys(&conn)?, ["a", "b"]);
        assert_eq!(cache.usage(&conn)?, 6);
        cache.put(&mut conn, "c", b"ghi")?;
        assert_eq!(cache.keys(&conn)?, ["c", "a"]);
        assert_eq!(cache.get(&conn, "b")?, None);
        assert!(cache.put(&mut conn, "a", b"1234567").is_err());
        assert_eq!(cache.usage(&conn)?, 5);
        assert_eq!(cache.get(&conn, "a")?.unwrap(), b"ab");
        cache.put(&mut conn, "a", b"123456")?;
        assert_eq!(cache.keys(&conn)?, ["a"]);
        Ok(())
    }

    #[test]
    fn reopened_cache_obeys_expiry_and_reduced_capacity_without_touching_history() -> Result<()> {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("cache.db");
        let mut conn = Connection::open(&path)?;
        conn.execute_batch(
            "CREATE TABLE history (id INTEGER);
             INSERT INTO history VALUES (42);
             PRAGMA user_version = 7;",
        )?;
        let cache = Cache::new(32, Duration::from_secs(60));
        cache.init(&conn)?;
        let key = "文档'); DROP TABLE history;--";
        cache.put(&mut conn, "old", b"old")?;
        cache.put(&mut conn, key, &[0, 255])?;
        cache.put(&mut conn, "stale", b"stale")?;
        conn.execute(
            "UPDATE desktop_kit_cache SET used_ms = 0 WHERE cache_key = 'stale'",
            [],
        )?;
        assert_eq!(cache.keys(&conn)?, [key, "old"]);
        assert_eq!(cache.usage(&conn)?, 5);
        assert_eq!(cache.get(&conn, "stale")?, None);
        drop(conn);

        let conn = Connection::open(path)?;
        let cache = Cache::new(2, Duration::from_secs(60));
        cache.init(&conn)?;
        assert_eq!(cache.keys(&conn)?, [key]);
        assert_eq!(cache.get(&conn, key)?.unwrap(), [0, 255]);
        cache.remove(&conn, key)?;
        assert_eq!(cache.usage(&conn)?, 0);
        cache.clear(&conn)?;
        let version: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let id: i32 = conn.query_row("SELECT id FROM history", [], |row| row.get(0))?;
        assert_eq!((version, id), (7, 42));
        Ok(())
    }

    #[test]
    fn rolling_back_host_transaction_also_restores_evicted_values() -> Result<()> {
        let mut conn = Connection::open_in_memory()?;
        let cache = Cache::new(3, Duration::from_secs(60));
        cache.init(&conn)?;
        cache.put(&mut conn, "old", b"old")?;
        let tx = conn.transaction()?;
        cache.put_in(&tx, "new", b"new")?;
        assert_eq!(cache.keys(&tx)?, ["new"]);
        tx.rollback()?;
        assert_eq!(cache.keys(&conn)?, ["old"]);
        cache.clear(&conn)?;
        assert!(cache.keys(&conn)?.is_empty());
        Ok(())
    }
}
