"""最近使用的文档/文件夹：Recent 快捷方式、RecentDocs 注册表、Office 最近文件。"""
from __future__ import annotations

import glob
import os
import struct
import winreg

from .. import lnk
from ..model import Event
from ..util import enum_subkeys, enum_values, filetime_to_dt, key_last_write, plausibility, utf16z
from .context import Context

NAME = "最近文档"
RECENT_DIR = os.path.join(os.environ.get("APPDATA", ""), r"Microsoft\Windows\Recent")
RECENTDOCS = r"Software\Microsoft\Windows\CurrentVersion\Explorer\RecentDocs"


def _from_lnk(ctx: Context) -> list[Event]:
    events: list[Event] = []
    for path in glob.glob(os.path.join(RECENT_DIR, "**", "*.lnk"), recursive=True):
        try:
            mtime = filetime_to_dt(int(os.path.getmtime(path) * 10_000_000 + 116444736000000000))
        except OSError:
            continue
        if not ctx.keep(mtime):
            continue
        try:
            with open(path, "rb") as fh:
                info = lnk.parse(fh.read())
        except OSError:
            continue
        if not info:
            continue
        target = info.target or info.description
        name = os.path.basename(target.rstrip("\\")) or os.path.basename(path)
        detail = f"快捷方式 {os.path.basename(path)}"
        fields = {"快捷方式文件": path}
        if info.target_written:
            detail += f" · 目标修改于 {info.target_written:%Y-%m-%d %H:%M}"
            fields["目标修改时间"] = f"{info.target_written:%Y-%m-%d %H:%M:%S}"
        if target and "." in os.path.basename(target):
            fields["文件类型"] = os.path.splitext(target)[1].lower()
        events.append(Event(mtime, NAME, "文档/文件夹访问", name, target, detail, fields=fields))
    return events


def _from_recentdocs(ctx: Context) -> list[Event]:
    events: list[Event] = []
    if key_last_write(winreg.HKEY_CURRENT_USER, RECENTDOCS) is None:
        return events
    scopes = [RECENTDOCS] + [f"{RECENTDOCS}\\{s}" for s in enum_subkeys(winreg.HKEY_CURRENT_USER, RECENTDOCS)]
    for scope in scopes:
        dt = key_last_write(winreg.HKEY_CURRENT_USER, scope)
        if not plausibility(dt) or not ctx.keep(dt):
            continue
        ext = scope.rsplit("\\", 1)[-1] if scope != RECENTDOCS else "全部类型"
        for name, data, typ in enum_values(winreg.HKEY_CURRENT_USER, scope):
            if name in ("MRUListEx",) or typ != winreg.REG_BINARY or not isinstance(data, bytes):
                continue
            text = utf16z(data)
            if not text:
                continue
            events.append(Event(dt, NAME, "最近打开列表",
                                os.path.basename(text.rstrip("\\")) or text,
                                text, f"RecentDocs 列表（{ext}）· 序列 {name}", approx=True,
                                fields={"列表类型": ext, "MRU 序列": name,
                                        "所在目录": os.path.dirname(text) or "—",
                                        "注册表位置": "Explorer\\RecentDocs"}))
    return events


def _from_office(ctx: Context) -> list[Event]:
    events: list[Event] = []
    root = r"Software\Microsoft\Office"
    for ver in enum_subkeys(winreg.HKEY_CURRENT_USER, root):
        if not ver.isdigit():
            continue
        for app in enum_subkeys(winreg.HKEY_CURRENT_USER, f"{root}\\{ver}"):
            key = f"{root}\\{ver}\\{app}\\File MRU"
            if key_last_write(winreg.HKEY_CURRENT_USER, key) is None:
                continue
            for name, data, _typ in enum_values(winreg.HKEY_CURRENT_USER, key):
                if not isinstance(data, str) or "*" not in data:
                    continue
                path = data.split("*", 1)[1]
                dt = None
                if "[T" in data:
                    token = data.split("[T", 1)[1].split("]", 1)[0]
                    try:
                        dt = filetime_to_dt(int(token, 16))
                    except ValueError:
                        dt = None
                if not ctx.keep(dt):
                    continue
                events.append(Event(dt, NAME, "Office 最近文件",
                                    os.path.basename(path) or path, path,
                                    f"{app} {ver} · {name}",
                                    approx=dt is None,
                                    fields={"应用": app.upper(), "Office 版本": ver,
                                            "MRU 记录名": name,
                                            "文件类型": os.path.splitext(path)[1].lower() or "—",
                                            "所在目录": os.path.dirname(path) or "—"}))
    return events


def collect(ctx: Context) -> list[Event]:
    events = _from_lnk(ctx) + _from_recentdocs(ctx) + _from_office(ctx)
    return events[: ctx.max_items]


def _dword(path: str, name: str) -> int | None:
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path, 0, winreg.KEY_READ) as key:
            value, typ = winreg.QueryValueEx(key, name)
            return int(value) if typ == winreg.REG_DWORD else None
    except OSError:
        return None


def empty_reason() -> str | None:
    """空结果时给用户一句可核对的理由：很多时候不是工具漏采，而是系统把"最近使用的文件"关了。"""
    track = _dword(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "Start_TrackDocs")
    policy = _dword(r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer", "NoRecentDocsHistory")
    if track == 0 or policy == 1:
        return ("系统已关闭「最近使用的文件」记录（设置 → 个性化 → 开始 → 显示最近使用的文件 / "
                "Start_TrackDocs=0），因此最近文档、Recent 目录与打开对话框都不会留痕")
    return None
