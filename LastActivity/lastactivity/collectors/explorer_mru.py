"""资源管理器交互痕迹：运行对话框、手输路径、搜索词、打开/保存对话框历史。"""
from __future__ import annotations

import os
import re
import winreg

from ..model import Event
from ..util import enum_subkeys, enum_values, key_last_write, plausibility, utf16z
from .context import Context

NAME = "资源管理器"
EXPLORER = r"Software\Microsoft\Windows\CurrentVersion\Explorer"


_NAME_CHARS = re.compile(r"[0-9A-Za-z_.\-\u4e00-\u9fff ()（）\[\]@#&+,=!$%'~]{3,120}")


def _text_from_binary(data: bytes, ext: str = "") -> str:
    """OpenSavePidlMRU 的值是 PIDL 二进制，里面按 ITEMID 分段存路径/文件名。

    直接把 UTF-16 解出来会混进大量随机中日韩字符，所以只取“像文件名、且扩展名对得上”的片段。
    """
    text = data.decode("utf-16-le", "ignore")
    want = f".{ext.lower()}" if ext not in ("", "*") else ""
    candidates: list[str] = []
    for m in _NAME_CHARS.finditer(text):
        seg = m.group().strip(" .")
        if len(seg) < 3:
            continue
        if want:
            if seg.lower().endswith(want):
                candidates.append(seg)
        elif ("\\" in seg or ":" in seg) and "." in seg:
            candidates.append(seg)
    if not candidates:
        return ""
    return max(candidates, key=len)


def _run_mru(ctx: Context) -> list[Event]:
    events = []
    key = f"{EXPLORER}\\RunMRU"
    dt = key_last_write(winreg.HKEY_CURRENT_USER, key)
    if not plausibility(dt) or not ctx.keep(dt):
        return events
    for name, data, _typ in enum_values(winreg.HKEY_CURRENT_USER, key):
        if name == "MRUList" or not isinstance(data, str):
            continue
        cmd = data.rstrip("\\")
        events.append(Event(dt, NAME, "运行对话框命令", cmd.split("\\")[0][:60] or cmd, cmd,
                            f"RunMRU 序列 {name}", approx=True,
                            fields={"MRU 序列": name, "完整命令": cmd,
                                    "注册表位置": "Explorer\\RunMRU"}))
    return events


def _typed_paths(ctx: Context) -> list[Event]:
    events = []
    key = f"{EXPLORER}\\TypedPaths"
    dt = key_last_write(winreg.HKEY_CURRENT_USER, key)
    if not plausibility(dt) or not ctx.keep(dt):
        return events
    for name, data, _typ in enum_values(winreg.HKEY_CURRENT_USER, key):
        if not isinstance(data, str) or not data.strip():
            continue
        events.append(Event(dt, NAME, "手动输入路径", os.path.basename(data.rstrip("\\")) or data,
                            data, f"地址栏输入 · {name}", approx=True,
                            fields={"MRU 序列": name, "路径": data,
                                    "目录层级": str(data.count("\\")),
                                    "注册表位置": "Explorer\\TypedPaths"}))
    return events


def _word_wheel(ctx: Context) -> list[Event]:
    events = []
    key = f"{EXPLORER}\\WordWheelQuery"
    dt = key_last_write(winreg.HKEY_CURRENT_USER, key)
    if not plausibility(dt) or not ctx.keep(dt):
        return events
    for name, data, _typ in enum_values(winreg.HKEY_CURRENT_USER, key):
        if name == "MRUListEx" or not isinstance(data, bytes):
            continue
        text = utf16z(data)
        if text:
            events.append(Event(dt, NAME, "搜索关键词", text, "", "资源管理器搜索框",
                                approx=True, fields={"搜索词": text,
                                                     "注册表位置": "Explorer\\WordWheelQuery"}))
    return events


def _comdlg(ctx: Context) -> list[Event]:
    events = []
    base = f"{EXPLORER}\\ComDlg32\\OpenSavePidlMRU"
    for sub in enum_subkeys(winreg.HKEY_CURRENT_USER, base):
        key = f"{base}\\{sub}"
        dt = key_last_write(winreg.HKEY_CURRENT_USER, key)
        if not plausibility(dt) or not ctx.keep(dt):
            continue
        for name, data, _typ in enum_values(winreg.HKEY_CURRENT_USER, key):
            if name == "MRUListEx" or not isinstance(data, bytes):
                continue
            text = _text_from_binary(data, sub)
            if not text:
                continue
            events.append(Event(dt, NAME, "打开/保存对话框",
                                os.path.basename(text.rstrip("\\")) or text, text,
                                f"文件类型 .{sub}" if sub not in ("*", "") else "任意类型",
                                approx=True,
                                fields={"文件类型": f".{sub}" if sub not in ("*", "") else "任意",
                                        "所在目录": os.path.dirname(text) or "—",
                                        "注册表位置": "Explorer\\ComDlg32\\OpenSavePidlMRU"}))
    return events


def collect(ctx: Context) -> list[Event]:
    events = _run_mru(ctx) + _typed_paths(ctx) + _word_wheel(ctx) + _comdlg(ctx)
    return events[: ctx.max_items]
