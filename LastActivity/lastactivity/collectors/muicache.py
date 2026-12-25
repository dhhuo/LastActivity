"""程序存在与使用证据：FeatureUsage 使用计数、兼容性助手、MUICache 名称缓存。

注意：这三处注册表只保存“计数/名称”，没有逐条时间戳，
因此事件时间取所在注册表键的最后写入时间，属于“时间精度较低”的旁证。
"""
from __future__ import annotations

import os
import winreg

from ..model import Event
from ..util import enum_subkeys, enum_values, key_last_write, plausibility
from .context import Context

NAME = "程序痕迹"

MUICACHE = r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache"
APPCOMPAT = r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store"
FEATURE_USAGE = r"Software\Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage"

FEATURE_LABEL = {
    "AppSwitched": "应用切换到前台",
    "AppLaunch": "应用被启动",
    "AppBadgeUpdated": "应用角标更新",
    "ShowJumpView": "打开跳转列表",
}

PER_KEY_LIMIT = 25


def _feature_usage(ctx: Context) -> list[Event]:
    events: list[Event] = []
    for sub in enum_subkeys(winreg.HKEY_CURRENT_USER, FEATURE_USAGE):
        key = f"{FEATURE_USAGE}\\{sub}"
        dt = key_last_write(winreg.HKEY_CURRENT_USER, key)
        if not plausibility(dt) or not ctx.keep(dt):
            continue
        label = FEATURE_LABEL.get(sub, sub)
        rows = enum_values(winreg.HKEY_CURRENT_USER, key)
        rows.sort(key=lambda r: r[1] if isinstance(r[1], int) else 0, reverse=True)
        for name, data, _typ in rows[:PER_KEY_LIMIT]:
            item = str(name)
            count = data if isinstance(data, int) else ""
            display = os.path.basename(item.rstrip("\\")) if "\\" in item else item
            events.append(Event(dt, NAME, label, display, item,
                                f"计数 {count} · 时间≈键最后写入", approx=True,
                                fields={"使用计数": str(count or "—"),
                                        "注册表位置": f"FeatureUsage\\{sub}",
                                        "原始记录名": item}))
    return events


def _appcompat(ctx: Context) -> list[Event]:
    dt = key_last_write(winreg.HKEY_CURRENT_USER, APPCOMPAT)
    if not plausibility(dt) or not ctx.keep(dt):
        return []
    rows = enum_values(winreg.HKEY_CURRENT_USER, APPCOMPAT)
    if not rows:
        return []
    samples = "、".join(os.path.basename(str(r[0])) for r in rows[:6])
    return [Event(dt, NAME, "兼容性助手（汇总）",
                  f"{len(rows)} 个程序曾被兼容性助手记录", "",
                  f"如：{samples} · 时间≈键最后写入", approx=True,
                  fields={"程序数": str(len(rows)), "样本": samples,
                          "注册表位置": "AppCompatFlags\\Compatibility Assistant\\Store"})]


def _muicache(ctx: Context) -> list[Event]:
    dt = key_last_write(winreg.HKEY_CURRENT_USER, MUICACHE)
    if not plausibility(dt) or not ctx.keep(dt):
        return []
    names = [str(d) for n, d, _t in enum_values(winreg.HKEY_CURRENT_USER, MUICACHE)
             if n.lower().endswith(".friendlyappname") and str(d).strip()]
    if not names:
        return []
    return [Event(dt, NAME, "程序名称缓存（汇总）",
                  f"{len(names)} 个程序有名称缓存", "",
                  "如：" + "、".join(sorted(names)[:8]) + " · 时间≈键最后写入", approx=True,
                  fields={"程序数": str(len(names)),
                          "样本": "、".join(sorted(names)[:12]),
                          "注册表位置": "Shell\\MuiCache"})]


def collect(ctx: Context) -> list[Event]:
    events = _feature_usage(ctx) + _appcompat(ctx) + _muicache(ctx)
    return events[: ctx.max_items]
