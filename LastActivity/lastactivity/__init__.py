"""LastActivity —— 本机“最近活动”多数据源汇总（类 NirSoft LastActivityView）。

对外只暴露少量入口：scan() 采集，Event 表示一条活动记录。

作者：墨云 · 版权所有 © 2026 墨云
"""
from __future__ import annotations

__version__ = "0.9.3"
__author__ = "墨云"
__copyright__ = "版权所有 © 2026 墨云"
__all__ = ["scan", "Event", "ScanResult", "__version__", "__author__", "__copyright__"]

from .engine import scan            # noqa: E402
from .model import Event, ScanResult  # noqa: E402
