"""脚本与终端痕迹：PowerShell 命令历史。"""
from __future__ import annotations

import os

from ..model import Event
from ..util import filetime_to_dt
from .context import Context

NAME = "脚本历史"


def _history_files() -> list[str]:
    base = os.path.join(os.environ.get("APPDATA", ""), r"Microsoft\Windows\PowerShell\PSReadLine")
    out = []
    for name in ("ConsoleHost_history.txt", "Visual Studio Code Host_history.txt"):
        path = os.path.join(base, name)
        if os.path.isfile(path):
            out.append(path)
    return out


def collect(ctx: Context) -> list[Event]:
    events: list[Event] = []
    for path in _history_files():
        try:
            mtime = filetime_to_dt(int(os.path.getmtime(path) * 10_000_000 + 116444736000000000))
            with open(path, "r", encoding="utf-8", errors="replace") as fh:
                lines = [ln.strip() for ln in fh if ln.strip()]
        except OSError:
            continue
        if not ctx.keep(mtime):
            continue
        last = lines[-1] if lines else ""
        detail = f"共 {len(lines)} 条命令 · 最近：{last[:80]}"
        events.append(Event(mtime, NAME, "终端命令历史", os.path.basename(path), path, detail,
                            fields={"命令条数": str(len(lines)), "最近命令": last[:200],
                                    "历史文件": path}))
    return events
