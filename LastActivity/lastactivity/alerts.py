"""告警引擎：把散落的痕迹按规则打分，回答“这台机器哪里不正常”。

不改动原始记录，只在其之上派生一批「告警」行（source=告警，kind=严重度）。
每条告警都保留证据路径与判定依据，可以点回原始记录核对。
"""
from __future__ import annotations

import datetime as _dt
import re
from collections import Counter, defaultdict

from .i18n import tr as T
from .model import GROUP_SYSTEM, Event

HIGH = "高危"
MID = "注意"
LOW = "提示"
SEVERITY_ORDER = {HIGH: 0, MID: 1, LOW: 2}
SOURCE = "告警"

_INCOGNITO = re.compile(r"--incognito|-inprivate|--private-window|--guest", re.I)
_TEMP_HINT = re.compile(r"\\(temp|tmp|downloads|appdata\\local\\temp)\\", re.I)
_TASK_RISKY = re.compile(
    r"powershell|pwsh|mshta|regsvr32|certutil|bitsadmin|curl|wscript|cscript|rundll32"
    r"|cmd(\.exe)?\s*/c|-enc(odedcommand)?\b|invoke-webrequest|downloadstring|frombase64", re.I)
_DRIVER_SUSPECT = re.compile(r"\\(temp|tmp|users\\|downloads|programdata)\\", re.I)


def _alert(when, severity: str, rule: str, name: str, target: str, detail: str,
           evidence: str, advice: str, count: int = 1) -> Event:
    fields = {
        "严重度": severity,
        "规则": rule,
        "判定依据": evidence,
        "处置建议": advice,
        "命中条数": str(count),
    }
    return Event(when, SOURCE, severity, name[:80], target[:200], detail[:220],
                 group=GROUP_SYSTEM, fields=fields)


def _is_run(ev: Event) -> bool:
    return ev.category == "运行程序"


def build(events: list[Event]) -> list[Event]:
    alerts: list[Event] = []
    now = _dt.datetime.now()

    # 1) 审计/事件日志被清空 —— 最典型的“擦痕迹”动作
    for ev in events:
        eid = ev.fields.get("事件 ID")
        if eid in ("1102", "104"):
            log = ev.fields.get("日志", "")
            alerts.append(_alert(
                ev.time, HIGH, T("日志被清空"), T("事件日志被清除"),
                log, T("{log} 日志被清空（事件 {eid}）").format(log=log, eid=eid),
                f"{ev.source} · 事件 {eid}", T("确认是否为运维操作；结合登录记录排查清除者")))

    # 2) Defender 防护被关闭 / 检出威胁
    for ev in events:
        eid = ev.fields.get("事件 ID")
        if eid in ("5001", "5010"):
            alerts.append(_alert(
                ev.time, HIGH, T("防护被关闭"), T("Defender 实时防护被关闭"), "",
                T("Windows Defender 实时保护被关闭"), f"事件 {eid}",
                T("确认是谁关闭的；检查是否有后续可疑程序运行")))
        elif eid in ("1116", "1117"):
            alerts.append(_alert(
                ev.time, HIGH, T("检出威胁"), ev.name or T("Defender 检出恶意软件"),
                ev.target, ev.detail, f"事件 {eid}", T("隔离样本并排查来源")))

    # 3) 无痕 / 隐私窗口
    stealth = [ev for ev in events
               if _INCOGNITO.search(f"{ev.name} {ev.target} {ev.detail}")]
    if stealth:
        stealth.sort(key=lambda e: (e.time is None, -(e.time.timestamp() if e.time else 0)))
        first = stealth[0]
        alerts.append(_alert(
            first.time, MID, T("无痕浏览"), T("浏览器以无痕/隐私模式启动"),
            first.target,
            T("共 {n} 次（{app}）").format(n=len(stealth), app=first.name),
            T("跳转列表/命令行含 --incognito / -inprivate"),
            T("无痕模式不留网页历史，注意其前后时段的文件与下载活动"), len(stealth)))

    # 4) 从临时目录 / 下载目录直接运行的程序
    risky_run = [ev for ev in events if _is_run(ev) and ev.target
                 and ev.target.lower().endswith((".exe", ".scr", ".bat", ".cmd", ".ps1"))
                 and _TEMP_HINT.search(ev.target)]
    for ev in risky_run[:12]:
        sev = HIGH if "\\temp\\" in ev.target.lower() else MID
        alerts.append(_alert(
            ev.time, sev, T("临时目录运行"), ev.name, ev.target,
            T("程序从临时/下载目录直接执行"), ev.target,
            T("核对文件来源与哈希；临时目录运行的 exe 是常见投递手法")))

    # 5) 计划任务里隐藏脚本/远程下载
    for ev in events:
        if ev.source != "计划任务":
            continue
        blob = f"{ev.target} {ev.detail} {' '.join(ev.fields.values())}"
        if _TASK_RISKY.search(blob):
            alerts.append(_alert(
                ev.time, MID, T("可疑计划任务"), ev.name, ev.target,
                T("计划任务调用了脚本解释器或下载命令"), ev.detail or blob[:160],
                T("确认任务来源与创建者；必要时禁用")))

    # 6) 驱动从非系统目录加载
    for ev in events:
        if ev.kind != "驱动安装" or not ev.target:
            continue
        low = ev.target.lower()
        if "system32" in low or "\\windows\\" in low:
            continue
        if not _DRIVER_SUSPECT.search(low):
            continue
        sev = HIGH if re.search(r"\\(temp|tmp)\\", low) else MID
        alerts.append(_alert(
            ev.time, sev, T("可疑驱动"), ev.name, ev.target,
            T("驱动映像不在系统目录"), ev.fields.get("注册表位置", ev.target),
            T("确认驱动签名与来源")))

    # 7) 登录异常：失败多次 / 远程桌面登录
    fails = [ev for ev in events if ev.fields.get("事件 ID") == "4625"]
    if len(fails) >= 3:
        fails.sort(key=lambda e: (e.time is None, -(e.time.timestamp() if e.time else 0)))
        accounts = Counter(ev.fields.get("账户", "?") for ev in fails)
        alerts.append(_alert(
            fails[0].time, HIGH, T("暴力破解迹象"), T("多次登录失败"),
            "、".join(a for a, _n in accounts.most_common(3)),
            T("共 {n} 次登录失败").format(n=len(fails)), T("安全日志 4625 计数"),
            T("确认来源地址；必要时锁定账户或断网"), len(fails)))
    for ev in events:
        if ev.fields.get("事件 ID") == "4624" and ev.fields.get("登录类型", "").startswith("10"):
            alerts.append(_alert(
                ev.time, MID, T("远程登录"), T("远程桌面登录"),
                ev.fields.get("来源地址", ""), T("有人通过远程桌面登录本机"),
                T("账户 {a} · 来源 {s}").format(
                    a=ev.fields.get("账户", "?"),
                    s=ev.fields.get("来源地址", "未知")),
                T("确认是否为授权运维")))

    # 8) 集中删除：同一天删除文件过多（时间取当天最后一次删除，不用合成时间）
    per_day: dict[str, list[Event]] = defaultdict(list)
    for ev in events:
        if ev.kind == "文件被删除" and ev.time:
            per_day[ev.time.strftime("%Y-%m-%d")].append(ev)
    for day, items in sorted(per_day.items(), key=lambda kv: -len(kv[1])):
        count = len(items)
        if count >= 50:
            when = max(e.time for e in items)
            alerts.append(_alert(
                when, MID, T("集中删除"),
                T("{day} 集中删除 {n} 个文件").format(day=day, n=count), "",
                T("单日删除量异常偏高"),
                T("回收站记录 {n} 条（当天最后一次删除的时间）").format(n=count),
                T("确认是否为清理操作；核对是否有数据被批量销毁"), count))

    # 9) 深夜活动（时间取当天最后一条凌晨记录）
    night: dict[str, list[Event]] = defaultdict(list)
    for ev in events:
        if ev.time and _is_run(ev) and 0 <= ev.time.hour < 6:
            night[ev.time.strftime("%Y-%m-%d")].append(ev)
    for day, items in sorted(night.items(), key=lambda kv: -len(kv[1]))[:3]:
        count = len(items)
        when = max(e.time for e in items)
        alerts.append(_alert(
            when, LOW, T("深夜活动"),
            T("{day} 凌晨有 {n} 次程序执行").format(day=day, n=count), "",
            T("00:00–06:00 出现程序执行"),
            T("{n} 条程序执行记录（显示当天最后一条的时间）").format(n=count),
            T("确认是否为本人操作或后台更新"), count))

    # 10) 新接入的移动存储（按设备去重，避免一堆 USB 输入设备刷屏）
    storage: dict[str, Event] = {}
    for ev in events:
        if ev.kind != "设备接入记录" or ev.fields.get("类别") != "USB 存储":
            continue
        if not ev.time or (now - ev.time).days > 30:
            continue
        key = (ev.name or "").strip().lower()
        if key and (key not in storage or ev.time > (storage[key].time or now)):
            storage[key] = ev
    if storage:
        newest = max(storage.values(), key=lambda e: e.time or now)
        names = "、".join(e.name[:26] for e in
                          sorted(storage.values(), key=lambda e: e.time or now, reverse=True)[:3])
        alerts.append(_alert(
            newest.time, LOW, T("外接存储"),
            T("最近 30 天接入 {n} 个移动存储设备").format(n=len(storage)), names,
            T("有 U 盘/移动硬盘接入记录"),
            T("{n} 个不同设备（按名称去重）").format(n=len(storage)),
            T("确认设备归属；重点关注接入后是否有大量文件复制"), len(storage)))

    # 11) 同一补丁反复安装失败（KB 编号逐条列，组件包只汇总一条）
    kb_fails: dict[str, list[Event]] = defaultdict(list)
    pkg_fails: list[Event] = []
    for ev in events:
        if ev.source != "系统维护" or ev.kind != "更新安装失败":
            continue
        key = ev.fields.get("补丁编号") or ev.name
        if re.fullmatch(r"KB\d{6,8}", key or "", re.I):
            kb_fails[key.upper()].append(ev)
        else:
            pkg_fails.append(ev)
    for key, items in sorted(kb_fails.items(), key=lambda kv: -len(kv[1]))[:5]:
        if len(items) < 2:
            continue
        newest = max(items, key=lambda e: e.time or now)
        alerts.append(_alert(
            newest.time, MID, T("更新反复失败"),
            T("{kb} 安装失败 {n} 次").format(kb=key, n=len(items)), key,
            T("同一补丁多次安装未成功"),
            T("{n} 条失败记录").format(n=len(items)),
            T("可能被策略或第三方安全软件阻止，也可能组件损坏（可查 CBS 日志）"), len(items)))
    if len(pkg_fails) >= 5:
        newest = max(pkg_fails, key=lambda e: e.time or now)
        alerts.append(_alert(
            newest.time, LOW, T("组件包安装失败"),
            T("{n} 个系统组件包安装失败").format(n=len(pkg_fails)),
            "", T("CBS 组件包多次安装失败"),
            T("{n} 条失败记录").format(n=len(pkg_fails)),
            T("通常不影响使用；若伴随功能异常可运行 DISM /RestoreHealth"), len(pkg_fails)))

    alerts.sort(key=lambda e: (SEVERITY_ORDER.get(e.kind, 9),
                               -(e.time.timestamp() if e.time else 0)))
    return alerts
