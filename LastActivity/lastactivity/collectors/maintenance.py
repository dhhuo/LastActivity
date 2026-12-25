"""系统维护事件：Windows 更新、补丁安装、软件安装/卸载、磁盘检查、系统还原点。

这些不是“谁在用电脑”，而是“这台机器被谁维护过、动过什么”，
排查“某天之后开始不对劲”时非常关键。
"""
from __future__ import annotations

import datetime as _dt
import json
import re
import subprocess

from ..model import GROUP_DEVICE, Event
from .context import Context

NAME = "系统维护"
GROUP = GROUP_DEVICE

# 事件 ID → 行为类型
UPDATE_KINDS = {
    19: "更新安装成功", 20: "更新安装失败", 43: "更新开始安装", 44: "更新开始下载",
    2: "更新安装失败", 3: "更新安装成功", 1: "更新安装开始",
}
MSI_KINDS = {11707: "软件安装成功", 11724: "软件卸载成功", 1033: "软件安装完成", 1034: "软件卸载完成"}
DISK_KINDS = {26212: "磁盘检查完成", 26213: "磁盘检查发现错误", 26214: "磁盘检查已取消",
              26226: "磁盘检查已跳过", 1001: "磁盘检查"}

QUERIES = [
    ("Microsoft-Windows-WindowsUpdateClient/Operational", [19, 20, 43, 44], 60,
     "Microsoft-Windows-WindowsUpdateClient"),
    ("Setup", [1, 2, 3], 30, None),
    ("Application", [11707, 11724, 1033, 1034], 60, "MsiInstaller"),
    ("System", [26212, 26213, 26214, 26226], 20, None),
    ("Application", [1001], 10, "Microsoft-Windows-Wininit"),
    ("System", [8194], 10, None),
]

SCRIPT = r"""
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$ErrorActionPreference = 'SilentlyContinue'
$since = (Get-Date).AddDays(-%(days)d)
$out = New-Object System.Collections.ArrayList
foreach ($q in @(%(queries)s)) {
  try {
    Get-WinEvent -FilterHashtable $q.H -MaxEvents $q.Cap |
      ForEach-Object {
        $msg = ''
        try { $msg = $_.Message } catch { $msg = $_.ProviderName }
        if ($msg) { $msg = ($msg -replace "\s+", ' ') }
        [void]$out.Add([pscustomobject]@{
          t = $_.TimeCreated.ToString('yyyy-MM-dd HH:mm:ss'); log = $_.LogName
          id = $_.Id; m = $msg; p = $_.ProviderName
        })
      }
  } catch { }
}
if ($out.Count -eq 0) { '[]' } else { $out | ConvertTo-Json -Compress -Depth 3 }
"""

_KB = re.compile(r"(KB\d{6,8})", re.I)
_UPDATE_TITLE = re.compile(r"(?:更新|更新程序|Update)[:：]?\s*([^;；。]{3,60}?)\s*(?:\(|$)", re.I)
_MSI_PRODUCT = re.compile(r"(?:产品|Product)[:：]\s*([^。;；]{2,60})")
_RESTORE = re.compile(r"(?:还原点|restore point)[:：]?\s*([^。;；]{0,50})", re.I)


def _ps_script(days: int) -> str:
    items = []
    for log, ids, cap, provider in QUERIES:
        table = f"@{'{'}LogName='{log}';Id=@({','.join(str(i) for i in ids)});StartTime=$since"
        if provider:
            table += f";ProviderName='{provider}'"
        table += "}"
        items.append(f"[pscustomobject]@{{H={table};Cap={cap}}}")
    return SCRIPT % {"days": days or 60, "queries": ",".join(items)}


def _subject(eid: int, msg: str) -> tuple[str, str]:
    """返回（行为类型, 主体）。"""
    if eid in UPDATE_KINDS:
        kind = UPDATE_KINDS[eid]
        kb = _KB.search(msg)
        if kb:
            return kind, kb.group(1).upper()
        title = _UPDATE_TITLE.search(msg)
        if title:
            return kind, title.group(1).strip()[:60]
        return kind, (msg[:50] or f"更新事件 {eid}")
    if eid in MSI_KINDS:
        product = _MSI_PRODUCT.search(msg)
        return MSI_KINDS[eid], (product.group(1).strip()[:60] if product else msg[:50])
    if eid in DISK_KINDS:
        return DISK_KINDS[eid], (msg[:60] or "磁盘检查")
    if eid == 8194:
        title = _RESTORE.search(msg)
        return "系统还原点", (title.group(1).strip()[:50] if title and title.group(1) else "创建了还原点")
    return f"维护事件 {eid}", msg[:60]


def collect(ctx: Context) -> list[Event]:
    days = ctx.days or 60
    try:
        proc = subprocess.run(
            ["powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
             "-Command", _ps_script(days)],
            capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=180,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
    except (OSError, subprocess.SubprocessError):
        return []
    raw = (proc.stdout or "").strip()
    if not raw:
        return []
    try:
        rows = json.loads(raw)
    except json.JSONDecodeError:
        return []
    if isinstance(rows, dict):
        rows = [rows]

    events: list[Event] = []
    for row in rows:
        try:
            dt = _dt.datetime.strptime(str(row.get("t", "")), "%Y-%m-%d %H:%M:%S")
        except (ValueError, TypeError):
            dt = None
        if not ctx.keep(dt):
            continue
        eid = int(row.get("id") or 0)
        msg = (row.get("m") or "").strip()
        kind, subject = _subject(eid, msg)
        fields = {
            "日志": str(row.get("log") or ""),
            "事件 ID": str(eid),
            "维护类别": _category_of(eid),
            "提供程序": str(row.get("p") or ""),
        }
        kb = _KB.search(msg)
        if kb:
            fields["补丁编号"] = kb.group(1).upper()
        events.append(Event(dt, NAME, kind, subject, "", msg[:160], fields=fields))
    events.sort(key=lambda e: (e.time is None, -(e.time.timestamp() if e.time else 0)))
    return events[: ctx.max_items]


def _category_of(eid: int) -> str:
    if eid in UPDATE_KINDS:
        return "Windows 更新"
    if eid in MSI_KINDS:
        return "软件安装/卸载"
    if eid in DISK_KINDS:
        return "磁盘检查"
    if eid == 8194:
        return "系统还原"
    return "其他维护"
