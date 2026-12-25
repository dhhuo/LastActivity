"""计划任务：注册了哪些任务、谁创建、跑什么命令（持久化痕迹里最值得看的一类）。

普通权限读不到 C:\\Windows\\System32\\Tasks 下的 XML，因此走任务计划服务：
Get-ScheduledTask 只读不写，非管理员也能列出全部任务、作者、命令与运行时间。
"""
from __future__ import annotations

import datetime as _dt
import json
import subprocess

from ..model import GROUP_DEVICE, Event
from .context import Context

NAME = "计划任务"
GROUP = GROUP_DEVICE

SCRIPT = r"""
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$ErrorActionPreference = 'SilentlyContinue'
$out = New-Object System.Collections.ArrayList
foreach ($t in (Get-ScheduledTask)) {
  $exec = $null
  try { $exec = $t.Actions | Where-Object { $_.Execute } | Select-Object -First 1 } catch { }
  $date = [string]$t.Date
  $last = ''
  if ($t.LastRunTime -and $t.LastRunTime.Year -gt 1999) { $last = $t.LastRunTime.ToString('yyyy-MM-dd HH:mm:ss') }
  [void]$out.Add([pscustomobject]@{
    name = $t.TaskName
    path = $t.TaskPath
    author = $t.Author
    date = $date
    last = $last
    cmd = $(if ($exec) { [string]$exec.Execute } else { '' })
    args = $(if ($exec) { [string]$exec.Arguments } else { '' })
    dir = $(if ($exec) { [string]$exec.WorkingDirectory } else { '' })
    desc = [string]$t.Description
    state = [string]$t.State
  })
}
if ($out.Count -eq 0) { '[]' } else { $out | ConvertTo-Json -Compress -Depth 4 }
"""


def _dt_of(text: str):
    """Task.Date 是字符串（ISO 带 7 位小数），LastRunTime 是标准格式，都要能吃下。"""
    text = (text or "").strip()
    if not text:
        return None
    # 带 Z 的是 UTC，必须先换算成本地，否则会整体差 8 小时
    is_utc = text.endswith("Z")
    head = text.rstrip("Z").split(".")[0].replace("T", " ")
    for fmt in ("%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M", "%Y-%m-%d"):
        try:
            dt = _dt.datetime.strptime(head, fmt)
        except ValueError:
            continue
        if is_utc:
            dt = dt.replace(tzinfo=_dt.timezone.utc).astimezone().replace(tzinfo=None)
        return dt
    return None


def collect(ctx: Context) -> list[Event]:
    try:
        proc = subprocess.run(
            ["powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
             "-Command", SCRIPT],
            capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120,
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
        name = (row.get("name") or "").strip()
        if not name:
            continue
        full = ((row.get("path") or "\\").strip("\\") + "\\" + name).lstrip("\\").replace("\\", "/")
        author = (row.get("author") or "").strip()
        command = (row.get("cmd") or "").strip()
        arguments = (row.get("args") or "").strip()
        once = _dt_of(row.get("date") or "")
        last = _dt_of(row.get("last") or "")
        fields = {"任务名": full}
        for key, value in (("创建者", author), ("命令", command), ("参数", arguments),
                           ("工作目录", row.get("dir")), ("说明", row.get("desc")),
                           ("状态", row.get("state"))):
            if isinstance(value, str) and value.strip():
                fields[key] = value.strip()[:200]

        if once:                                              # 有注册时间：精确
            if not ctx.keep(once):
                continue
            detail = f"由 {author or '未知'} 注册" + (f" · {command[:60]}" if command else "")
            events.append(Event(once, NAME, "计划任务注册", name[:80], command, detail, fields=fields))
        elif last and ctx.keep(last):                          # 没注册时间：退化成最近运行
            detail = f"{author or '未知'} 创建 · 最近运行于 {last:%Y-%m-%d %H:%M}"
            if command:
                detail += f" · {command[:50]}"
            events.append(Event(last, NAME, "计划任务运行", name[:80], command, detail,
                                approx=True, fields=fields))
    events.sort(key=lambda e: e.time, reverse=True)
    return events[: ctx.max_items]
