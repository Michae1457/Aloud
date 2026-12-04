-- Aloud Library Database Schema
-- Version: 001
-- Description: Initial schema for local library, matches, and metadata cache

-- Assets table: indexed local audio files
-- NOTE: file_path is internal only, never exposed to UI process
CREATE TABLE IF NOT EXISTS assets (
    id TEXT PRIMARY KEY NOT NULL,  -- UUID
    file_path TEXT NOT NULL UNIQUE,  -- Absolute path (internal only)
    filename TEXT NOT NULL,  -- Display name
    title TEXT,
    artist TEXT,
    album TEXT,
    duration_ms INTEGER NOT NULL,
    format TEXT NOT NULL,
    sample_rate INTEGER,
    bit_depth INTEGER,
    bitrate_kbps INTEGER,
    file_size INTEGER NOT NULL,
    imported_at TEXT NOT NULL,  -- ISO 8601
    file_modified_at TEXT NOT NULL,  -- ISO 8601
    content_hash TEXT NOT NULL,  -- SHA-256 hash for deduplication
    file_exists INTEGER NOT NULL DEFAULT 1  -- Boolean
);

CREATE INDEX IF NOT EXISTS idx_assets_title ON assets(title);
CREATE INDEX IF NOT EXISTS idx_assets_artist ON assets(artist);
CREATE INDEX IF NOT EXISTS idx_assets_album ON assets(album);
CREATE INDEX IF NOT EXISTS idx_assets_content_hash ON assets(content_hash);
CREATE INDEX IF NOT EXISTS idx_assets_imported_at ON assets(imported_at);

-- Match candidates: suggested matches between local assets and official catalog
-- User must confirm before a track is considered "has file"
CREATE TABLE IF NOT EXISTS match_candidates (
    id TEXT PRIMARY KEY NOT NULL,  -- UUID
    asset_id TEXT NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
    track_encrypted_id TEXT NOT NULL,  -- 32-hex
    track_original_id INTEGER NOT NULL,
    confidence REAL NOT NULL,  -- 0.0 - 1.0
    reasons TEXT NOT NULL,  -- JSON array of MatchReason
    confirmed INTEGER NOT NULL DEFAULT 0,  -- Boolean
    rejected INTEGER NOT NULL DEFAULT 0,  -- Boolean
    created_at TEXT NOT NULL,  -- ISO 8601
    resolved_at TEXT,  -- ISO 8601, when confirmed/rejected
    UNIQUE(asset_id, track_encrypted_id)
);

CREATE INDEX IF NOT EXISTS idx_matches_asset_id ON match_candidates(asset_id);
CREATE INDEX IF NOT EXISTS idx_matches_track_id ON match_candidates(track_encrypted_id);
CREATE INDEX IF NOT EXISTS idx_matches_confirmed ON match_candidates(confirmed);

-- Import jobs: track import progress
CREATE TABLE IF NOT EXISTS import_jobs (
    id TEXT PRIMARY KEY NOT NULL,  -- UUID
    state TEXT NOT NULL,  -- ImportState enum
    source_path TEXT NOT NULL,  -- Internal only
    recursive INTEGER NOT NULL DEFAULT 1,  -- Boolean
    total_files INTEGER NOT NULL DEFAULT 0,
    processed_files INTEGER NOT NULL DEFAULT 0,
    imported_files INTEGER NOT NULL DEFAULT 0,
    skipped_files INTEGER NOT NULL DEFAULT 0,
    failed_files INTEGER NOT NULL DEFAULT 0,
    errors TEXT NOT NULL DEFAULT '[]',  -- JSON array of ImportError
    started_at TEXT NOT NULL,  -- ISO 8601
    completed_at TEXT  -- ISO 8601
);

CREATE INDEX IF NOT EXISTS idx_import_jobs_state ON import_jobs(state);
CREATE INDEX IF NOT EXISTS idx_import_jobs_started_at ON import_jobs(started_at);

-- Official metadata cache: cached track info from NetEase
-- This avoids redundant API calls within cache TTL
CREATE TABLE IF NOT EXISTS official_track_cache (
    encrypted_id TEXT PRIMARY KEY NOT NULL,  -- 32-hex
    original_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    album TEXT,
    duration_ms INTEGER NOT NULL,
    cover_url TEXT,
    playable INTEGER NOT NULL,  -- Boolean
    unavailable_reason TEXT,
    cached_at TEXT NOT NULL,  -- ISO 8601
    expires_at TEXT NOT NULL  -- ISO 8601
);

CREATE INDEX IF NOT EXISTS idx_track_cache_original_id ON official_track_cache(original_id);
CREATE INDEX IF NOT EXISTS idx_track_cache_expires ON official_track_cache(expires_at);

-- Auth metadata references (actual tokens in OS keychain)
-- This table only stores non-sensitive metadata
CREATE TABLE IF NOT EXISTS auth_sessions (
    id TEXT PRIMARY KEY NOT NULL,  -- UUID
    user_id INTEGER NOT NULL,
    nickname TEXT NOT NULL,
    avatar_url TEXT,
    vip_type INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,  -- ISO 8601
    expires_at TEXT NOT NULL,  -- ISO 8601
    last_refreshed_at TEXT,  -- ISO 8601
    is_active INTEGER NOT NULL DEFAULT 1  -- Boolean
);

CREATE INDEX IF NOT EXISTS idx_auth_sessions_active ON auth_sessions(is_active);

-- App configuration (non-sensitive settings)
CREATE TABLE IF NOT EXISTS app_config (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL  -- ISO 8601
);

-- Insert default configuration
INSERT OR IGNORE INTO app_config (key, value, updated_at) VALUES
    ('schema_version', '001', datetime('now')),
    ('credentials_configured', 'false', datetime('now')),
    ('mpv_path', '', datetime('now')),
    ('official_service_path', '', datetime('now'));
