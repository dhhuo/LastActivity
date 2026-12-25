"""驱动安装痕迹：HKLM\\SYSTEM\\CurrentControlSet\\Services 中的内核/文件系统驱动。

注册表键的“最后写入时间”≈ 该驱动被安装或更新的时间（近似），
比事件日志 7045 覆盖更久、更全（7045 只在服务被创建时写一条，老驱动早已滚出日志）。
"""
from __future__ import annotations

import winreg

from ..model import GROUP_DEVICE, Event
from ..util import expand, filetime_to_dt
from .context import Context

NAME = "驱动安装"
GROUP = GROUP_DEVICE

ROOT = r"SYSTEM\CurrentControlSet\Services"
MAX_EVENTS = 300

# Type 位掩码
KIND_BITS = {
    0x00000001: "内核驱动",
    0x00000002: "文件系统驱动",
    0x00000004: "适配器",
    0x00000008: "识别器",
    0x00000010: "独立进程服务",
    0x00000020: "共享进程服务",
}
DRIVER_MASK = 0x00000003
START_KINDS = {
    0: "引导启动（Boot）", 1: "系统启动（System）", 2: "自动（Auto）",
    3: "按需（Demand）", 4: "已禁用（Disabled）",
}


def _type_text(value: int) -> tuple[str, bool]:
    """返回（类型描述, 是否驱动）。"""
    parts = [text for bit, text in KIND_BITS.items() if value & bit]
    is_driver = bool(value & DRIVER_MASK)
    return (" / ".join(parts) or f"类型 {value}"), is_driver


def _filetime(raw: int):
    return filetime_to_dt(raw)


def collect(ctx: Context) -> list[Event]:
    try:
        root = winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, ROOT)
    except OSError:
        return []
    events: list[Event] = []
    index = 0
    while True:
        try:
            sub = winreg.EnumKey(root, index)
        except OSError:
            break
        index += 1
        if index > 1200:
            break
        try:
            key = winreg.OpenKey(root, sub)
        except OSError:
            continue
        try:
            try:
                type_value = int(winreg.QueryValueEx(key, "Type")[0])
            except OSError:
                type_value = 0x10
            type_text, is_driver = _type_text(type_value)
            if not is_driver:
                continue
            try:
                start = int(winreg.QueryValueEx(key, "Start")[0])
            except OSError:
                start = -1
            try:
                image = str(winreg.QueryValueEx(key, "ImagePath")[0])
            except OSError:
                image = ""
            try:
                display = str(winreg.QueryValueEx(key, "DisplayName")[0])
            except OSError:
                display = ""
            try:
                _subs, _vals, written = winreg.QueryInfoKey(key)
            except OSError:
                written = 0
        finally:
            key.Close()
        when = _filetime(written)
        if not ctx.keep(when):
            continue
        start_text = START_KINDS.get(start, f"启动方式 {start}")
        path = expand(image)
        # 显示名常是间接资源串（@xxx.inf,%Name%），解析不了就用服务名
        label = display if display and not display.startswith("@") else sub
        detail = " · ".join(x for x in (type_text, start_text, path[:110]) if x)
        fields = {
            "服务名": sub,
            "驱动类型": type_text,
            "启动方式": start_text,
            "映像路径": path,
            "注册表位置": f"HKLM\\{ROOT}\\{sub}",
        }
        if display and display.startswith("@"):
            fields["原始显示名"] = display[:120]
        events.append(Event(when, NAME, "驱动安装", label[:70], path,
                            detail, approx=True, fields=fields))
    root.Close()
    events.sort(key=lambda e: (e.time is None, -(e.time.timestamp() if e.time else 0)))
    return events[: min(ctx.max_items, MAX_EVENTS)]
