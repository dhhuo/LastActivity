"""下载目录：不是浏览器下载也会落在这里（微信/QQ/网盘客户端、脚本、安装包）。"""
from __future__ import annotations

import os

from ..model import GROUP_USER, Event
from ..util import filetime_to_dt
from .context import Context

NAME = "下载目录"
GROUP = GROUP_USER
CAP = 200


def _mtime(path: str):
    try:
        return filetime_to_dt(int(os.path.getmtime(path) * 10_000_000 + 116444736000000000))
    except OSError:
        return None


def collect(ctx: Context) -> list[Event]:
    base = os.path.join(os.path.expanduser("~"), "Downloads")
    if not os.path.isdir(base):
        return []
    found: list[tuple[float, str, int]] = []
    for root, _dirs, files in os.walk(base):
        depth = root[len(base):].count(os.sep)
        if depth > 2:
            continue
        for name in files:
            path = os.path.join(root, name)
            try:
                stat = os.stat(path)
            except OSError:
                continue
            found.append((stat.st_mtime, path, stat.st_size))
    found.sort(reverse=True)

    events: list[Event] = []
    for mtime, path, size in found[:CAP]:
        dt = filetime_to_dt(int(mtime * 10_000_000 + 116444736000000000))
        if not ctx.keep(dt):
            continue
        ext = os.path.splitext(path)[1].lower() or "无扩展名"
        fields = {
            "文件类型": ext,
            "大小": f"{size / 1024 / 1024:.1f} MB" if size >= 1024 * 1024 else f"{size / 1024:.0f} KB",
            "所在子目录": os.path.relpath(os.path.dirname(path), base) or "根目录",
        }
        events.append(Event(dt, NAME, "下载目录文件", os.path.basename(path), path,
                            f"{ext} · {fields['大小']}", fields=fields))
    return events
