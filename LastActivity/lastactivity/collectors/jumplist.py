"""跳转列表（Jump List）：任务栏右键菜单里的“最近/常用”项目。

AutomaticDestinations 是复合文档，内含 DestList 与若干 LNK 流；
CustomDestinations 是若干 LNK 顺序拼接。这里两条路径都解析。
"""
from __future__ import annotations

import glob
import os
import struct

from .. import lnk
from ..cfb import CompoundFile
from ..constants import resolve_known_folder, shell_name
from ..model import Event
from ..util import filetime_to_dt, plausibility
from .context import Context

NAME = "跳转列表"
RECENT_DIR = os.path.join(os.environ.get("APPDATA", ""), r"Microsoft\Windows\Recent")
AUTO_DIR = os.path.join(RECENT_DIR, "AutomaticDestinations")
CUSTOM_DIR = os.path.join(RECENT_DIR, "CustomDestinations")


def _friendly_path(raw: str) -> str:
    """把 knownfolder:{GUID} / ::{GUID} 转成真实路径或中文名称。"""
    text = raw.strip()
    low = text.lower()
    if low.startswith("knownfolder:"):
        guid = text.split(":", 1)[1]
        return resolve_known_folder(guid) or text
    if text.startswith("::{"):
        guid = text[3:].strip("{}")
        return shell_name(guid) or text
    return text


def _plausible(text: str) -> bool:
    """过滤解析错位产生的乱码（正常路径一定带分隔符或是 ::{GUID} 形式）。"""
    if not text:
        return False
    if "\\" in text or ":" in text:
        return True
    if any("\u4e00" <= ch <= "\u9fff" for ch in text) and len(text) >= 8:
        return False
    return True


def _destlist_entries(buf: bytes) -> list[tuple[object, str]]:
    """启发式扫描 DestList：定位“长度前缀 + UTF-16 路径”，并回看最近的有效 FILETIME。"""
    out: list[tuple[object, str]] = []
    i = 0
    limit = len(buf) - 12
    while i < limit:
        n = struct.unpack_from("<H", buf, i)[0]
        if 3 <= n <= 300 and i + 2 + n * 2 <= len(buf):
            try:
                text = buf[i + 2:i + 2 + n * 2].decode("utf-16-le")
            except UnicodeDecodeError:
                text = ""
            if text and all(ord(c) >= 32 for c in text) and text.strip() and (
                    "\\" in text or ":" in text or text.lower().startswith("::{")):
                dt = None
                for back in range(8, 48, 2):
                    off = i - back
                    if off < 0:
                        break
                    cand = filetime_to_dt(struct.unpack_from("<Q", buf, off)[0])
                    if plausibility(cand):
                        dt = cand
                        break
                out.append((dt, text))
                i += 2 + n * 2
                continue
        i += 1
    return out


def _mt(path: str):
    try:
        return filetime_to_dt(int(os.path.getmtime(path) * 10_000_000 + 116444736000000000))
    except OSError:
        return None


def _auto_files(ctx: Context) -> list[Event]:
    events: list[Event] = []
    for path in glob.glob(os.path.join(AUTO_DIR, "*")):
        app = os.path.basename(path).split(".")[0]
        mtime = _mt(path)
        try:
            with open(path, "rb") as fh:
                streams = CompoundFile(fh.read()).streams()
        except (OSError, ValueError, struct.error):
            continue
        seen: dict[str, Event] = {}
        for sname, data in streams.items():
            base = sname.split("/")[-1]
            if base.startswith("DestList") or not data[:4] == lnk.LNK_MAGIC[:4]:
                continue
            info = lnk.parse(data)
            if not info:
                continue
            target = info.target or info.description
            if not target or not _plausible(target):
                continue
            dt = mtime if ctx.keep(mtime) else None
            key = os.path.normcase(target)
            seen[key] = Event(dt, NAME, "跳转列表项目",
                              os.path.basename(target.rstrip("\\")) or target, target,
                              f"应用 {app}", approx=True,
                              precision_note="近似（跳转列表容器最后写入）",
                              fields={"所属应用": app, "来源文件": os.path.basename(path),
                                      "记录方式": "AutomaticDestinations"})
        # DestList 里的时间更接近真实“最近访问”，用于校正同名条目
        destlist = streams.get("DestList") or streams.get("1/DestList") or b""
        for dt, raw in _destlist_entries(destlist):
            resolved = _friendly_path(raw)
            key = os.path.normcase(resolved)
            if key in seen:
                if dt:
                    seen[key].time = dt
                    seen[key].approx = False
                    seen[key].precision_note = ""
                    seen[key].fields["记录方式"] = "DestList 条目"
                continue
            if not ctx.keep(dt):
                continue
            seen[key] = Event(dt, NAME, "跳转列表项目",
                              os.path.basename(resolved.rstrip("\\")) or resolved, resolved,
                              f"应用 {app} · DestList",
                              fields={"所属应用": app, "来源文件": os.path.basename(path),
                                      "记录方式": "DestList 条目"})
        events.extend(seen.values())
    return events


def _custom_files(ctx: Context) -> list[Event]:
    events: list[Event] = []
    seen: set[tuple[str, str]] = set()
    for path in glob.glob(os.path.join(CUSTOM_DIR, "*")):
        app = os.path.basename(path).split(".")[0]
        mtime = _mt(path)
        if not ctx.keep(mtime):
            continue
        try:
            with open(path, "rb") as fh:
                blob = fh.read()
        except OSError:
            continue
        for chunk in lnk.scan_lnks(blob)[:60]:
            info = lnk.parse(chunk)
            if not info or not (info.target or info.description):
                continue
            target = info.target or info.description
            if not target or not _plausible(target):
                continue
            args = (info.args or "").strip()
            key = (os.path.normcase(target), args)
            if key in seen:
                continue
            seen.add(key)
            name = os.path.basename(target.rstrip("\\")) or target
            if args:
                name = f"{name} {args[:40]}"
            detail = f"应用 {app}"
            if args and len(args) > 40:
                detail += " · 参数 " + args[:90]
            fields = {"所属应用": app, "来源文件": os.path.basename(path),
                      "记录方式": "CustomDestinations"}
            if args:
                fields["命令行参数"] = args[:200]
            events.append(Event(mtime, NAME, "跳转列表项目", name, target, detail,
                                approx=True, precision_note="近似（跳转列表容器最后写入）",
                                fields=fields))
    return events


def collect(ctx: Context) -> list[Event]:
    events = _auto_files(ctx) + _custom_files(ctx)
    return events[: ctx.max_items]
