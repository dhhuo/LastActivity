"""已安装程序：注册表卸载项，能看出这台机器装过什么、什么时候装的、谁发布的。"""
from __future__ import annotations

import datetime as _dt
import winreg

from ..model import GROUP_DEVICE, Event
from ..util import enum_subkeys, key_last_write, plausibility
from .context import Context

NAME = "已安装程序"
GROUP = GROUP_DEVICE

ROOTS = [
    (winreg.HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", "64 位"),
    (winreg.HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall", "32 位"),
    (winreg.HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", "当前用户"),
]

WANTED = ("DisplayName", "DisplayVersion", "Publisher", "InstallDate",
          "InstallLocation", "EstimatedSize", "DisplayIcon")


def _read(key_path: str, root) -> dict:
    out = {}
    try:
        with winreg.OpenKey(root, key_path, 0, winreg.KEY_READ) as key:
            for field in WANTED:
                try:
                    out[field] = winreg.QueryValueEx(key, field)[0]
                except OSError:
                    continue
    except OSError:
        pass
    return out


def _install_date(raw) -> _dt.datetime | None:
    text = str(raw or "").strip()
    if len(text) != 8 or not text.isdigit():
        return None
    try:
        return _dt.datetime.strptime(text, "%Y%m%d")
    except ValueError:
        return None


def collect(ctx: Context) -> list[Event]:
    events: list[Event] = []
    seen: set[str] = set()
    for root, base, arch in ROOTS:
        for sub in enum_subkeys(root, base):
            path = f"{base}\\{sub}"
            data = _read(path, root)
            display = str(data.get("DisplayName") or "").strip()
            if not display or display in seen:
                continue
            seen.add(display)
            dt = _install_date(data.get("InstallDate")) or key_last_write(root, path)
            if not plausibility(dt) or not ctx.keep(dt):
                continue
            fields = {"体系": arch}
            if data.get("DisplayVersion"):
                fields["版本"] = str(data["DisplayVersion"])
            if data.get("Publisher"):
                fields["发布者"] = str(data["Publisher"])
            if data.get("EstimatedSize"):
                try:
                    fields["占用空间"] = f"{int(data['EstimatedSize']) / 1024:.1f} MB"
                except (TypeError, ValueError):
                    pass
            fields["注册表位置"] = f"{sub}"
            has_install_date = bool(_install_date(data.get("InstallDate")))
            events.append(Event(dt, NAME, "已安装程序", display[:80],
                                str(data.get("InstallLocation") or "").strip(),
                                f"{fields.get('发布者', '未知发布者')} · 版本 {fields.get('版本', '未知')}",
                                approx=not has_install_date, date_only=has_install_date,
                                fields=fields))
    return events[: ctx.max_items]
