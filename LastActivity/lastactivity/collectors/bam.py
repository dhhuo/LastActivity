"""BAM/DAM：后台活动审核记录（需管理员权限，否则跳过）。"""
from __future__ import annotations

import struct
import winreg

from ..model import GROUP_SYSTEM, Event
from ..util import enum_subkeys, enum_values, filetime_to_dt, plausibility
from .context import Context

NAME = "后台活动"
GROUP = GROUP_SYSTEM
BASE = r"SYSTEM\CurrentControlSet\Services\bam\State\UserSettings"


def collect(ctx: Context) -> list[Event]:
    events: list[Event] = []
    for sid in enum_subkeys(winreg.HKEY_LOCAL_MACHINE, BASE):
        key = f"{BASE}\\{sid}"
        for name, data, _typ in enum_values(winreg.HKEY_LOCAL_MACHINE, key):
            if not isinstance(data, bytes) or len(data) < 8:
                continue
            dt = filetime_to_dt(struct.unpack_from("<Q", data, 0)[0])
            if not plausibility(dt) or not ctx.keep(dt):
                continue
            exe = str(name)
            events.append(Event(dt, NAME, "后台进程启动",
                                exe.rsplit("\\", 1)[-1], exe, f"BAM 记录 · SID {sid[-4:]}",
                                fields={"账户 SID": sid, "完整路径": exe,
                                        "注册表位置": "Services\\bam\\State\\UserSettings"}))
    return events[: ctx.max_items]
