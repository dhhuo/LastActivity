"""通用工具：时间转换、注册表读取（含键最后写入时间）、文本清洗。"""
from __future__ import annotations

import datetime as _dt
import os
import re
import struct
import winreg
from ctypes import POINTER, Structure, byref, c_ulong, windll
from ctypes import wintypes as wt

FILETIME_EPOCH = _dt.datetime(1601, 1, 1)


def filetime_to_dt(ft: int) -> _dt.datetime | None:
    """FILETIME(1601 起 100ns, UTC) -> 本地 naive datetime。

    FILETIME 一律是 UTC：直接加在 1601 上得到的是 UTC 时刻，
    必须再按本机时区偏移换算，否则所有走 FILETIME 的来源会整体差 8 小时。
    """
    if not ft or ft <= 0:
        return None
    try:
        utc = (FILETIME_EPOCH + _dt.timedelta(microseconds=ft // 10)).replace(
            tzinfo=_dt.timezone.utc)
        return utc.astimezone().replace(tzinfo=None)
    except (OverflowError, ValueError, OSError):
        return None


def unix_to_dt(sec: float) -> _dt.datetime | None:
    try:
        return _dt.datetime.fromtimestamp(sec)
    except (OverflowError, OSError, ValueError):
        return None


def plausibility(dt: _dt.datetime | None) -> bool:
    """过滤明显异常的时间（早于 2000 年或晚于现在一年）。"""
    if dt is None:
        return False
    now = _dt.datetime.now()
    return _dt.datetime(2000, 1, 1) <= dt <= now + _dt.timedelta(days=366)


def rot13(text: str) -> str:
    return "".join(
        chr((ord(c) - 65 + 13) % 26 + 65) if "A" <= c <= "Z"
        else chr((ord(c) - 97 + 13) % 26 + 97) if "a" <= c <= "z"
        else c
        for c in text
    )


# ---------------------------------------------------------------- 注册表工具
class FILETIME(Structure):
    _fields_ = [("dwLowDateTime", wt.DWORD), ("dwHighDateTime", wt.DWORD)]

    @property
    def value(self) -> int:
        return (self.dwHighDateTime << 32) | self.dwLowDateTime


_advapi = windll.advapi32


def key_last_write(root: int, path: str) -> _dt.datetime | None:
    """读取注册表键的最后写入时间（不依赖 pywin32）。"""
    access = winreg.KEY_READ | getattr(winreg, "KEY_WOW64_64KEY", 0)
    hkey = wt.HKEY()
    if _advapi.RegOpenKeyExW(wt.HKEY(root), path, 0, access, byref(hkey)) != 0:
        return None
    try:
        ft = FILETIME()
        rc = _advapi.RegQueryInfoKeyW(
            hkey, None, None, None,
            byref(c_ulong()), byref(c_ulong()), byref(c_ulong()),
            byref(c_ulong()), byref(c_ulong()), byref(c_ulong()),
            byref(c_ulong()), byref(ft),
        )
        return filetime_to_dt(ft.value) if rc == 0 else None
    finally:
        _advapi.RegCloseKey(hkey)


def enum_values(root: int, path: str):
    """安全枚举注册表值，返回 [(name, data, type)]。"""
    out = []
    try:
        with winreg.OpenKey(root, path, 0, winreg.KEY_READ) as k:
            n = winreg.QueryInfoKey(k)[1]
            for i in range(n):
                try:
                    name, data, typ = winreg.EnumValue(k, i)
                    out.append((name, data, typ))
                except OSError:
                    continue
    except OSError:
        pass
    return out


def enum_subkeys(root: int, path: str) -> list[str]:
    out = []
    try:
        with winreg.OpenKey(root, path, 0, winreg.KEY_READ) as k:
            n = winreg.QueryInfoKey(k)[0]
            for i in range(n):
                try:
                    out.append(winreg.EnumKey(k, i))
                except OSError:
                    continue
    except OSError:
        pass
    return out


# ---------------------------------------------------------------- 其他
_CTRL = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f]")


def clean(text: str, limit: int = 0) -> str:
    if not text:
        return ""
    text = _CTRL.sub("", text).strip()
    return text[:limit] if limit else text


def utf16z(buf: bytes) -> str:
    """从 UTF-16LE 缓冲区取第一个 0 结尾字符串。"""
    end = 0
    while end + 1 < len(buf) and buf[end:end + 2] != b"\x00\x00":
        end += 2
    return clean(buf[:end].decode("utf-16-le", "replace"))


def expand(path: str) -> str:
    try:
        return os.path.expandvars(path)
    except Exception:
        return path


def human_size(n: int) -> str:
    for unit in ("B", "KB", "MB", "GB"):
        if n < 1024 or unit == "GB":
            return f"{n:.0f} {unit}" if unit == "B" else f"{n:.1f} {unit}"
        n /= 1024.0
    return f"{n:.1f} GB"


def fmt_time(dt: _dt.datetime | None) -> str:
    return dt.strftime("%Y-%m-%d %H:%M:%S") if dt else "—"


_admin_cache: bool | None = None


def is_admin() -> bool:
    global _admin_cache
    if _admin_cache is None:
        try:
            _admin_cache = bool(windll.shell32.IsUserAnAdmin())
        except Exception:
            _admin_cache = False
    return _admin_cache


def struct_dword(buf: bytes, off: int) -> int | None:
    if len(buf) >= off + 4:
        return struct.unpack_from("<I", buf, off)[0]
    return None


def struct_qword(buf: bytes, off: int) -> int | None:
    if len(buf) >= off + 8:
        return struct.unpack_from("<Q", buf, off)[0]
    return None
