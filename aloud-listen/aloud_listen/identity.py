from __future__ import annotations

import hashlib
import re
import unicodedata

_PUNCT = re.compile(r"[\s\u3000\-—_./\\'\"“”‘’()（）\[\]【】{}<>《》,，.。!！?？:：;；·•~～]+")


def normalize_text(value: str) -> str:
    text = unicodedata.normalize("NFKC", value or "").strip().lower()
    text = _PUNCT.sub(" ", text)
    return " ".join(text.split())


def work_id_for(title: str, artist: str) -> str:
    key = f"{normalize_text(title)}\0{normalize_text(artist)}"
    digest = hashlib.sha1(key.encode("utf-8")).hexdigest()[:16]
    return f"w_{digest}"


def netease_recording_id(original_id: str) -> str:
    return f"netease:{original_id.strip()}"


def file_recording_id(file_id: str) -> str:
    return f"file:{file_id.strip()}"


def placeholder_recording_id(platform: str, key: str) -> str:
    return f"placeholder:{platform}:{key}"


def parse_recording_id(recording_id: str) -> tuple[str, str]:
    if recording_id.startswith("netease:"):
        return "netease", recording_id.split(":", 1)[1]
    if recording_id.startswith("file:"):
        return "file", recording_id.split(":", 1)[1]
    if recording_id.startswith("placeholder:"):
        return "placeholder", recording_id.split(":", 1)[1]
    return "unknown", recording_id


VERSION_PATTERNS = (
    ("live", re.compile(r"\b(live|session)\b|现场|演唱会|音乐会", re.I)),
    ("remix", re.compile(r"\bremix\b|混音", re.I)),
    ("cover", re.compile(r"\bcover\b|翻唱", re.I)),
)


def classify_version(*parts: str | None) -> str:
    blob = " ".join(p for p in parts if p)
    for kind, pattern in VERSION_PATTERNS:
        if pattern.search(blob):
            return kind
    return "studio" if blob else "unknown"
