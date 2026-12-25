"""Windows 时间线（ActivitiesCache.db）：跨应用的活动流水。

不同 Windows 版本里 AppId / Payload 的类型并不一致（一个可能是整数 + JSON 文本，
另一个可能是 JSON 文本 + base64 二进制），这里两种都兼容。
"""
from __future__ import annotations

import base64
import glob
import json
import os
import re
import shutil
import sqlite3
import tempfile

from ..constants import ACTIVITY_TYPES
from ..model import Event
from ..util import unix_to_dt
from .context import Context

NAME = "时间线"
ROOT = os.path.join(os.environ.get("LOCALAPPDATA", ""), "ConnectedDevicesPlatform")
_APP_RE = re.compile(r"[A-Za-z0-9_.\-!]{4,60}")


def _dbs() -> list[str]:
    return glob.glob(os.path.join(ROOT, "*", "ActivitiesCache.db"))


def _from_json(text: str) -> str:
    try:
        data = json.loads(text)
    except (TypeError, ValueError):
        return ""
    if isinstance(data, list):
        for item in data:
            if isinstance(item, dict) and item.get("application"):
                return str(item["application"])
    if isinstance(data, dict):
        for key in ("appDisplayName", "application", "displayText"):
            if data.get(key):
                return str(data[key])
    return ""


def _from_blob(blob: bytes) -> str:
    """base64 负载里夹着 UTF-16 的应用名，挑最像包名的一段。"""
    best = ""
    for chunk in (blob.decode("utf-16-le", "ignore"), blob.decode("ascii", "ignore")):
        for token in _APP_RE.findall(chunk):
            if "." in token and len(token) > len(best) and not token.lower().endswith(".exe"):
                best = token
    return best


def _app_name(app_id, payload) -> str:
    for value in (app_id, payload):
        if isinstance(value, str) and value.strip().startswith("["):
            name = _from_json(value)
            if name:
                return name
    if isinstance(payload, (bytes, bytearray)):
        name = _from_blob(bytes(payload))
        if name:
            return name
    if isinstance(app_id, str) and not app_id.isdigit():
        return app_id[:60]
    return ""


def _to_dt(value):
    if isinstance(value, (int, float)):
        sec = value / 1000 if value > 10 ** 11 else value
        return unix_to_dt(sec)
    if isinstance(value, str) and value.isdigit():
        return unix_to_dt(int(value))
    return None


def collect(ctx: Context) -> list[Event]:
    events: list[Event] = []
    for db in _dbs():
        tmp = os.path.join(tempfile.gettempdir(),
                           f"la_timeline_{os.getpid()}_{abs(hash(db)) % 9999}.db")
        try:
            shutil.copy2(db, tmp)
        except OSError:
            continue
        try:
            con = sqlite3.connect(f"file:{tmp}?mode=ro", uri=True)
            con.row_factory = sqlite3.Row
            rows = con.execute(
                "SELECT StartTime, EndTime, ActivityType, AppId, Payload FROM Activity "
                "ORDER BY StartTime DESC LIMIT ?", (ctx.max_items,)
            ).fetchall()
            con.close()
        except sqlite3.Error:
            rows = []
        finally:
            try:
                os.remove(tmp)
            except OSError:
                pass

        for row in rows:
            dt = _to_dt(row["StartTime"])
            if dt is None or not ctx.keep(dt):
                continue
            app = _app_name(row["AppId"], row["Payload"])
            if app in ("microsoft.default.default", "Microsoft.Default.Default"):
                app = "系统默认（无应用标识）"
            atype = row["ActivityType"] or 0
            kind = ACTIVITY_TYPES.get(atype, f"活动类型 {atype}")
            subject = app.rsplit(".", 2)[-2] if app.count(".") >= 3 else app
            detail = f"应用标识 {app or '未知'} · ActivityType={atype}"
            fields = {"应用标识": app or "未知", "活动类型": str(atype)}
            if row["EndTime"]:
                end = _to_dt(row["EndTime"])
                if end:
                    detail += f" · 结束 {end:%H:%M:%S}"
                    fields["结束时间"] = f"{end:%Y-%m-%d %H:%M:%S}"
                    if dt:
                        fields["持续时长"] = f"{int((end - dt).total_seconds() // 60)} 分钟"
            fields["数据库"] = os.path.basename(db)
            events.append(Event(dt, NAME, kind, subject or "未知应用", "", detail, fields=fields))
    return events[: ctx.max_items]
