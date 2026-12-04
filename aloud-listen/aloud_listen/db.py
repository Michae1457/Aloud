from __future__ import annotations

import sqlite3
from pathlib import Path

SCHEMA = """
CREATE TABLE IF NOT EXISTS settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS works (
  work_id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  artist TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS recordings (
  recording_id TEXT PRIMARY KEY,
  work_id TEXT NOT NULL,
  title TEXT NOT NULL,
  artist TEXT NOT NULL,
  version_type TEXT NOT NULL DEFAULT 'unknown',
  year INTEGER,
  duration_ms INTEGER,
  cover_url TEXT,
  official_id TEXT,
  encrypted_id TEXT,
  file_id TEXT,
  can_play_in_official_shell INTEGER NOT NULL DEFAULT 0,
  availability TEXT NOT NULL DEFAULT 'playable',
  placeholder_platform TEXT,
  source_label TEXT,
  FOREIGN KEY (work_id) REFERENCES works(work_id)
);

CREATE TABLE IF NOT EXISTS events (
  event_id INTEGER PRIMARY KEY AUTOINCREMENT,
  recording_id TEXT NOT NULL,
  work_id TEXT NOT NULL,
  play_session_id TEXT NOT NULL,
  engine TEXT NOT NULL,
  started_at TEXT NOT NULL,
  ended_at TEXT,
  heard_ms INTEGER NOT NULL DEFAULT 0,
  qualified INTEGER NOT NULL DEFAULT 0,
  calendar_date TEXT NOT NULL,
  source TEXT NOT NULL,
  FOREIGN KEY (recording_id) REFERENCES recordings(recording_id)
);

CREATE INDEX IF NOT EXISTS idx_events_date ON events(calendar_date);
CREATE INDEX IF NOT EXISTS idx_events_work ON events(work_id, calendar_date);
CREATE INDEX IF NOT EXISTS idx_events_session ON events(play_session_id);
CREATE INDEX IF NOT EXISTS idx_recordings_file ON recordings(file_id);
CREATE INDEX IF NOT EXISTS idx_recordings_work ON recordings(work_id);
"""


def connect(path: Path) -> sqlite3.Connection:
    path.parent.mkdir(parents=True, exist_ok=True)
    conn = sqlite3.connect(path, timeout=30)
    conn.row_factory = sqlite3.Row
    conn.execute("PRAGMA foreign_keys = ON")
    conn.execute("PRAGMA journal_mode = WAL")
    conn.executescript(SCHEMA)
    return conn
