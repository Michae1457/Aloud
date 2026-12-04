from __future__ import annotations

import sqlite3
from datetime import date, datetime
from typing import Any

from . import identity, timeutil

QUALIFY_MS = 30_000
QUALIFY_RATIO = 0.5
COOL_WEEKS = 8
REPEAT_WEEKS = 2


class Store:
    def __init__(self, conn: sqlite3.Connection):
        self.conn = conn

    def get_setting(self, key: str, default: str | None = None) -> str | None:
        row = self.conn.execute("SELECT value FROM settings WHERE key = ?", (key,)).fetchone()
        return row["value"] if row else default

    def set_setting(self, key: str, value: str) -> None:
        self.conn.execute(
            "INSERT INTO settings(key, value) VALUES(?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            (key, value),
        )
        self.conn.commit()

    def recording_started_on(self) -> date | None:
        raw = self.get_setting("recording_started_on")
        return timeutil.parse_date(raw) if raw else None

    def _ensure_started(self, when: date) -> None:
        current = self.recording_started_on()
        if current is None or when < current:
            self.set_setting("recording_started_on", when.isoformat())

    def upsert_work(self, work_id: str, title: str, artist: str) -> None:
        self.conn.execute(
            """
            INSERT INTO works(work_id, title, artist) VALUES(?, ?, ?)
            ON CONFLICT(work_id) DO UPDATE SET
              title = COALESCE(NULLIF(excluded.title, ''), works.title),
              artist = COALESCE(NULLIF(excluded.artist, ''), works.artist)
            """,
            (work_id, title, artist),
        )

    def upsert_recording(self, rec: dict[str, Any]) -> None:
        self.upsert_work(rec["work_id"], rec.get("title") or "", rec.get("artist") or "")
        self.conn.execute(
            """
            INSERT INTO recordings(
              recording_id, work_id, title, artist, version_type, year, duration_ms,
              cover_url, official_id, encrypted_id, file_id, can_play_in_official_shell,
              availability, placeholder_platform, source_label
            ) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(recording_id) DO UPDATE SET
              work_id = excluded.work_id,
              title = COALESCE(NULLIF(excluded.title, ''), recordings.title),
              artist = COALESCE(NULLIF(excluded.artist, ''), recordings.artist),
              version_type = CASE WHEN excluded.version_type != 'unknown' THEN excluded.version_type ELSE recordings.version_type END,
              year = COALESCE(excluded.year, recordings.year),
              duration_ms = COALESCE(excluded.duration_ms, recordings.duration_ms),
              cover_url = COALESCE(excluded.cover_url, recordings.cover_url),
              official_id = COALESCE(excluded.official_id, recordings.official_id),
              encrypted_id = COALESCE(excluded.encrypted_id, recordings.encrypted_id),
              file_id = COALESCE(excluded.file_id, recordings.file_id),
              can_play_in_official_shell = MAX(recordings.can_play_in_official_shell, excluded.can_play_in_official_shell),
              availability = excluded.availability,
              placeholder_platform = COALESCE(excluded.placeholder_platform, recordings.placeholder_platform),
              source_label = COALESCE(excluded.source_label, recordings.source_label)
            """,
            (
                rec["recording_id"],
                rec["work_id"],
                rec.get("title") or "",
                rec.get("artist") or "",
                rec.get("version_type") or "unknown",
                rec.get("year"),
                rec.get("duration_ms"),
                rec.get("cover_url"),
                rec.get("official_id"),
                rec.get("encrypted_id"),
                rec.get("file_id"),
                1 if rec.get("can_play_in_official_shell") else 0,
                rec.get("availability") or "playable",
                rec.get("placeholder_platform"),
                rec.get("source_label"),
            ),
        )

    def get_recording(self, recording_id: str) -> dict[str, Any] | None:
        row = self.conn.execute(
            "SELECT * FROM recordings WHERE recording_id = ?", (recording_id,)
        ).fetchone()
        return dict(row) if row else None

    def recordings_for_work(self, work_id: str) -> list[dict[str, Any]]:
        rows = self.conn.execute(
            "SELECT * FROM recordings WHERE work_id = ? ORDER BY title", (work_id,)
        ).fetchall()
        return [dict(r) for r in rows]

    def recording_by_file(self, file_id: str) -> dict[str, Any] | None:
        row = self.conn.execute(
            "SELECT * FROM recordings WHERE file_id = ?", (file_id,)
        ).fetchone()
        return dict(row) if row else None

    def link_file(self, recording_id: str, file_id: str) -> dict[str, Any]:
        rec = self.get_recording(recording_id)
        if rec is None:
            raise KeyError(recording_id)
        self.conn.execute(
            "UPDATE recordings SET file_id = ? WHERE recording_id = ?",
            (file_id, recording_id),
        )
        self.conn.commit()
        updated = self.get_recording(recording_id)
        assert updated is not None
        return updated

    def is_qualified(self, heard_ms: int, duration_ms: int | None) -> bool:
        if heard_ms >= QUALIFY_MS:
            return True
        if duration_ms and duration_ms > 0 and heard_ms >= duration_ms * QUALIFY_RATIO:
            return True
        return False

    def scrobble(self, payload: dict[str, Any]) -> dict[str, Any]:
        title = payload.get("title") or ""
        artist = payload.get("artist") or ""
        official_id = payload.get("officialId") or payload.get("official_id")
        file_id = payload.get("fileId") or payload.get("file_id")
        recording_id = payload.get("recordingId") or payload.get("recording_id")
        if not recording_id:
            if official_id:
                recording_id = identity.netease_recording_id(str(official_id))
            elif file_id:
                recording_id = identity.file_recording_id(str(file_id))
            else:
                raise ValueError("recordingId, officialId or fileId is required")

        work_id = payload.get("workId") or payload.get("work_id") or identity.work_id_for(title, artist)
        started = timeutil.parse_iso(payload["startedAt"] if "startedAt" in payload else payload["started_at"])
        ended_raw = payload.get("endedAt") or payload.get("ended_at")
        ended = timeutil.parse_iso(ended_raw) if ended_raw else None
        heard_ms = int(payload.get("heardMs") or payload.get("heard_ms") or 0)
        if heard_ms <= 0 and ended is not None:
            heard_ms = max(0, int((ended - started).total_seconds() * 1000))
        duration_ms = payload.get("durationMs") or payload.get("duration_ms")
        duration_ms = int(duration_ms) if duration_ms is not None else None
        engine = payload.get("engine") or "official_shell"
        if engine not in ("official_shell", "file_engine"):
            raise ValueError("engine must be official_shell or file_engine")
        session_id = payload.get("playSessionId") or payload.get("play_session_id")
        if not session_id:
            raise ValueError("playSessionId is required")

        kind, _ = identity.parse_recording_id(recording_id)
        can_official = bool(payload.get("canPlayInOfficialShell", kind == "netease"))
        source = "local"
        day = timeutil.calendar_date(started)
        qualified = self.is_qualified(heard_ms, duration_ms)

        rec = {
            "recording_id": recording_id,
            "work_id": work_id,
            "title": title,
            "artist": artist,
            "version_type": payload.get("versionType")
            or identity.classify_version(title, payload.get("album"), payload.get("alias")),
            "year": payload.get("year"),
            "duration_ms": duration_ms,
            "cover_url": payload.get("coverUrl") or payload.get("cover_url"),
            "official_id": str(official_id) if official_id else (official_id_from(recording_id)),
            "encrypted_id": payload.get("encryptedId") or payload.get("encrypted_id"),
            "file_id": str(file_id) if file_id else (file_id_from(recording_id)),
            "can_play_in_official_shell": can_official,
            "availability": payload.get("availability") or "playable",
            "placeholder_platform": payload.get("placeholderPlatform"),
            "source_label": payload.get("sourceLabel") or ("网易云" if kind == "netease" else "文件"),
        }
        self.upsert_recording(rec)

        existing = self.conn.execute(
            "SELECT event_id FROM events WHERE play_session_id = ? AND recording_id = ? AND ended_at IS NULL",
            (session_id, recording_id),
        ).fetchone()
        if existing and ended is None:
            # Progress ping: extend heard_ms on the open event.
            self.conn.execute(
                """
                UPDATE events SET heard_ms = MAX(heard_ms, ?), qualified = ?
                WHERE event_id = ?
                """,
                (heard_ms, 1 if qualified else 0, existing["event_id"]),
            )
            event_id = existing["event_id"]
        elif existing and ended is not None:
            self.conn.execute(
                """
                UPDATE events SET ended_at = ?, heard_ms = ?, qualified = ?
                WHERE event_id = ?
                """,
                (timeutil.to_iso(ended), heard_ms, 1 if qualified else 0, existing["event_id"]),
            )
            event_id = existing["event_id"]
        else:
            cur = self.conn.execute(
                """
                INSERT INTO events(
                  recording_id, work_id, play_session_id, engine, started_at, ended_at,
                  heard_ms, qualified, calendar_date, source
                ) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    recording_id,
                    work_id,
                    session_id,
                    engine,
                    timeutil.to_iso(started),
                    timeutil.to_iso(ended) if ended else None,
                    heard_ms,
                    1 if qualified else 0,
                    day.isoformat(),
                    source,
                ),
            )
            event_id = cur.lastrowid

        self._ensure_started(day)
        self.conn.commit()
        return {"eventId": event_id, "qualified": qualified, "recordingId": recording_id, "workId": work_id}

    def import_official_event(self, payload: dict[str, Any]) -> None:
        """Store an official-imported listen. Never overwrites local events."""
        payload = dict(payload)
        started = timeutil.parse_iso(payload["startedAt"] if "startedAt" in payload else payload["started_at"])
        day = timeutil.calendar_date(started)
        title = payload.get("title") or ""
        artist = payload.get("artist") or ""
        official_id = payload.get("officialId") or payload.get("official_id")
        recording_id = payload.get("recordingId") or identity.netease_recording_id(str(official_id))
        work_id = payload.get("workId") or identity.work_id_for(title, artist)
        heard_ms = int(payload.get("heardMs") or payload.get("heard_ms") or QUALIFY_MS)
        duration_ms = payload.get("durationMs") or payload.get("duration_ms")
        self.upsert_recording(
            {
                "recording_id": recording_id,
                "work_id": work_id,
                "title": title,
                "artist": artist,
                "version_type": identity.classify_version(title),
                "year": payload.get("year"),
                "duration_ms": int(duration_ms) if duration_ms is not None else None,
                "cover_url": payload.get("coverUrl"),
                "official_id": str(official_id) if official_id else official_id_from(recording_id),
                "encrypted_id": payload.get("encryptedId"),
                "file_id": None,
                "can_play_in_official_shell": True,
                "availability": "playable",
                "placeholder_platform": None,
                "source_label": "网易云",
            }
        )
        self.conn.execute(
            """
            INSERT INTO events(
              recording_id, work_id, play_session_id, engine, started_at, ended_at,
              heard_ms, qualified, calendar_date, source
            ) VALUES(?, ?, ?, 'official_shell', ?, ?, ?, ?, ?, 'official')
            """,
            (
                recording_id,
                work_id,
                payload.get("playSessionId") or f"official:{recording_id}:{day.isoformat()}",
                timeutil.to_iso(started),
                payload.get("endedAt"),
                heard_ms,
                1 if self.is_qualified(heard_ms, int(duration_ms) if duration_ms else None) else 0,
                day.isoformat(),
            ),
        )
        self._ensure_started(day)
        self.conn.commit()

    def years(self) -> dict[str, Any]:
        rows = self.conn.execute(
            "SELECT DISTINCT substr(calendar_date, 1, 4) AS y FROM events ORDER BY y DESC"
        ).fetchall()
        started = self.recording_started_on()
        return {
            "years": [int(r["y"]) for r in rows],
            "recordingStartedOn": started.isoformat() if started else None,
        }

    def months(self, year: int) -> dict[str, Any]:
        rows = self.conn.execute(
            """
            SELECT DISTINCT CAST(substr(calendar_date, 6, 2) AS INTEGER) AS m
            FROM events WHERE calendar_date LIKE ?
            ORDER BY m
            """,
            (f"{year:04d}-%",),
        ).fetchall()
        has = {r["m"] for r in rows}
        return {
            "year": year,
            "months": [{"month": m, "hasRecords": m in has} for m in range(1, 13)],
        }

    def _day_items(self, day: date, preview_limit: int | None = None) -> list[dict[str, Any]]:
        sql = """
            SELECT e.recording_id, e.work_id, e.source, COUNT(*) AS listen_count,
                   r.title, r.artist, r.cover_url, r.file_id, r.can_play_in_official_shell,
                   r.official_id, r.encrypted_id, r.duration_ms, r.version_type
            FROM events e
            JOIN recordings r ON r.recording_id = e.recording_id
            WHERE e.calendar_date = ? AND e.qualified = 1
            GROUP BY e.recording_id, e.source
            ORDER BY listen_count DESC, r.title
        """
        rows = self.conn.execute(sql, (day.isoformat(),)).fetchall()
        items = []
        for r in rows:
            items.append(
                {
                    "workId": r["work_id"],
                    "recordingId": r["recording_id"],
                    "title": r["title"],
                    "artist": r["artist"],
                    "coverUrl": r["cover_url"],
                    "listenCount": r["listen_count"],
                    "source": r["source"],
                    "hasFile": bool(r["file_id"]),
                    "fileId": r["file_id"],
                    "canPlayInOfficialShell": bool(r["can_play_in_official_shell"]),
                    "officialId": r["official_id"],
                    "encryptedId": r["encrypted_id"],
                    "versionType": r["version_type"],
                }
            )
        if preview_limit is not None:
            return items[:preview_limit]
        return items

    def month_days(self, year: int, month: int) -> dict[str, Any]:
        days = []
        for d in timeutil.iter_month_days(year, month):
            items = self._day_items(d)
            top = items[0] if items else None
            preview = []
            for item in items:
                preview.append(
                    {
                        **{k: item[k] for k in ("title", "artist", "coverUrl", "source", "recordingId", "workId")},
                        "isTopOfDay": top is not None
                        and item["recordingId"] == top["recordingId"]
                        and item["source"] == top["source"]
                        and item["listenCount"] == top["listenCount"],
                    }
                )
            days.append(
                {
                    "date": d.isoformat(),
                    "empty": len(items) == 0,
                    "items": preview,
                }
            )
        return {"year": year, "month": month, "days": days}

    def day_detail(self, day: date) -> dict[str, Any]:
        items = self._day_items(day)
        playable = [i for i in items if i["canPlayInOfficialShell"] and i["officialId"]]
        return {
            "date": day.isoformat(),
            "weekday": timeutil.weekday_zh(day),
            "top": items,
            "playTasteAvailable": len(playable) > 0,
        }

    def play_taste(self, day: date) -> dict[str, Any]:
        items = self._day_items(day)
        queue = []
        seen = set()
        for item in items:
            if not item["canPlayInOfficialShell"] or not item["officialId"]:
                continue
            if item["recordingId"] in seen:
                continue
            seen.add(item["recordingId"])
            queue.append(
                {
                    "recordingId": item["recordingId"],
                    "encryptedId": item["encryptedId"],
                    "originalId": item["officialId"],
                    "title": item["title"],
                    "artist": item["artist"],
                }
            )
        if not queue:
            return {
                "ok": False,
                "code": "NO_OFFICIAL_PLAYABLE",
                "reason": "NO_OFFICIAL_PLAYABLE",
                "queue": [],
            }
        return {"ok": True, "queue": queue}

    def relationship(self, work_id: str, as_of: date | None = None) -> dict[str, Any]:
        as_of = as_of or timeutil.now().date()
        rows = self.conn.execute(
            """
            SELECT calendar_date, source, COUNT(*) AS c
            FROM events
            WHERE work_id = ? AND qualified = 1 AND calendar_date <= ?
            GROUP BY calendar_date, source
            """,
            (work_id, as_of.isoformat()),
        ).fetchall()
        if not rows:
            return {"workId": work_id, "points": [], "phases": {"startedRepeating": None, "cooledOff": None, "returned": None}}

        dates = [timeutil.parse_date(r["calendar_date"]) for r in rows]
        first = timeutil.week_start(min(dates))
        last = timeutil.week_start(as_of)
        weeks: dict[date, dict[str, int]] = {}
        cursor = first
        from datetime import timedelta

        while cursor <= last:
            weeks[cursor] = {"official": 0, "local": 0}
            cursor += timedelta(days=7)
        for r in rows:
            ws = timeutil.week_start(timeutil.parse_date(r["calendar_date"]))
            if ws in weeks:
                weeks[ws][r["source"]] += r["c"]

        ordered = sorted(weeks.items())
        totals = [v["official"] + v["local"] for _, v in ordered]
        median = sorted(totals)[len(totals) // 2] if totals else 0

        started = None
        for i in range(len(ordered) - REPEAT_WEEKS + 1):
            if all((ordered[i + j][1]["official"] + ordered[i + j][1]["local"]) > median for j in range(REPEAT_WEEKS)):
                started = ordered[i][0]
                break

        cooled = None
        if started is not None:
            start_idx = next(i for i, (w, _) in enumerate(ordered) if w == started)
            run = 0
            run_start = None
            for w, counts in ordered[start_idx + REPEAT_WEEKS :]:
                total = counts["official"] + counts["local"]
                if total == 0:
                    if run == 0:
                        run_start = w
                    run += 1
                    if run >= COOL_WEEKS:
                        cooled = run_start
                        break
                else:
                    run = 0
                    run_start = None

        returned = None
        if cooled is not None:
            for w, counts in ordered:
                if w > cooled + timedelta(days=7 * (COOL_WEEKS - 1)) and (counts["official"] + counts["local"]) > 0:
                    returned = w
                    break

        points = [
            {
                "weekStart": w.isoformat(),
                "officialCount": counts["official"],
                "localCount": counts["local"],
            }
            for w, counts in ordered
        ]
        return {
            "workId": work_id,
            "asOf": as_of.isoformat(),
            "points": points,
            "phases": {
                "startedRepeating": started.isoformat() if started else None,
                "cooledOff": cooled.isoformat() if cooled else None,
                "returned": returned.isoformat() if returned else None,
            },
        }

    def stats(self, work_id: str | None = None, file_id: str | None = None) -> dict[str, Any]:
        if not work_id and not file_id:
            raise ValueError("workId or fileId is required")
        if file_id and not work_id:
            rec = self.recording_by_file(file_id) or self.get_recording(identity.file_recording_id(file_id))
            if rec:
                work_id = rec["work_id"]
            else:
                return {"workId": None, "fileId": file_id, "listenCount": 0, "lastHeardAt": None}
        if file_id:
            row = self.conn.execute(
                """
                SELECT COUNT(*) AS c, MAX(e.started_at) AS last_at
                FROM events e
                JOIN recordings r ON r.recording_id = e.recording_id
                WHERE e.qualified = 1 AND (e.work_id = ? OR r.file_id = ?)
                """,
                (work_id, file_id),
            ).fetchone()
        else:
            row = self.conn.execute(
                """
                SELECT COUNT(*) AS c, MAX(started_at) AS last_at
                FROM events
                WHERE qualified = 1 AND work_id = ?
                """,
                (work_id,),
            ).fetchone()
        return {
            "workId": work_id,
            "fileId": file_id,
            "listenCount": row["c"] if row else 0,
            "lastHeardAt": row["last_at"] if row else None,
        }

    def parallel_lives(
        self,
        recording_id: str | None = None,
        work_id: str | None = None,
        *,
        playback_layer: str = "official",
        deck_a: str | None = None,
        deck_b: str | None = None,
        catalog_tracks: list[dict[str, Any]] | None = None,
    ) -> dict[str, Any]:
        rec = self.get_recording(recording_id) if recording_id else None
        if recording_id and rec is None and catalog_tracks:
            # Allow opening from a catalog-only current track.
            seed = next((t for t in catalog_tracks if t.get("recording_id") == recording_id), catalog_tracks[0])
            self.upsert_recording(seed)
            self.conn.commit()
            rec = self.get_recording(seed["recording_id"])
        if work_id is None:
            if rec is None:
                raise KeyError("recording or work not found")
            work_id = rec["work_id"]
        if catalog_tracks:
            for track in catalog_tracks:
                self.upsert_recording(track)
            self.conn.commit()

        versions_raw = self.recordings_for_work(work_id)
        current_id = rec["recording_id"] if rec else (recording_id or (versions_raw[0]["recording_id"] if versions_raw else None))
        versions = []
        seen_types = {v["version_type"] for v in versions_raw}
        for v in versions_raw:
            on_deck = None
            if v.get("file_id") and v["file_id"] == deck_a:
                on_deck = "A"
            elif v.get("file_id") and v["file_id"] == deck_b:
                on_deck = "B"
            versions.append(self._version_payload(v, current_id, playback_layer, on_deck))

        # Preserve missing type rows only when we already know the work and catalog
        # was queried: types not found stay as missing_in_catalog placeholders.
        if catalog_tracks is not None:
            for kind, label in (("studio", "录音室版"), ("live", "现场"), ("remix", "Remix"), ("cover", "翻唱")):
                if kind not in seen_types:
                    versions.append(
                        {
                            "recordingId": None,
                            "title": label,
                            "artist": rec["artist"] if rec else "",
                            "versionType": kind,
                            "year": None,
                            "sourceLabel": "网易云",
                            "playableInOfficialShell": False,
                            "hasFile": False,
                            "fileId": None,
                            "onDeck": None,
                            "availability": "missing_in_catalog",
                            "placeholderPlatform": None,
                            "listenAction": "none",
                        }
                    )
        return {
            "workId": work_id,
            "currentRecordingId": current_id,
            "versions": versions,
        }

    def _version_payload(
        self,
        v: dict[str, Any],
        current_id: str | None,
        playback_layer: str,
        on_deck: str | None,
    ) -> dict[str, Any]:
        availability = v.get("availability") or "playable"
        has_file = bool(v.get("file_id"))
        playable_shell = bool(v.get("can_play_in_official_shell"))
        action = "none"
        if availability == "other_platform_placeholder":
            action = "none"
        elif availability == "missing_in_catalog":
            action = "none"
        elif playback_layer == "file":
            if has_file:
                action = "load_to_deck"
            elif playable_shell:
                action = "preview_leave_deck"
        else:
            if playable_shell:
                action = "switch_in_shell"
            elif has_file:
                action = "load_to_deck"
        return {
            "recordingId": v["recording_id"],
            "title": v["title"],
            "artist": v["artist"],
            "versionType": v["version_type"],
            "year": v.get("year"),
            "sourceLabel": v.get("source_label") or ("网易云" if v.get("official_id") else "文件"),
            "playableInOfficialShell": playable_shell,
            "hasFile": has_file,
            "fileId": v.get("file_id"),
            "onDeck": on_deck,
            "availability": availability,
            "placeholderPlatform": v.get("placeholder_platform"),
            "listenAction": action,
            "current": v["recording_id"] == current_id,
        }

    def recording_public(self, recording_id: str) -> dict[str, Any]:
        rec = self.get_recording(recording_id)
        if rec is None:
            raise KeyError(recording_id)
        return {
            "recordingId": rec["recording_id"],
            "workId": rec["work_id"],
            "title": rec["title"],
            "artist": rec["artist"],
            "versionType": rec["version_type"],
            "year": rec["year"],
            "durationMs": rec["duration_ms"],
            "coverUrl": rec["cover_url"],
            "officialId": rec["official_id"],
            "encryptedId": rec["encrypted_id"],
            "fileId": rec["file_id"],
            "hasFile": bool(rec["file_id"]),
            "canPlayInOfficialShell": bool(rec["can_play_in_official_shell"]),
            "availability": rec["availability"],
            "sourceLabel": rec["source_label"],
        }


def official_id_from(recording_id: str) -> str | None:
    kind, rest = identity.parse_recording_id(recording_id)
    return rest if kind == "netease" else None


def file_id_from(recording_id: str) -> str | None:
    kind, rest = identity.parse_recording_id(recording_id)
    return rest if kind == "file" else None
