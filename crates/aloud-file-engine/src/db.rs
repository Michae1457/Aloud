//! SQLite persistence for practice sessions. Files stay on disk; the database
//! keeps the session, recipes, recordings, analysis cache, and scrobble outbox.

use crate::error::EngineError;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::path::Path;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS assets (
    file_id TEXT PRIMARY KEY,
    body_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY,
    status TEXT NOT NULL,
    snapshot_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS recipes (
    id TEXT PRIMARY KEY,
    session_id TEXT,
    body_json TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS recordings (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    path TEXT NOT NULL,
    frames INTEGER NOT NULL,
    status TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    ended_at INTEGER
);
CREATE TABLE IF NOT EXISTS analysis_cache (
    content_hash TEXT PRIMARY KEY,
    file_id TEXT,
    body_json TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS progress (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    body_json TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS scrobble_outbox (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    body_json TEXT NOT NULL,
    delivered INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS stem_jobs (
    file_id TEXT PRIMARY KEY,
    body_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
"#;

#[derive(Clone)]
pub struct Store {
    pool: SqlitePool,
}

impl Store {
    pub async fn open(path: &Path) -> Result<Self, EngineError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| EngineError::storage(format!("无法创建数据库目录：{err}")))?;
        }
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;
        let store = Self { pool };
        for statement in SCHEMA.split(';') {
            let statement = statement.trim();
            if statement.is_empty() {
                continue;
            }
            sqlx::query(statement).execute(&store.pool).await?;
        }
        Ok(store)
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }

    pub async fn put_asset(
        &self,
        file_id: &str,
        body: &str,
        updated_at: i64,
    ) -> Result<(), EngineError> {
        sqlx::query(
            "INSERT INTO assets (file_id, body_json, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(file_id) DO UPDATE SET body_json = excluded.body_json, updated_at = excluded.updated_at",
        )
        .bind(file_id)
        .bind(body)
        .bind(updated_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_assets(&self) -> Result<Vec<(String, String)>, EngineError> {
        let rows = sqlx::query("SELECT file_id, body_json FROM assets ORDER BY file_id")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .into_iter()
            .map(|row| (row.get::<String, _>(0), row.get::<String, _>(1)))
            .collect())
    }

    pub async fn save_session(
        &self,
        id: &str,
        status: &str,
        snapshot: &str,
        updated_at: i64,
    ) -> Result<(), EngineError> {
        sqlx::query(
            "INSERT INTO sessions (id, status, snapshot_json, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET status = excluded.status, snapshot_json = excluded.snapshot_json, updated_at = excluded.updated_at",
        )
        .bind(id)
        .bind(status)
        .bind(snapshot)
        .bind(updated_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn latest_open_session(&self) -> Result<Option<String>, EngineError> {
        let row = sqlx::query(
            "SELECT snapshot_json FROM sessions WHERE status != 'ended' ORDER BY updated_at DESC LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|row| row.get::<String, _>(0)))
    }

    pub async fn session_by_id(&self, id: &str) -> Result<Option<String>, EngineError> {
        let row = sqlx::query("SELECT snapshot_json FROM sessions WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|row| row.get::<String, _>(0)))
    }

    pub async fn put_recipe(
        &self,
        id: &str,
        session_id: Option<&str>,
        body: &str,
        created_at: i64,
    ) -> Result<(), EngineError> {
        sqlx::query(
            "INSERT INTO recipes (id, session_id, body_json, created_at) VALUES (?1, ?2, ?3, ?4)",
        )
        .bind(id)
        .bind(session_id)
        .bind(body)
        .bind(created_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_recipes(&self) -> Result<Vec<String>, EngineError> {
        let rows = sqlx::query("SELECT body_json FROM recipes ORDER BY created_at")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .into_iter()
            .map(|row| row.get::<String, _>(0))
            .collect())
    }

    pub async fn recipe(&self, id: &str) -> Result<Option<String>, EngineError> {
        let row = sqlx::query("SELECT body_json FROM recipes WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|row| row.get::<String, _>(0)))
    }

    pub async fn put_recording(
        &self,
        id: &str,
        session_id: &str,
        path: &str,
        frames: i64,
        status: &str,
        started_at: i64,
        ended_at: Option<i64>,
    ) -> Result<(), EngineError> {
        sqlx::query(
            "INSERT INTO recordings (id, session_id, path, frames, status, started_at, ended_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET path = excluded.path, frames = excluded.frames, status = excluded.status, ended_at = excluded.ended_at",
        )
        .bind(id)
        .bind(session_id)
        .bind(path)
        .bind(frames)
        .bind(status)
        .bind(started_at)
        .bind(ended_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_recordings(
        &self,
    ) -> Result<Vec<(String, String, String, i64, String)>, EngineError> {
        let rows = sqlx::query(
            "SELECT id, session_id, path, frames, status FROM recordings ORDER BY started_at",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| (row.get(0), row.get(1), row.get(2), row.get(3), row.get(4)))
            .collect())
    }

    pub async fn get_analysis(&self, hash: &str) -> Result<Option<String>, EngineError> {
        let row = sqlx::query("SELECT body_json FROM analysis_cache WHERE content_hash = ?1")
            .bind(hash)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|row| row.get::<String, _>(0)))
    }

    pub async fn put_analysis(
        &self,
        hash: &str,
        file_id: &str,
        body: &str,
        created_at: i64,
    ) -> Result<(), EngineError> {
        sqlx::query(
            "INSERT INTO analysis_cache (content_hash, file_id, body_json, created_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(content_hash) DO NOTHING",
        )
        .bind(hash)
        .bind(file_id)
        .bind(body)
        .bind(created_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn analysis_count(&self) -> Result<i64, EngineError> {
        let row = sqlx::query("SELECT COUNT(*) FROM analysis_cache")
            .fetch_one(&self.pool)
            .await?;
        Ok(row.get(0))
    }

    pub async fn save_progress(&self, body: &str) -> Result<(), EngineError> {
        sqlx::query(
            "INSERT INTO progress (id, body_json) VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET body_json = excluded.body_json",
        )
        .bind(body)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn load_progress(&self) -> Result<Option<String>, EngineError> {
        let row = sqlx::query("SELECT body_json FROM progress WHERE id = 1")
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|row| row.get::<String, _>(0)))
    }

    pub async fn enqueue_scrobble(&self, body: &str, created_at: i64) -> Result<(), EngineError> {
        sqlx::query(
            "INSERT INTO scrobble_outbox (body_json, delivered, created_at) VALUES (?1, 0, ?2)",
        )
        .bind(body)
        .bind(created_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn pending_scrobbles(&self) -> Result<Vec<(i64, String)>, EngineError> {
        let rows = sqlx::query(
            "SELECT id, body_json FROM scrobble_outbox WHERE delivered = 0 ORDER BY id",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| (row.get::<i64, _>(0), row.get::<String, _>(1)))
            .collect())
    }

    pub async fn mark_scrobble(&self, id: i64) -> Result<(), EngineError> {
        sqlx::query("UPDATE scrobble_outbox SET delivered = 1 WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn put_stem(
        &self,
        file_id: &str,
        body: &str,
        updated_at: i64,
    ) -> Result<(), EngineError> {
        sqlx::query(
            "INSERT INTO stem_jobs (file_id, body_json, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(file_id) DO UPDATE SET body_json = excluded.body_json, updated_at = excluded.updated_at",
        )
        .bind(file_id)
        .bind(body)
        .bind(updated_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
