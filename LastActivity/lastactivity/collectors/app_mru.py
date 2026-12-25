"""应用最近文件：通用 MRU 扫描器。

不针对某个软件写死键路径，而是在 HKCU\\Software 下按"键名像 MRU"或"值像文件路径"
两种线索走一遍（有键数上限），把各应用自己记的"最近打开过的文件"捞出来：
Office / WPS / MMC / 各种编辑器、播放器、看图工具都适用。
时间取注册表键最后写入，属于近似值。
"""
from __future__ import annotations

import os
import re
import winreg

from ..model import Event
from ..util import enum_subkeys, enum_values, key_last_write, plausibility, utf16z
from .context import Context

NAME = "应用最近文件"

MAX_KEYS = 4000
MAX_VALUES_PER_KEY = 24
MAX_EVENTS = 400

# 这些子树另有专门采集器负责，或者体积巨大且不含文件级 MRU，跳过以免重复和拖慢
SKIP = (
    r"Software\Classes",
    r"Software\Microsoft\Windows\CurrentVersion\Explorer",
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts",
    r"Software\Microsoft\Windows\CurrentVersion\Policies",
    r"Software\Microsoft\Windows\CurrentVersion\AppModel",
    r"Software\Microsoft\Windows\CurrentVersion\CloudStore",
    r"Software\Microsoft\Windows\CurrentVersion\Extensions",
    r"Software\Microsoft\Windows NT",
    r"Software\Microsoft\Office",
    r"Software\Policies",
    r"Software\RegisteredApplications",
    r"Software\Microsoft\Windows\Shell",
    r"Software\DownloadManager",
    r"Software\Netscape",
)

MRU_HINT = ("mru", "recent", "history", "lastopen", "last open", "recentfile", "lastused")
CONFIG_HINTS = ("install", "path", "folder", "dir", "exe", "app", "bin",
                "update", "icon", "viewer", "profile")
BAD_EXT = {"log", "dll", "sys", "tmp", "dat", "cfg", "ini", "json", "xml", "bin",
           "pdb", "lib", "mo", "pak", "exe", "msi", "ico", "cur", "crx", "dmp"}
BAD_PATH_SEG = ("\\windows\\", "\\temp\\", "\\dwnldata\\", "\\windowsapps\\", "\\$recycle.bin\\")

_EXT_RE = re.compile(r"^[A-Za-z0-9]{1,6}$")


def _mru_like(key_name: str) -> bool:
    lower = key_name.lower()
    return any(h in lower for h in MRU_HINT)


def _config_like_value(name: str) -> bool:
    lower = name.lower()
    return any(h in lower for h in CONFIG_HINTS)


def _skip(path: str) -> bool:
    return any(path == p or path.startswith(p + "\\") for p in SKIP)


def _unwrap_prefix(text: str) -> str:
    """值里可能带 Office 那种 “[F...][T...]*C:\\dir\\file.docx” 前缀，取 '*' 之后的真实路径。"""
    if "*" in text:
        head, tail = text.rsplit("*", 1)
        if "[" in head and len(tail.strip()) >= 3:
            return tail
    return text


def _looks_like_file(text: str) -> bool:
    t = text.strip()
    if len(t) < 5 or len(t) > 260:
        return False
    lower = t.lower()
    if ("://" in lower or lower.startswith("http") or lower.startswith("ms-")
            or lower.startswith("shell:") or "{" in t):
        return False
    drive = len(t) > 2 and t[1] == ":" and t[0].isalpha()
    unc = t.startswith("\\\\")
    env = t.startswith("%") and "%" in t[1:]
    if not (drive or unc or env):
        return False
    name = os.path.basename(t.rstrip("\\"))
    if "." not in name or name.startswith("."):
        return False
    ext = name.rsplit(".", 1)[1]
    if not _EXT_RE.match(ext) or ext.lower() in BAD_EXT:
        return False
    return not any(seg in lower for seg in BAD_PATH_SEG)


def _paths_in_value(data, typ: int) -> list[str]:
    out: list[str] = []
    if isinstance(data, str):
        out.append(_unwrap_prefix(data))
    elif isinstance(data, (list, tuple)):
        for item in data:
            if isinstance(item, str):
                out.append(_unwrap_prefix(item))
    elif isinstance(data, bytes):
        text = utf16z(data)
        for line in re.split(r"[\x00\n]", text):
            if line.strip():
                out.append(_unwrap_prefix(line))
    return [s.strip() for s in out if _looks_like_file(s)]


def collect(ctx: Context) -> list[Event]:
    events: list[Event] = []
    seen: set[str] = set()
    budget = [MAX_KEYS]

    def walk(path: str, depth: int) -> None:
        if depth > 5 or budget[0] <= 0 or len(events) >= MAX_EVENTS:
            return
        for sub in enum_subkeys(winreg.HKEY_CURRENT_USER, path):
            if budget[0] <= 0 or len(events) >= MAX_EVENTS:
                return
            child = f"{path}\\{sub}"
            if _skip(child):
                continue
            budget[0] -= 1
            if _mru_like(sub):
                dt = key_last_write(winreg.HKEY_CURRENT_USER, child)
                if dt and plausibility(dt) and ctx.keep(dt):
                    for name, data, typ in enum_values(winreg.HKEY_CURRENT_USER, child)[:MAX_VALUES_PER_KEY]:
                        if name in ("MRUList", "MRUListEx") or _config_like_value(name):
                            continue
                        for file in _paths_in_value(data, typ):
                            key = f"{child.lower()}|{file.lower()}"
                            if key in seen:
                                continue
                            seen.add(key)
                            app = child[len("Software\\"):].split("\\", 1)[0]
                            ext = os.path.splitext(file)[1].lower() or "—"
                            events.append(Event(
                                dt, NAME, "应用最近文件", os.path.basename(file.rstrip("\\")) or file,
                                file, f"应用 MRU 记录 · {child}", approx=True,
                                fields={"应用": app, "文件类型": ext, "MRU 值名": name,
                                        "所在目录": os.path.dirname(file) or "—",
                                        "注册表位置": child}))
                            if len(events) >= MAX_EVENTS:
                                return
            walk(child, depth + 1)

    walk(r"Software", 0)
    return events[: ctx.max_items]
