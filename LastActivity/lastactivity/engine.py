"""采集调度：逐个数据源收集、计时、容错，汇总为一次扫描结果。"""
from __future__ import annotations

import time
import traceback

from . import alerts as alert_rules
from .collectors import COLLECTORS, recentdocs, Context
from .model import GROUP_USER, ScanResult, SourceReport
from .util import is_admin


def scan(days: int = 0, progress=None) -> ScanResult:
    """运行全部数据源。

    progress: 可选回调 (source_name, index, total)，用于界面显示进度。
    """
    ctx = Context(days=days)
    result = ScanResult()
    t0 = time.perf_counter()
    total = len(COLLECTORS)
    for i, module in enumerate(COLLECTORS, 1):
        name = getattr(module, "NAME", module.__name__)
        group = getattr(module, "GROUP", GROUP_USER)
        if progress:
            progress(name, i, total)
        started = time.perf_counter()
        report = SourceReport(source=name, group=group)
        try:
            events = module.collect(ctx) or []
            for event in events:
                event.group = group
            result.events.extend(events)
            report.count = len(events)
            if not events:
                report.note = _empty_note(name)
        except Exception:                                    # 单源失败不影响整体
            report.ok = False
            report.note = "采集失败：" + traceback.format_exc(limit=1).strip().splitlines()[-1][:120]
        report.seconds = round(time.perf_counter() - started, 2)
        result.reports.append(report)
    result.events.sort(key=lambda e: (e.time is None, -(e.time.timestamp() if e.time else 0)))
    try:
        result.alerts = alert_rules.build(result.events)
    except Exception:                                        # 规则出错不影响原始记录
        result.alerts = []
    result.elapsed = round(time.perf_counter() - t0, 2)
    return result


def _empty_note(name: str) -> str:
    if name in ("Prefetch", "后台活动") and not is_admin():
        return "需要管理员权限，已跳过"
    if name == "最近文档":
        reason = recentdocs.empty_reason()
        return reason or "记录为空（可能已被清理或未使用过）"
    if name == "应用最近文件":
        reason = recentdocs.empty_reason()
        return reason or "各应用的最近文件列表都是空的（本机没装会写 MRU 的 Office/WPS 类程序，或已被清理）"
    if name == "浏览器":
        return "未发现浏览器历史数据库"
    if name == "回收站":
        return "回收站为空"
    return "本机无可用记录"
