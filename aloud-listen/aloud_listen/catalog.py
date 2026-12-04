"""Optional official catalog port. First version never calls unofficial APIs.

Hayden's /v1/catalog/search and /v1/catalog/tracks can be wired here later.
Without a catalog, Parallel Lives still lists recordings already in the local ledger.
"""

from __future__ import annotations

from typing import Any, Protocol

from . import identity


class CatalogPort(Protocol):
    def search_versions(self, title: str, artist: str) -> list[dict[str, Any]] | None:
        """Return official tracks for a work, or None if the catalog was not queried."""
        ...


class NullCatalog:
    def search_versions(self, title: str, artist: str) -> list[dict[str, Any]] | None:
        return None


def official_track_to_recording(track: dict[str, Any], work_id: str | None = None) -> dict[str, Any]:
    title = track.get("title") or track.get("name") or ""
    artist = track.get("artist") or ""
    official_id = str(track.get("officialId") or track.get("originalId") or track.get("id"))
    visible = track.get("visible", True)
    work_id = work_id or identity.work_id_for(title, artist)
    return {
        "recording_id": identity.netease_recording_id(official_id),
        "work_id": work_id,
        "title": title,
        "artist": artist,
        "version_type": track.get("versionType")
        or identity.classify_version(title, track.get("alias"), track.get("album")),
        "year": track.get("year"),
        "duration_ms": track.get("durationMs") or track.get("duration_ms"),
        "cover_url": track.get("coverUrl"),
        "official_id": official_id,
        "encrypted_id": track.get("encryptedId"),
        "file_id": None,
        "can_play_in_official_shell": bool(visible),
        "availability": "playable" if visible else "missing_in_catalog",
        "placeholder_platform": None,
        "source_label": "网易云",
    }
