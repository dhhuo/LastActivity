"""USB 与其他外接设备：插过哪些 U 盘/移动硬盘/外设（Enum 键的最后写入时间）。"""
from __future__ import annotations

import winreg

from ..model import GROUP_DEVICE, Event
from ..util import enum_subkeys, enum_values, key_last_write, plausibility
from .context import Context

NAME = "外接设备"
GROUP = GROUP_DEVICE

BASES = [
    (r"SYSTEM\CurrentControlSet\Enum\USBSTOR", "USB 存储"),
    (r"SYSTEM\CurrentControlSet\Enum\USB", "USB 设备"),
    (r"SYSTEM\CurrentControlSet\Enum\SCSI", "SCSI/虚拟磁盘"),
]


def _friendly(root, path: str) -> str:
    values = dict((n, d) for n, d, _t in enum_values(root, path))
    for field in ("FriendlyName", "DeviceDesc", "Mfg"):
        raw = values.get(field)
        if isinstance(raw, str) and raw.strip():
            text = raw.split(";")[-1].strip()
            if text.startswith("@"):
                continue
            return text[:90]
    return ""


def collect(ctx: Context) -> list[Event]:
    events: list[Event] = []
    seen: set[str] = set()
    for base, label in BASES:
        for device in enum_subkeys(winreg.HKEY_LOCAL_MACHINE, base):
            device_path = f"{base}\\{device}"
            for instance in enum_subkeys(winreg.HKEY_LOCAL_MACHINE, device_path):
                key = f"{device_path}\\{instance}"
                dt = key_last_write(winreg.HKEY_LOCAL_MACHINE, key)
                if not plausibility(dt) or not ctx.keep(dt):
                    continue
                name = _friendly(winreg.HKEY_LOCAL_MACHINE, key) or device
                sig = f"{label}|{name}|{instance}"
                if sig in seen:
                    continue
                seen.add(sig)
                fields = {"类别": label, "实例 ID": instance}
                if "&" in instance:
                    fields["序列号"] = instance.split("&")[-1]
                events.append(Event(dt, NAME, "设备接入记录", name[:80], key,
                                    f"{label} · 最近一次出现",
                                    approx=True, fields=fields))
    return events[: ctx.max_items]
