from __future__ import annotations

import json
import sys
import tempfile
import unittest
from datetime import datetime, timedelta
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

from aloud_listen import db, identity, timeutil
from aloud_listen.api import ListenApp
from aloud_listen.store import Store


def iso(dt: datetime) -> str:
    return timeutil.to_iso(dt)


class ListenTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.path = Path(self.tmp.name) / "listen.db"
        self.store = Store(db.connect(self.path))
        self.app = ListenApp(self.path)
        self.t0 = datetime(2026, 11, 18, 10, 0, tzinfo=timeutil.SHANGHAI)

    def tearDown(self):
        self.store.conn.close()
        self.tmp.cleanup()

    def scrobble(self, **kwargs):
        started = kwargs.get("startedAt", iso(self.t0))
        payload = {
            "title": "北窗",
            "artist": "陈予",
            "officialId": "1001",
            "encryptedId": "enc1001",
            "playSessionId": kwargs.get("playSessionId", "s1"),
            "engine": "official_shell",
            "startedAt": started,
            "heardMs": 40_000,
            "durationMs": 240_000,
        }
        payload.update(kwargs)
        return self.store.scrobble(payload)

    def call(self, method, path, query=None, body=None):
        return self.app.handle(method, path, query or {}, body)

    def test_threshold_requires_30s_or_half(self):
        short = self.scrobble(playSessionId="short", heardMs=20_000, durationMs=240_000, endedAt=iso(self.t0 + timedelta(seconds=20)))
        self.assertFalse(short["qualified"])
        half = self.scrobble(playSessionId="half", officialId="1002", recordingId="netease:1002", heardMs=80_000, durationMs=150_000)
        self.assertTrue(half["qualified"])
        long = self.scrobble(playSessionId="long", officialId="1003", recordingId="netease:1003", heardMs=30_000, durationMs=400_000)
        self.assertTrue(long["qualified"])

    def test_empty_days_and_source_split(self):
        self.scrobble()
        self.scrobble(playSessionId="s2", heardMs=35_000)
        self.store.scrobble(
            {
                "title": "旧自行车",
                "artist": "河岸",
                "fileId": "f-bike",
                "engine": "file_engine",
                "playSessionId": "file1",
                "startedAt": iso(self.t0 + timedelta(hours=1)),
                "heardMs": 40_000,
                "durationMs": 200_000,
            }
        )
        month = self.store.month_days(2026, 11)
        days = {d["date"]: d for d in month["days"]}
        self.assertTrue(days["2026-11-01"]["empty"])
        self.assertFalse(days["2026-11-18"]["empty"])
        self.assertEqual(len(days), 30)
        detail = self.store.day_detail(timeutil.parse_date("2026-11-18"))
        sources = {(i["title"], i["source"], i["listenCount"]) for i in detail["top"]}
        self.assertIn(("北窗", "official", 0) if False else ("北窗", "local", 2), sources)
        self.assertIn(("旧自行车", "local", 1), sources)
        self.assertTrue(all(i["source"] in ("official", "local") for i in detail["top"]))

    def test_official_and_local_not_merged(self):
        self.scrobble()
        self.store.import_official_event(
            {
                "title": "北窗",
                "artist": "陈予",
                "officialId": "1001",
                "startedAt": iso(self.t0 + timedelta(hours=2)),
                "heardMs": 40_000,
            }
        )
        detail = self.store.day_detail(timeutil.parse_date("2026-11-18"))
        pair = {(i["source"], i["listenCount"]) for i in detail["top"] if i["title"] == "北窗"}
        self.assertEqual(pair, {("local", 1), ("official", 1)})

    def test_play_taste_skips_file_only(self):
        self.store.scrobble(
            {
                "title": "旧自行车",
                "artist": "河岸",
                "fileId": "f-bike",
                "engine": "file_engine",
                "playSessionId": "file1",
                "startedAt": iso(self.t0),
                "heardMs": 40_000,
                "durationMs": 200_000,
            }
        )
        result = self.store.play_taste(timeutil.parse_date("2026-11-18"))
        self.assertFalse(result["ok"])
        self.assertEqual(result["code"], "NO_OFFICIAL_PLAYABLE")
        self.scrobble(playSessionId="off1")
        result = self.store.play_taste(timeutil.parse_date("2026-11-18"))
        self.assertTrue(result["ok"])
        self.assertEqual(result["queue"][0]["originalId"], "1001")
        self.assertEqual(result["queue"][0]["encryptedId"], "enc1001")

    def test_relationship_phases(self):
        work = None
        start = datetime(2025, 1, 6, 12, 0, tzinfo=timeutil.SHANGHAI)  # Monday
        # 2 busy weeks
        for week in range(2):
            for day in range(3):
                when = start + timedelta(weeks=week, days=day)
                out = self.scrobble(playSessionId=f"r{week}{day}", startedAt=iso(when), heardMs=40_000)
                work = out["workId"]
        # 8 quiet weeks, then a return
        quiet_start = start + timedelta(weeks=2)
        ret = quiet_start + timedelta(weeks=8)
        self.scrobble(playSessionId="back", startedAt=iso(ret), heardMs=40_000)
        rel = self.store.relationship(work, as_of=ret.date())
        self.assertEqual(rel["phases"]["startedRepeating"], "2025-01-06")
        self.assertEqual(rel["phases"]["cooledOff"], "2025-01-20")
        self.assertEqual(rel["phases"]["returned"], "2025-03-17")

    def test_stats_by_work_and_file(self):
        out = self.scrobble()
        self.store.link_file(out["recordingId"], "f-window")
        stats = self.store.stats(work_id=out["workId"])
        self.assertEqual(stats["listenCount"], 1)
        self.assertIsNotNone(stats["lastHeardAt"])
        by_file = self.store.stats(file_id="f-window")
        self.assertEqual(by_file["listenCount"], 1)
        missing = self.store.stats(file_id="nope")
        self.assertEqual(missing["listenCount"], 0)

    def test_parallel_lives_actions(self):
        out = self.scrobble()
        self.store.link_file(out["recordingId"], "f-window")
        # A live official version appears in the ledger
        self.store.scrobble(
            {
                "title": "北窗（Live at 南岸）",
                "artist": "陈予",
                "officialId": "2002",
                "playSessionId": "live",
                "engine": "official_shell",
                "startedAt": iso(self.t0),
                "heardMs": 40_000,
                "durationMs": 240_000,
                "workId": out["workId"],
            }
        )
        listing = self.store.parallel_lives(recording_id=out["recordingId"], playback_layer="official")
        actions = {v["title"]: v["listenAction"] for v in listing["versions"]}
        self.assertEqual(actions["北窗"], "switch_in_shell")
        self.assertEqual(actions["北窗（Live at 南岸）"], "switch_in_shell")
        deck = self.store.parallel_lives(
            recording_id=out["recordingId"],
            playback_layer="file",
            deck_a="f-window",
        )
        studio = next(v for v in deck["versions"] if v["title"] == "北窗")
        live = next(v for v in deck["versions"] if "Live" in v["title"])
        self.assertEqual(studio["listenAction"], "load_to_deck")
        self.assertEqual(studio["onDeck"], "A")
        self.assertEqual(live["listenAction"], "preview_leave_deck")

    def test_http_routes(self):
        self.scrobble()
        status, years = self.call("GET", "/v1/listen/time-machine/years")
        self.assertEqual(status, 200)
        self.assertEqual(years["years"], [2026])
        self.assertEqual(years["recordingStartedOn"], "2026-11-18")
        status, days = self.call("GET", "/v1/listen/time-machine/days", {"year": ["2026"], "month": ["11"]})
        self.assertEqual(status, 200)
        empty = next(d for d in days["days"] if d["date"] == "2026-11-01")
        self.assertTrue(empty["empty"])
        status, taste = self.call("POST", "/v1/listen/time-machine/days/2026-11-18/play-taste")
        self.assertEqual(status, 200)
        self.assertTrue(taste["ok"])
        status, stats = self.call("GET", "/v1/listen/stats", {"workId": [years and self.store.years() or ""]})
        # use real work id
        work_id = self.store.day_detail(timeutil.parse_date("2026-11-18"))["top"][0]["workId"]
        status, stats = self.call("GET", "/v1/listen/stats", {"workId": [work_id]})
        self.assertEqual(stats["listenCount"], 1)
        status, body = self.call("GET", "/v1/listen/parallel-lives", {"recordingId": ["netease:1001"]})
        self.assertEqual(status, 200)
        self.assertEqual(body["currentRecordingId"], "netease:1001")
        status, rec = self.call("POST", "/v1/listen/recordings/netease:1001/link-file", body={"fileId": "f1"})
        self.assertEqual(status, 200)
        self.assertEqual(rec["fileId"], "f1")

    def test_work_id_stable(self):
        self.assertEqual(identity.work_id_for("北窗", "陈予"), identity.work_id_for(" 北窗 ", "陈予"))

    def test_classify_version(self):
        self.assertEqual(identity.classify_version("北窗（Live at 南岸）"), "live")
        self.assertEqual(identity.classify_version("北窗 · Midnight Remix"), "remix")
        self.assertEqual(identity.classify_version("北窗（翻唱）"), "cover")
        self.assertEqual(identity.classify_version("北窗"), "studio")


if __name__ == "__main__":
    unittest.main()
