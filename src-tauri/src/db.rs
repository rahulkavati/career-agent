use crate::error::Result;
use serde::{Serialize, de::DeserializeOwned};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;
use std::path::Path;
use std::time::Duration;

pub type Db = SqlitePool;

const MIGRATIONS: &[(i64, &str)] = &[(1, include_str!("../migrations/0001_init.sql")), (2, include_str!("../migrations/0002_discovery.sql")), (3, include_str!("../migrations/0003_pipeline.sql")), (4, include_str!("../migrations/0004_tracker.sql")), (5, include_str!("../migrations/0005_roles.sql")), (6, include_str!("../migrations/0006_apply_runs.sql")), (7, include_str!("../migrations/0007_applied_undo.sql")), (8, include_str!("../migrations/0008_ai_answers.sql")), (9, include_str!("../migrations/0009_newgrad.sql")), (10, include_str!("../migrations/0010_email_match.sql")), (11, include_str!("../migrations/0011_search_prefix.sql"))];

pub async fn open(path: &Path) -> Result<Db> {
    let opts = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(60));
    let pool = SqlitePoolOptions::new().max_connections(4).connect_with(opts).await?;
    migrate(&pool).await?;
    Ok(pool)
}

#[cfg(test)]
pub async fn open_memory() -> Result<Db> {
    let opts = SqliteConnectOptions::new().filename(":memory:");
    let pool = SqlitePoolOptions::new().max_connections(1).connect_with(opts).await?;
    migrate(&pool).await?;
    Ok(pool)
}

async fn migrate(pool: &Db) -> Result<()> {
    let current: i64 = sqlx::query_scalar("PRAGMA user_version").fetch_one(pool).await?;
    for (version, sql) in MIGRATIONS {
        if *version > current {
            let mut tx = pool.begin().await?;
            sqlx::raw_sql(*sql).execute(&mut *tx).await?;
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!("PRAGMA user_version = {version}"))).execute(&mut *tx).await?;
            tx.commit().await?;
        }
    }
    Ok(())
}

pub fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub async fn get<T: DeserializeOwned>(db: &Db, key: &str) -> Result<Option<T>> {
    let v: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
        .bind(key)
        .fetch_optional(db)
        .await?;
    Ok(match v {
        Some(s) => Some(serde_json::from_str(&s)?),
        None => None,
    })
}

pub async fn set<T: Serialize>(db: &Db, key: &str, value: &T) -> Result<()> {
    sqlx::query("INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(key)
        .bind(serde_json::to_string(value)?)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn log(db: &Db, kind: &str, message: impl AsRef<str>) {
    let _ = sqlx::query("INSERT INTO activity (ts, kind, message) VALUES (?, ?, ?)")
        .bind(now())
        .bind(kind)
        .bind(message.as_ref())
        .execute(db)
        .await;
}
