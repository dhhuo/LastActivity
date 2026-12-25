"""回收站：被删除的文件（$I 记录里有原始路径、大小与删除时间，时间精确到秒）。"""
from __future__ import annotations

import glob
import os
import string
import struct

from ..model import GROUP_USER, Event
from ..util import filetime_to_dt, plausibility, clean
from .context import Context

NAME = "回收站"
GROUP = GROUP_USER


def _parse_i(path: str) -> tuple[int, object, str] | None:
    """解析 $I 文件：版本、文件大小、删除时间、原始路径。"""
    try:
        with open(path, "rb") as fh:
            data = fh.read(4096)
    except OSError:
        return None
    if len(data) < 24:
        return None
    version = struct.unpack_from("<Q", data, 0)[0]
    size = struct.unpack_from("<Q", data, 8)[0]
    dt = filetime_to_dt(struct.unpack_from("<Q", data, 16)[0])
    name = ""
    if version == 2 and len(data) >= 28:
        chars = struct.unpack_from("<I", data, 24)[0]
        if 0 < chars <= 2000 and 28 + chars * 2 <= len(data):
            name = data[28:28 + chars * 2].decode("utf-16-le", "replace").split("\x00")[0]
    if not name and len(data) >= 24 + 520:
        name = data[24:24 + 520].decode("utf-16-le", "replace").split("\x00")[0]
    return size, dt, clean(name)


def collect(ctx: Context) -> list[Event]:
    # 先按 $I 文件的修改时间挑最近的若干条再解析，避免几千个待删文件拖慢扫描
    candidates: list[tuple[float, str]] = []
    for letter in string.ascii_uppercase:
        root = f"{letter}:\\$Recycle.Bin"
        if not os.path.isdir(root):
            continue
        for path in glob.glob(os.path.join(root, "*", "$I*")):
            try:
                candidates.append((os.path.getmtime(path), path))
            except OSError:
                continue
    candidates.sort(reverse=True)

    events: list[Event] = []
    for _mtime, path in candidates[:400]:
        parsed = _parse_i(path)
        if not parsed:
            continue
        size, dt, original = parsed
        if not original or not plausibility(dt) or not ctx.keep(dt):
            continue
        drive = os.path.splitdrive(original)[0] or path[:2]
        fields = {
            "原始位置": original,
            "文件大小": f"{size / 1024 / 1024:.2f} MB" if size >= 1024 * 1024 else f"{size / 1024:.0f} KB",
            "所在磁盘": drive,
            "记录文件": os.path.basename(path),
        }
        events.append(Event(dt, NAME, "文件被删除", os.path.basename(original.rstrip("\\")),
                            original, f"删除到回收站 · {fields['文件大小']}", fields=fields))
    events.sort(key=lambda e: e.time, reverse=True)
    return events[:300]
