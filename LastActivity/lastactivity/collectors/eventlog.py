"""Windows 事件日志：计划任务、程序清单、服务安装、开关机、崩溃、登录、设备接入等。"""
from __future__ import annotations

import datetime as _dt
import json
import re
import subprocess

from ..model import GROUP_SYSTEM, Event
from ..util import is_admin
from .context import Context

NAME = "事件日志"
GROUP = GROUP_SYSTEM

# (日志名, 事件ID, 行为类型, 单类上限, 限定提供程序)
QUERIES = [
    ("Microsoft-Windows-TaskScheduler/Operational", [200, 201], "计划任务执行", 120,
     "Microsoft-Windows-TaskScheduler"),
    ("Microsoft-Windows-Application-Experience/Program-Inventory", [903], "程序安装/更新", 120,
     "Microsoft-Windows-Application-Experience"),
    ("System", [7045], "服务/驱动安装", 30, "Service Control Manager"),
    ("System", [6005, 6006, 1074], "系统开关机", 40, None),
    ("System", [104], "日志被清空", 10, "EventLog"),
    ("Application", [1000, 1002], "程序崩溃", 40, None),
    ("Microsoft-Windows-Windows Defender/Operational", [1116, 1117, 5001, 5010], "威胁检测", 40, None),
    ("Microsoft-Windows-Kernel-PnP/Configuration", [400], "设备接入", 25,
     "Microsoft-Windows-Kernel-PnP"),
    ("System", [1], "电源/时间变更", 40, "Microsoft-Windows-Kernel-General"),
    ("Security", [4624, 4634, 4647, 4625, 1102], "账户登录", 80,
     "Microsoft-Windows-Security-Auditing"),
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
          t = $_.TimeCreated.ToString('yyyy-MM-dd HH:mm:ss'); k = $q.K; log = $_.LogName; id = $_.Id; m = $msg
        })
      }
  } catch { }
}
if ($out.Count -eq 0) { '[]' } else { $out | ConvertTo-Json -Compress -Depth 3 }
"""

# 登录类事件：从 Security 日志正文里抽账户、登录类型、来源地址
_LOGON_ACCOUNT = re.compile(r"(?:帐户名|账户名|Account Name)[:：]\s*([^\s,，]+)")
_LOGON_TYPE = re.compile(r"(?:登录类型|Logon Type)[:：]\s*(\d+)")
_LOGON_IP = re.compile(r"(?:源网络地址|源网络 IP 地址|Source Network Address)[:：]\s*([^\s,，]+)")
_LOGON_AUTH = re.compile(r"(?:身份验证程序包|Authentication Package)[:：]\s*([^\s,，]+)")
LOGON_TYPES = {
    "2": "交互式（本机登录）", "3": "网络（共享/远程）", "4": "批处理", "5": "服务",
    "7": "解锁", "8": "网络明文", "9": "新凭据", "10": "远程桌面", "11": "缓存凭据",
}
LOGON_KINDS = {4624: "登录成功", 4625: "登录失败", 4634: "注销", 4647: "用户发起注销"}


def _logon_fields(msg: str) -> dict[str, str]:
    fields: dict[str, str] = {}
    account = _LOGON_ACCOUNT.search(msg)
    if account:
        fields["账户"] = account.group(1)[:60]
    kind = _LOGON_TYPE.search(msg)
    if kind:
        code = kind.group(1)
        fields["登录类型"] = f"{code} · {LOGON_TYPES.get(code, '其他')}"
    ip = _LOGON_IP.search(msg)
    if ip and ip.group(1) not in ("-", "127.0.0.1", "::1"):
        fields["来源地址"] = ip.group(1)
    auth = _LOGON_AUTH.search(msg)
    if auth:
        fields["认证包"] = auth.group(1)
    return fields

_SUBJECT_RULES = {
    7045: (re.compile(r"服务名称[:：]\s*([^\s。]+)"), "服务 "),
    1000: (re.compile(r"错误应用程序名称[:：]\s*([^,，\s]+)|应用程序名[:：]\s*([^,，\s]+)"), ""),
    1074: (re.compile(r"进程\s*([^\s(]+)"), ""),
    200: (re.compile(r"任务计划程序已启动任务\s*[“\"]?([^”\"。]+)"), "任务 "),
    201: (re.compile(r"任务计划程序已完成任务\s*[“\"]?([^”\"。]+)"), "任务 "),
    1116: (re.compile(r"名称[:：]\s*([^\s。]+)"), "威胁 "),
    903: (re.compile(r"程序\s*([^\s]+)\s*已"), ""),
}

# 系统内部组件产生的固定噪音，对“谁在用这台电脑”没有信息量
NOISE = ("Secure Trustlet",)
# 只有带崩溃特征的 1000/1002 才算“程序崩溃”，其余多为应用自行写入的日志文本
CRASH_HINT = re.compile(r"错误应用程序|应用程序名|出错应用程序|异常代码|Faulting application|faulting module")


def _ps_script(days: int) -> str:
    items = []
    for log, ids, kind, cap, provider in QUERIES:
        if log == "Security" and not is_admin():
            continue
        table = f"@{'{'}LogName='{log}';Id=@({','.join(str(i) for i in ids)});StartTime=$since"
        if provider:
            table += f";ProviderName='{provider}'"
        table += "}"
        items.append(f"[pscustomobject]@{{H={table};K='{kind}';Cap={cap}}}")
    return SCRIPT % {"days": days or 30, "queries": ",".join(items)}


def _subject(event_id: int, msg: str) -> str:
    rule = _SUBJECT_RULES.get(event_id)
    if rule:
        pattern, prefix = rule
        m = pattern.search(msg)
        if m:
            value = next((g for g in m.groups() if g), "")
            if value:
                return (prefix + value)[:70]
    if msg.startswith("已配置设备") or msg.startswith("已启动设备"):
        return msg.split("设备", 1)[-1][:44]
    head = re.split(r"[。]", msg, 1)[0]
    return (head or f"事件 {event_id}")[:70]


def collect(ctx: Context) -> list[Event]:
    days = ctx.days or 30
    try:
        proc = subprocess.run(
            ["powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
             "-Command", _ps_script(days)],
            capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=240,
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
        msg = (row.get("m") or "").strip()
        if any(token in msg for token in NOISE):
            continue
        if row.get("id") in (1000, 1002) and not CRASH_HINT.search(msg):
            continue
        if not ctx.keep(dt):
            continue
        eid = row.get("id") or 0
        detail = f"{row.get('log')} · 事件 {eid}"
        if msg:
            detail += " · " + msg[:140]
        fields = {"日志": str(row.get("log") or ""), "事件 ID": str(eid)}
        provider = msg.split(" ")[0] if msg else ""
        if provider.endswith(":"):
            fields["提供程序"] = provider.rstrip(":")

        subject = _subject(eid, msg)
        kind = row.get("k") or "系统事件"
        target = ""
        if eid == 7045:
            # 7045 里既有内核驱动也有普通服务，按服务类型拆开
            is_driver = bool(re.search(r"内核模式驱动程序|文件系统驱动程序|kernel mode driver"
                                       r"|file system driver", msg, re.I))
            kind = "驱动安装" if is_driver else "服务安装"
            drv = re.search(r"(?:服务文件名称|ImagePath|服务启动类型|Service File Name)[:：]\s*([^\s。]+)",
                            msg, re.I)
            if drv:
                target = drv.group(1)[:200]
        elif eid == 104:
            kind = "日志被清空"
        elif eid in (5001, 5010):
            kind = "防护被关闭"
        elif eid == 1102:
            kind = "日志被清空"
        if eid in LOGON_KINDS:
            kind = LOGON_KINDS[eid]
            extra = _logon_fields(msg)
            fields.update(extra)
            account = extra.get("账户") or subject
            subject = account[:60]
            bits = [LOGON_KINDS[eid]]
            if extra.get("登录类型"):
                bits.append(extra["登录类型"])
            if extra.get("来源地址"):
                bits.append("来自 " + extra["来源地址"])
            detail = " · ".join(bits) + (f" · 事件 {eid}" if eid != 4624 else "")
        events.append(Event(dt, NAME, kind, subject, target, detail, fields=fields))
    return events[: ctx.max_items]
