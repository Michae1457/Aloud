from __future__ import annotations

import json
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any
from urllib.parse import parse_qs, urlparse

from . import db, timeutil
from .catalog import CatalogPort, NullCatalog, official_track_to_recording
from .store import Store


class ListenApp:
    def __init__(self, db_path: Path, catalog: CatalogPort | None = None):
        self.db_path = Path(db_path)
        self.catalog = catalog or NullCatalog()

    def store(self) -> Store:
        return Store(db.connect(self.db_path))

    def handle(self, method: str, path: str, query: dict[str, list[str]], body: Any) -> tuple[int, dict[str, Any]]:
        try:
            return self._handle(method, path, query, body)
        except KeyError as exc:
            return HTTPStatus.NOT_FOUND, {"ok": False, "code": "NOT_FOUND", "error": str(exc)}
        except ValueError as exc:
            return HTTPStatus.BAD_REQUEST, {"ok": False, "code": "INVALID_ARGUMENT", "error": str(exc)}
        except Exception as exc:  # noqa: BLE001 — API boundary, keep player scrobble from exploding
            return HTTPStatus.INTERNAL_SERVER_ERROR, {"ok": False, "code": "INTERNAL", "error": str(exc)}

    def _q(self, query: dict[str, list[str]], name: str) -> str | None:
        values = query.get(name)
        return values[0] if values else None

    def _handle(self, method: str, path: str, query: dict[str, list[str]], body: Any) -> tuple[int, dict[str, Any]]:
        store = self.store()
        try:
            if method == "POST" and path == "/v1/listen/events/scrobble":
                events = body if isinstance(body, list) else [body]
                results = [store.scrobble(item or {}) for item in events]
                return HTTPStatus.OK, {"ok": True, "results": results}

            if method == "POST" and path == "/v1/listen/official-import":
                events = body if isinstance(body, list) else body.get("events", [body])
                for item in events:
                    store.import_official_event(item)
                return HTTPStatus.OK, {"ok": True}

            if method == "GET" and path == "/v1/listen/stats":
                return HTTPStatus.OK, {
                    "ok": True,
                    **store.stats(work_id=self._q(query, "workId"), file_id=self._q(query, "fileId")),
                }

            if method == "GET" and path == "/v1/listen/time-machine/years":
                return HTTPStatus.OK, {"ok": True, **store.years()}

            if method == "GET" and path == "/v1/listen/time-machine/months":
                year = int(self._q(query, "year") or "")
                return HTTPStatus.OK, {"ok": True, **store.months(year)}

            if method == "GET" and path == "/v1/listen/time-machine/days":
                year = int(self._q(query, "year") or "")
                month = int(self._q(query, "month") or "")
                return HTTPStatus.OK, {"ok": True, **store.month_days(year, month)}

            if method == "GET" and path.startswith("/v1/listen/time-machine/days/"):
                rest = path[len("/v1/listen/time-machine/days/") :]
                if rest.endswith("/play-taste"):
                    day = timeutil.parse_date(rest[: -len("/play-taste")])
                    if method != "GET":
                        pass
                else:
                    day = timeutil.parse_date(rest)
                    return HTTPStatus.OK, {"ok": True, **store.day_detail(day)}

            if method == "POST" and path.startswith("/v1/listen/time-machine/days/") and path.endswith("/play-taste"):
                day = timeutil.parse_date(path.split("/")[-2])
                result = store.play_taste(day)
                status = HTTPStatus.OK if result.get("ok") else HTTPStatus.CONFLICT
                return status, result

            if method == "GET" and path.startswith("/v1/listen/time-machine/works/") and path.endswith("/relationship"):
                work_id = path[len("/v1/listen/time-machine/works/") : -len("/relationship")]
                as_of = self._q(query, "asOf")
                return HTTPStatus.OK, {
                    "ok": True,
                    **store.relationship(work_id, timeutil.parse_date(as_of) if as_of else None),
                }

            if method == "GET" and path == "/v1/listen/parallel-lives":
                recording_id = self._q(query, "recordingId")
                work_id = self._q(query, "workId")
                catalog_tracks = None
                rec = store.get_recording(recording_id) if recording_id else None
                if rec is None and work_id:
                    versions = store.recordings_for_work(work_id)
                    rec = versions[0] if versions else None
                if rec:
                    found = self.catalog.search_versions(rec["title"], rec["artist"])
                    if found is not None:
                        catalog_tracks = [official_track_to_recording(t, rec["work_id"]) for t in found]
                payload = store.parallel_lives(
                    recording_id=recording_id,
                    work_id=work_id,
                    playback_layer=self._q(query, "layer") or "official",
                    deck_a=self._q(query, "deckA"),
                    deck_b=self._q(query, "deckB"),
                    catalog_tracks=catalog_tracks,
                )
                return HTTPStatus.OK, {"ok": True, **payload}

            if method == "GET" and path.startswith("/v1/listen/recordings/"):
                parts = path[len("/v1/listen/recordings/") :].split("/")
                if len(parts) == 1:
                    return HTTPStatus.OK, {"ok": True, **store.recording_public(parts[0])}

            if method == "POST" and path.startswith("/v1/listen/recordings/") and path.endswith("/link-file"):
                recording_id = path[len("/v1/listen/recordings/") : -len("/link-file")]
                file_id = (body or {}).get("fileId") or (body or {}).get("file_id")
                if not file_id:
                    raise ValueError("fileId is required")
                rec = store.link_file(recording_id, file_id)
                return HTTPStatus.OK, {"ok": True, **store.recording_public(rec["recording_id"])}

            return HTTPStatus.NOT_FOUND, {"ok": False, "code": "NOT_FOUND", "error": "unknown route"}
        finally:
            store.conn.close()


def make_handler(app: ListenApp):
    class Handler(BaseHTTPRequestHandler):
        def _read_body(self) -> Any:
            length = int(self.headers.get("Content-Length") or 0)
            if not length:
                return None
            raw = self.rfile.read(length)
            if not raw:
                return None
            return json.loads(raw.decode("utf-8"))

        def _send(self, status: int, payload: dict[str, Any]) -> None:
            data = json.dumps(payload, ensure_ascii=False).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(data)))
            self.send_header("Access-Control-Allow-Origin", "*")
            self.end_headers()
            self.wfile.write(data)

        def do_OPTIONS(self):  # noqa: N802
            self.send_response(204)
            self.send_header("Access-Control-Allow-Origin", "*")
            self.send_header("Access-Control-Allow-Methods", "GET,POST,OPTIONS")
            self.send_header("Access-Control-Allow-Headers", "Content-Type")
            self.end_headers()

        def do_GET(self):  # noqa: N802
            self._dispatch("GET")

        def do_POST(self):  # noqa: N802
            self._dispatch("POST")

        def _dispatch(self, method: str) -> None:
            parsed = urlparse(self.path)
            query = parse_qs(parsed.query)
            try:
                body = self._read_body() if method == "POST" else None
            except json.JSONDecodeError:
                self._send(HTTPStatus.BAD_REQUEST, {"ok": False, "code": "INVALID_ARGUMENT", "error": "invalid json"})
                return
            status, payload = app.handle(method, parsed.path, query, body)
            self._send(status, payload)

        def log_message(self, format: str, *args: Any) -> None:  # noqa: A003
            return

    return Handler


def serve(db_path: Path, host: str = "127.0.0.1", port: int = 8787, catalog: CatalogPort | None = None):
    server = ThreadingHTTPServer((host, port), make_handler(ListenApp(db_path, catalog)))
    return server
