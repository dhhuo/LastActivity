"""采集器登记表：顺序即界面默认展示优先级。"""
from __future__ import annotations

from . import (app_mru, bam, browser, downloads, drivers, eventlog, explorer_mru, jumplist,
               maintenance, muicache, prefetch, programs, recentdocs, recycle, scripts,
               shellbags, tasks, timeline, usbstor, userassist)
from .context import Context

COLLECTORS = [
    userassist,
    recentdocs,
    app_mru,
    explorer_mru,
    jumplist,
    browser,
    downloads,
    recycle,
    shellbags,
    timeline,
    eventlog,
    tasks,
    programs,
    drivers,
    maintenance,
    usbstor,
    prefetch,
    bam,
    scripts,
]

__all__ = ["COLLECTORS", "Context"]
