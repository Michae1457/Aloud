from __future__ import annotations

from datetime import date, datetime, time, timedelta
from zoneinfo import ZoneInfo

SHANGHAI = ZoneInfo("Asia/Shanghai")


def now() -> datetime:
    return datetime.now(SHANGHAI)


def as_shanghai(dt: datetime) -> datetime:
    if dt.tzinfo is None:
        return dt.replace(tzinfo=SHANGHAI)
    return dt.astimezone(SHANGHAI)


def parse_iso(value: str) -> datetime:
    text = value.strip()
    if text.endswith("Z"):
        text = text[:-1] + "+00:00"
    dt = datetime.fromisoformat(text)
    return as_shanghai(dt)


def to_iso(dt: datetime) -> str:
    return as_shanghai(dt).isoformat()


def calendar_date(dt: datetime) -> date:
    return as_shanghai(dt).date()


def parse_date(value: str) -> date:
    return date.fromisoformat(value)


def week_start(d: date) -> date:
    return d - timedelta(days=d.weekday())


def day_bounds(d: date) -> tuple[datetime, datetime]:
    start = datetime.combine(d, time.min, tzinfo=SHANGHAI)
    end = start + timedelta(days=1)
    return start, end


def iter_month_days(year: int, month: int) -> list[date]:
    first = date(year, month, 1)
    days = []
    cursor = first
    while cursor.month == month:
        days.append(cursor)
        cursor += timedelta(days=1)
    return days


WEEKDAYS_ZH = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"]


def weekday_zh(d: date) -> str:
    return WEEKDAYS_ZH[d.weekday()]
