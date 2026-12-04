//! Database connection and query utilities.

use aloud_types::{
    Asset, AssetList, AssetQuery, AssetSortField, ImportError, ImportJob, ImportState,
    LibraryError, MatchCandidate, MatchReason, OfficialTrack, SortOrder, TrackId,
};
use chrono::{DateTime, Utc};
use sqlx::{sqlite::SqlitePoolOptions, Pool, Row, Sqlite};
use std::path::Path;
use tracing::{debug, info, warn};
use uuid::Uuid;

const SCHEMA_SQL: &str = include_str!("../migrations/001_initial_schema.sql");

/// Database handle for the library.
#[derive(Clone)]
pub struct Database {
    pool: Pool<Sqlite>,
}

impl Database {
    /// Create a new database connection.
    pub async fn new(db_path: &Path) -> Result<Self, LibraryError> {
        let db_url = format!("sqlite:{}?mode=rwc", db_path.display());

        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect(&db_url)
            .await
            .map_err(|e| LibraryError::InvalidPath(format!("Database error: {}", e)))?;

        let db = Self { pool };
        db.run_migrations().await?;

        info!("Database initialized at {}", db_path.display());
        Ok(db)
    }

    /// Create an in-memory database (for testing).
    pub async fn in_memory() -> Result<Self, LibraryError> {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .map_err(|e| LibraryError::InvalidPath(format!("Database error: {}", e)))?;

        let db = Self { pool };
        db.run_migrations().await?;

        debug!("In-memory database initialized");
        Ok(db)
    }

    /// Run database migrations.
    async fn run_migrations(&self) -> Result<(), LibraryError> {
        sqlx::query(SCHEMA_SQL)
            .execute(&self.pool)
            .await
            .map_err(|e| LibraryError::InvalidPath(format!("Migration error: {}", e)))?;

        debug!("Database migrations completed");
        Ok(())
    }

    // === Asset Operations ===

    /// Insert a new asset.
    pub async fn insert_asset(&self, asset: &Asset, file_path: &str) -> Result<(), LibraryError> {
        sqlx::query(
            r#"
            INSERT INTO assets (
                id, file_path, filename, title, artist, album,
                duration_ms, format, sample_rate, bit_depth, bitrate_kbps,
                file_size, imported_at, file_modified_at, content_hash, file_exists
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(asset.id.to_string())
        .bind(file_path)
        .bind(&asset.filename)
        .bind(&asset.title)
        .bind(&asset.artist)
        .bind(&asset.album)
        .bind(asset.duration_ms as i64)
        .bind(&asset.format)
        .bind(asset.sample_rate.map(|v| v as i64))
        .bind(asset.bit_depth.map(|v| v as i64))
        .bind(asset.bitrate_kbps.map(|v| v as i64))
        .bind(asset.file_size as i64)
        .bind(asset.imported_at.to_rfc3339())
        .bind(asset.file_modified_at.to_rfc3339())
        .bind(&asset.content_hash)
        .bind(asset.file_exists)
        .execute(&self.pool)
        .await
        .map_err(|e| LibraryError::InvalidPath(format!("Insert error: {}", e)))?;

        debug!("Inserted asset: {}", asset.id);
        Ok(())
    }

    /// Get asset by ID.
    pub async fn get_asset(&self, id: Uuid) -> Result<Option<Asset>, LibraryError> {
        let row = sqlx::query(
            r#"
            SELECT id, filename, title, artist, album, duration_ms, format,
                   sample_rate, bit_depth, bitrate_kbps, file_size,
                   imported_at, file_modified_at, content_hash, file_exists
            FROM assets WHERE id = ?
            "#,
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| LibraryError::InvalidPath(format!("Query error: {}", e)))?;

        Ok(row.map(|r| self.row_to_asset(&r)))
    }

    /// Get internal file path for an asset (never exposed to UI).
    pub async fn get_asset_path(&self, id: Uuid) -> Result<Option<String>, LibraryError> {
        let row = sqlx::query("SELECT file_path FROM assets WHERE id = ?")
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| LibraryError::InvalidPath(format!("Query error: {}", e)))?;

        Ok(row.map(|r| r.get("file_path")))
    }

    /// Check if an asset with the given content hash exists.
    pub async fn asset_exists_by_hash(&self, hash: &str) -> Result<bool, LibraryError> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM assets WHERE content_hash = ?")
            .bind(hash)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| LibraryError::InvalidPath(format!("Query error: {}", e)))?;

        Ok(count > 0)
    }

    /// List assets with query parameters.
    pub async fn list_assets(&self, query: &AssetQuery) -> Result<AssetList, LibraryError> {
        let mut sql = String::from(
            r#"
            SELECT id, filename, title, artist, album, duration_ms, format,
                   sample_rate, bit_depth, bitrate_kbps, file_size,
                   imported_at, file_modified_at, content_hash, file_exists
            FROM assets WHERE 1=1
            "#,
        );
        let mut count_sql = String::from("SELECT COUNT(*) FROM assets WHERE 1=1");

        // Build WHERE clause
        if let Some(q) = &query.query {
            let filter = format!(
                " AND (title LIKE '%{}%' OR artist LIKE '%{}%' OR album LIKE '%{}%' OR filename LIKE '%{}%')",
                q, q, q, q
            );
            sql.push_str(&filter);
            count_sql.push_str(&filter);
        }

        if let Some(format) = &query.format {
            let filter = format!(" AND format = '{}'", format);
            sql.push_str(&filter);
            count_sql.push_str(&filter);
        }

        // Sort
        let sort_col = match query.sort_by {
            AssetSortField::ImportedAt => "imported_at",
            AssetSortField::Title => "COALESCE(title, filename)",
            AssetSortField::Artist => "COALESCE(artist, '')",
            AssetSortField::Album => "COALESCE(album, '')",
            AssetSortField::Duration => "duration_ms",
            AssetSortField::Filename => "filename",
        };
        let sort_dir = match query.sort_order {
            SortOrder::Asc => "ASC",
            SortOrder::Desc => "DESC",
        };
        sql.push_str(&format!(" ORDER BY {} {}", sort_col, sort_dir));

        // Pagination
        let limit = query.limit.min(100);
        sql.push_str(&format!(" LIMIT {} OFFSET {}", limit, query.offset));

        // Execute queries
        let total: i64 = sqlx::query_scalar(&count_sql)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| LibraryError::InvalidPath(format!("Count error: {}", e)))?;

        let rows = sqlx::query(&sql)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| LibraryError::InvalidPath(format!("Query error: {}", e)))?;

        let items: Vec<Asset> = rows.iter().map(|r| self.row_to_asset(r)).collect();

        Ok(AssetList {
            items,
            total: total as u32,
            offset: query.offset,
            limit,
        })
    }

    /// Delete an asset (removes from index, not the original file).
    pub async fn delete_asset(&self, id: Uuid) -> Result<bool, LibraryError> {
        let result = sqlx::query("DELETE FROM assets WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await
            .map_err(|e| LibraryError::InvalidPath(format!("Delete error: {}", e)))?;

        Ok(result.rows_affected() > 0)
    }

    /// Update file_exists status for an asset.
    pub async fn update_asset_exists(&self, id: Uuid, exists: bool) -> Result<(), LibraryError> {
        sqlx::query("UPDATE assets SET file_exists = ? WHERE id = ?")
            .bind(exists)
            .bind(id.to_string())
            .execute(&self.pool)
            .await
            .map_err(|e| LibraryError::InvalidPath(format!("Update error: {}", e)))?;

        Ok(())
    }

    fn row_to_asset(&self, row: &sqlx::sqlite::SqliteRow) -> Asset {
        Asset {
            id: Uuid::parse_str(row.get::<String, _>("id").as_str()).unwrap_or_default(),
            filename: row.get("filename"),
            title: row.get("title"),
            artist: row.get("artist"),
            album: row.get("album"),
            duration_ms: row.get::<i64, _>("duration_ms") as u64,
            format: row.get("format"),
            sample_rate: row.get::<Option<i64>, _>("sample_rate").map(|v| v as u32),
            bit_depth: row.get::<Option<i64>, _>("bit_depth").map(|v| v as u16),
            bitrate_kbps: row.get::<Option<i64>, _>("bitrate_kbps").map(|v| v as u32),
            file_size: row.get::<i64, _>("file_size") as u64,
            imported_at: DateTime::parse_from_rfc3339(row.get::<String, _>("imported_at").as_str())
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now()),
            file_modified_at: DateTime::parse_from_rfc3339(
                row.get::<String, _>("file_modified_at").as_str(),
            )
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
            content_hash: row.get("content_hash"),
            file_exists: row.get::<i64, _>("file_exists") != 0,
        }
    }

    // === Match Operations ===

    /// Insert a match candidate.
    pub async fn insert_match(&self, m: &MatchCandidate) -> Result<(), LibraryError> {
        let reasons_json = serde_json::to_string(&m.reasons).unwrap_or_else(|_| "[]".to_string());

        sqlx::query(
            r#"
            INSERT OR REPLACE INTO match_candidates (
                id, asset_id, track_encrypted_id, track_original_id,
                confidence, reasons, confirmed, rejected, created_at, resolved_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(m.id.to_string())
        .bind(m.asset_id.to_string())
        .bind(&m.track_encrypted_id)
        .bind(m.track_original_id)
        .bind(m.confidence)
        .bind(reasons_json)
        .bind(m.confirmed)
        .bind(m.rejected)
        .bind(m.created_at.to_rfc3339())
        .bind(m.resolved_at.map(|dt| dt.to_rfc3339()))
        .execute(&self.pool)
        .await
        .map_err(|e| LibraryError::InvalidPath(format!("Insert match error: {}", e)))?;

        Ok(())
    }

    /// Get pending (unresolved) matches for an asset.
    pub async fn get_pending_matches(
        &self,
        asset_id: Uuid,
    ) -> Result<Vec<MatchCandidate>, LibraryError> {
        let rows = sqlx::query(
            r#"
            SELECT id, asset_id, track_encrypted_id, track_original_id,
                   confidence, reasons, confirmed, rejected, created_at, resolved_at
            FROM match_candidates
            WHERE asset_id = ? AND confirmed = 0 AND rejected = 0
            ORDER BY confidence DESC
            "#,
        )
        .bind(asset_id.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| LibraryError::InvalidPath(format!("Query error: {}", e)))?;

        Ok(rows.iter().map(|r| self.row_to_match(r)).collect())
    }

    /// Get confirmed match for an asset (if any).
    pub async fn get_confirmed_match(
        &self,
        asset_id: Uuid,
    ) -> Result<Option<MatchCandidate>, LibraryError> {
        let row = sqlx::query(
            r#"
            SELECT id, asset_id, track_encrypted_id, track_original_id,
                   confidence, reasons, confirmed, rejected, created_at, resolved_at
            FROM match_candidates
            WHERE asset_id = ? AND confirmed = 1
            "#,
        )
        .bind(asset_id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| LibraryError::InvalidPath(format!("Query error: {}", e)))?;

        Ok(row.map(|r| self.row_to_match(&r)))
    }

    /// Get match by ID.
    pub async fn get_match(&self, id: Uuid) -> Result<Option<MatchCandidate>, LibraryError> {
        let row = sqlx::query(
            r#"
            SELECT id, asset_id, track_encrypted_id, track_original_id,
                   confidence, reasons, confirmed, rejected, created_at, resolved_at
            FROM match_candidates WHERE id = ?
            "#,
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| LibraryError::InvalidPath(format!("Query error: {}", e)))?;

        Ok(row.map(|r| self.row_to_match(&r)))
    }

    /// Resolve a match (confirm or reject).
    pub async fn resolve_match(&self, id: Uuid, confirm: bool) -> Result<bool, LibraryError> {
        let now = Utc::now().to_rfc3339();
        let result = sqlx::query(
            "UPDATE match_candidates SET confirmed = ?, rejected = ?, resolved_at = ? WHERE id = ?",
        )
        .bind(confirm)
        .bind(!confirm)
        .bind(&now)
        .bind(id.to_string())
        .execute(&self.pool)
        .await
        .map_err(|e| LibraryError::InvalidPath(format!("Update error: {}", e)))?;

        Ok(result.rows_affected() > 0)
    }

    /// Get confirmed match by track encrypted ID.
    pub async fn get_confirmed_match_by_track(
        &self,
        track_encrypted_id: &str,
    ) -> Result<Option<MatchCandidate>, LibraryError> {
        let row = sqlx::query(
            r#"
            SELECT id, asset_id, track_encrypted_id, track_original_id,
                   confidence, reasons, confirmed, rejected, created_at, resolved_at
            FROM match_candidates
            WHERE track_encrypted_id = ? AND confirmed = 1
            "#,
        )
        .bind(track_encrypted_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| LibraryError::InvalidPath(format!("Query error: {}", e)))?;

        Ok(row.map(|r| self.row_to_match(&r)))
    }

    fn row_to_match(&self, row: &sqlx::sqlite::SqliteRow) -> MatchCandidate {
        let reasons_json: String = row.get("reasons");
        let reasons: Vec<MatchReason> =
            serde_json::from_str(&reasons_json).unwrap_or_else(|_| vec![]);

        MatchCandidate {
            id: Uuid::parse_str(row.get::<String, _>("id").as_str()).unwrap_or_default(),
            asset_id: Uuid::parse_str(row.get::<String, _>("asset_id").as_str()).unwrap_or_default(),
            track_encrypted_id: row.get("track_encrypted_id"),
            track_original_id: row.get("track_original_id"),
            confidence: row.get("confidence"),
            reasons,
            confirmed: row.get::<i64, _>("confirmed") != 0,
            rejected: row.get::<i64, _>("rejected") != 0,
            created_at: DateTime::parse_from_rfc3339(row.get::<String, _>("created_at").as_str())
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now()),
            resolved_at: row
                .get::<Option<String>, _>("resolved_at")
                .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
                .map(|dt| dt.with_timezone(&Utc)),
        }
    }

    // === Import Job Operations ===

    /// Insert a new import job.
    pub async fn insert_import_job(&self, job: &ImportJob, source_path: &str) -> Result<(), LibraryError> {
        let errors_json = serde_json::to_string(&job.errors).unwrap_or_else(|_| "[]".to_string());

        sqlx::query(
            r#"
            INSERT INTO import_jobs (
                id, state, source_path, recursive, total_files, processed_files,
                imported_files, skipped_files, failed_files, errors, started_at, completed_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(job.id.to_string())
        .bind(format!("{:?}", job.state).to_lowercase())
        .bind(source_path)
        .bind(true)
        .bind(job.total_files as i64)
        .bind(job.processed_files as i64)
        .bind(job.imported_files as i64)
        .bind(job.skipped_files as i64)
        .bind(job.failed_files as i64)
        .bind(errors_json)
        .bind(job.started_at.to_rfc3339())
        .bind(job.completed_at.map(|dt| dt.to_rfc3339()))
        .execute(&self.pool)
        .await
        .map_err(|e| LibraryError::InvalidPath(format!("Insert job error: {}", e)))?;

        Ok(())
    }

    /// Update import job progress.
    pub async fn update_import_job(&self, job: &ImportJob) -> Result<(), LibraryError> {
        let errors_json = serde_json::to_string(&job.errors).unwrap_or_else(|_| "[]".to_string());

        sqlx::query(
            r#"
            UPDATE import_jobs SET
                state = ?, total_files = ?, processed_files = ?,
                imported_files = ?, skipped_files = ?, failed_files = ?,
                errors = ?, completed_at = ?
            WHERE id = ?
            "#,
        )
        .bind(format!("{:?}", job.state).to_lowercase())
        .bind(job.total_files as i64)
        .bind(job.processed_files as i64)
        .bind(job.imported_files as i64)
        .bind(job.skipped_files as i64)
        .bind(job.failed_files as i64)
        .bind(errors_json)
        .bind(job.completed_at.map(|dt| dt.to_rfc3339()))
        .bind(job.id.to_string())
        .execute(&self.pool)
        .await
        .map_err(|e| LibraryError::InvalidPath(format!("Update job error: {}", e)))?;

        Ok(())
    }

    /// Get import job by ID.
    pub async fn get_import_job(&self, id: Uuid) -> Result<Option<ImportJob>, LibraryError> {
        let row = sqlx::query(
            r#"
            SELECT id, state, total_files, processed_files, imported_files,
                   skipped_files, failed_files, errors, started_at, completed_at
            FROM import_jobs WHERE id = ?
            "#,
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| LibraryError::InvalidPath(format!("Query error: {}", e)))?;

        Ok(row.map(|r| self.row_to_import_job(&r)))
    }

    /// Check if there's an active import job.
    pub async fn has_active_import(&self) -> Result<bool, LibraryError> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM import_jobs WHERE state IN ('pending', 'scanning', 'importing')",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|e| LibraryError::InvalidPath(format!("Query error: {}", e)))?;

        Ok(count > 0)
    }

    fn row_to_import_job(&self, row: &sqlx::sqlite::SqliteRow) -> ImportJob {
        let state_str: String = row.get("state");
        let state = match state_str.as_str() {
            "pending" => ImportState::Pending,
            "scanning" => ImportState::Scanning,
            "importing" => ImportState::Importing,
            "completed" => ImportState::Completed,
            "failed" => ImportState::Failed,
            "cancelled" => ImportState::Cancelled,
            _ => ImportState::Failed,
        };

        let errors_json: String = row.get("errors");
        let errors: Vec<ImportError> =
            serde_json::from_str(&errors_json).unwrap_or_else(|_| vec![]);

        ImportJob {
            id: Uuid::parse_str(row.get::<String, _>("id").as_str()).unwrap_or_default(),
            state,
            total_files: row.get::<i64, _>("total_files") as u32,
            processed_files: row.get::<i64, _>("processed_files") as u32,
            imported_files: row.get::<i64, _>("imported_files") as u32,
            skipped_files: row.get::<i64, _>("skipped_files") as u32,
            failed_files: row.get::<i64, _>("failed_files") as u32,
            started_at: DateTime::parse_from_rfc3339(row.get::<String, _>("started_at").as_str())
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now()),
            completed_at: row
                .get::<Option<String>, _>("completed_at")
                .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
                .map(|dt| dt.with_timezone(&Utc)),
            errors,
        }
    }

    // === Track Cache Operations ===

    /// Cache an official track.
    pub async fn cache_track(&self, track: &OfficialTrack, ttl_secs: i64) -> Result<(), LibraryError> {
        let now = Utc::now();
        let expires = now + chrono::Duration::seconds(ttl_secs);

        sqlx::query(
            r#"
            INSERT OR REPLACE INTO official_track_cache (
                encrypted_id, original_id, title, artist, album,
                duration_ms, cover_url, playable, unavailable_reason,
                cached_at, expires_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(&track.id.encrypted_id)
        .bind(track.id.original_id)
        .bind(&track.title)
        .bind(&track.artist)
        .bind(&track.album)
        .bind(track.duration_ms as i64)
        .bind(&track.cover_url)
        .bind(track.playable)
        .bind(&track.unavailable_reason)
        .bind(now.to_rfc3339())
        .bind(expires.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(|e| LibraryError::InvalidPath(format!("Cache error: {}", e)))?;

        Ok(())
    }

    /// Get cached track if not expired.
    pub async fn get_cached_track(
        &self,
        encrypted_id: &str,
    ) -> Result<Option<OfficialTrack>, LibraryError> {
        let now = Utc::now().to_rfc3339();
        let row = sqlx::query(
            r#"
            SELECT encrypted_id, original_id, title, artist, album,
                   duration_ms, cover_url, playable, unavailable_reason
            FROM official_track_cache
            WHERE encrypted_id = ? AND expires_at > ?
            "#,
        )
        .bind(encrypted_id)
        .bind(&now)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| LibraryError::InvalidPath(format!("Query error: {}", e)))?;

        Ok(row.map(|r| OfficialTrack {
            id: TrackId {
                encrypted_id: r.get("encrypted_id"),
                original_id: r.get("original_id"),
            },
            title: r.get("title"),
            artist: r.get("artist"),
            album: r.get("album"),
            duration_ms: r.get::<i64, _>("duration_ms") as u64,
            cover_url: r.get("cover_url"),
            playable: r.get::<i64, _>("playable") != 0,
            unavailable_reason: r.get("unavailable_reason"),
            aliases: None,
        }))
    }

    /// Clean up expired cache entries.
    pub async fn cleanup_expired_cache(&self) -> Result<u64, LibraryError> {
        let now = Utc::now().to_rfc3339();
        let result = sqlx::query("DELETE FROM official_track_cache WHERE expires_at < ?")
            .bind(&now)
            .execute(&self.pool)
            .await
            .map_err(|e| LibraryError::InvalidPath(format!("Cleanup error: {}", e)))?;

        Ok(result.rows_affected())
    }

    // === Config Operations ===

    /// Get a config value.
    pub async fn get_config(&self, key: &str) -> Result<Option<String>, LibraryError> {
        let row = sqlx::query("SELECT value FROM app_config WHERE key = ?")
            .bind(key)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| LibraryError::InvalidPath(format!("Config error: {}", e)))?;

        Ok(row.map(|r| r.get("value")))
    }

    /// Set a config value.
    pub async fn set_config(&self, key: &str, value: &str) -> Result<(), LibraryError> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT OR REPLACE INTO app_config (key, value, updated_at) VALUES (?, ?, ?)",
        )
        .bind(key)
        .bind(value)
        .bind(&now)
        .execute(&self.pool)
        .await
        .map_err(|e| LibraryError::InvalidPath(format!("Config error: {}", e)))?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_database_creation() {
        let db = Database::in_memory().await.unwrap();
        assert!(db.get_config("schema_version").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn test_asset_crud() {
        let db = Database::in_memory().await.unwrap();

        let asset = Asset {
            id: Uuid::new_v4(),
            filename: "test.mp3".to_string(),
            title: Some("Test Song".to_string()),
            artist: Some("Test Artist".to_string()),
            album: None,
            duration_ms: 180000,
            format: "mp3".to_string(),
            sample_rate: Some(44100),
            bit_depth: None,
            bitrate_kbps: Some(320),
            file_size: 5000000,
            imported_at: Utc::now(),
            file_modified_at: Utc::now(),
            content_hash: "abc123".to_string(),
            file_exists: true,
        };

        db.insert_asset(&asset, "/path/to/test.mp3").await.unwrap();

        let retrieved = db.get_asset(asset.id).await.unwrap().unwrap();
        assert_eq!(retrieved.filename, "test.mp3");
        assert_eq!(retrieved.title, Some("Test Song".to_string()));

        let path = db.get_asset_path(asset.id).await.unwrap().unwrap();
        assert_eq!(path, "/path/to/test.mp3");

        assert!(db.asset_exists_by_hash("abc123").await.unwrap());
        assert!(!db.asset_exists_by_hash("xyz789").await.unwrap());

        assert!(db.delete_asset(asset.id).await.unwrap());
        assert!(db.get_asset(asset.id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_match_operations() {
        let db = Database::in_memory().await.unwrap();

        let asset = Asset {
            id: Uuid::new_v4(),
            filename: "test.mp3".to_string(),
            title: Some("Test".to_string()),
            artist: None,
            album: None,
            duration_ms: 180000,
            format: "mp3".to_string(),
            sample_rate: None,
            bit_depth: None,
            bitrate_kbps: None,
            file_size: 1000,
            imported_at: Utc::now(),
            file_modified_at: Utc::now(),
            content_hash: "hash".to_string(),
            file_exists: true,
        };
        db.insert_asset(&asset, "/test.mp3").await.unwrap();

        let match_candidate = MatchCandidate {
            id: Uuid::new_v4(),
            asset_id: asset.id,
            track_encrypted_id: "a".repeat(32),
            track_original_id: 12345,
            confidence: 0.95,
            reasons: vec![MatchReason::TitleExact],
            confirmed: false,
            rejected: false,
            created_at: Utc::now(),
            resolved_at: None,
        };

        db.insert_match(&match_candidate).await.unwrap();

        let pending = db.get_pending_matches(asset.id).await.unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].confidence, 0.95);

        db.resolve_match(match_candidate.id, true).await.unwrap();

        let confirmed = db.get_confirmed_match(asset.id).await.unwrap().unwrap();
        assert!(confirmed.confirmed);
        assert!(!confirmed.rejected);
    }
}
