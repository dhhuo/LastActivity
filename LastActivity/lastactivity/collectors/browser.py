"""浏览器痕迹：访问过的网页、搜索词、下载文件（Chrome / Edge / Brave / Firefox 等）。

Chromium 系的 History 是 SQLite：visits + urls + downloads + keyword_search_terms；
Firefox 的 places.sqlite 用 moz_historyvisits（PRTime，微秒）。
数据库在使用中会被锁，所以统一复制到临时目录再只读查询。
"""
from __future__ import annotations

import glob
import os
import shutil
import sqlite3
import tempfile
from urllib.parse import urlsplit

from ..model import GROUP_USER, Event
from ..util import filetime_to_dt, unix_to_dt
from .context import Context

NAME = "浏览器"
GROUP = GROUP_USER

LOCAL = os.environ.get("LOCALAPPDATA", "")
ROAMING = os.environ.get("APPDATA", "")

CHROMIUM = [
    (os.path.join(LOCAL, r"Google\Chrome\User Data"), "Chrome"),
    (os.path.join(LOCAL, r"Microsoft\Edge\User Data"), "Edge"),
    (os.path.join(LOCAL, r"BraveSoftware\Brave-Browser\User Data"), "Brave"),
    (os.path.join(LOCAL, r"Chromium\User Data"), "Chromium"),
    (os.path.join(LOCAL, r"Vivaldi\User Data"), "Vivaldi"),
    (os.path.join(LOCAL, r"Quark\User Data"), "夸克"),
]

TRANSITION = {
    0: "点击链接", 1: "地址栏输入", 2: "书签", 3: "自动跳转子框架",
    4: "手动子框架", 5: "自动生成", 6: "首页/启动页", 7: "表单提交",
    8: "刷新", 9: "搜索结果页", 10: "关键词生成",
}


def _copy_db(src: str) -> str | None:
    tmp = os.path.join(tempfile.gettempdir(), f"la_browser_{os.getpid()}_{abs(hash(src)) % 99999}.db")
    try:
        shutil.copy2(src, tmp)
        for suffix in ("-wal", "-shm"):
            side = src + suffix
            if os.path.exists(side):
                shutil.copy2(side, tmp + suffix)
        return tmp
    except OSError:
        return None


def _cleanup(tmp: str) -> None:
    for path in (tmp, tmp + "-wal", tmp + "-shm"):
        try:
            os.remove(path)
        except OSError:
            pass


def _host(url: str) -> str:
    try:
        return (urlsplit(url).hostname or "").lower()
    except ValueError:
        return ""


def _domain_label(host: str) -> str:
    parts = [p for p in host.split(".") if p]
    if len(parts) >= 2:
        return ".".join(parts[-2:])
    return host


# ---------------------------------------------------------------- Chromium
def _chromium_profile(history: str, browser: str, profile: str, ctx: Context) -> list[Event]:
    events: list[Event] = []
    tmp = _copy_db(history)
    if not tmp:
        return events
    try:
        con = sqlite3.connect(f"file:{tmp}?mode=ro", uri=True)
        con.row_factory = sqlite3.Row
        rows = con.execute(
            "SELECT v.visit_time, v.visit_duration, v.transition, u.url, u.title, u.visit_count "
            "FROM visits v JOIN urls u ON u.id = v.url "
            "ORDER BY v.visit_time DESC LIMIT ?", (320,)
        ).fetchall()
        for row in rows:
            dt = filetime_to_dt((row["visit_time"] or 0) * 10)
            if dt is None or not ctx.keep(dt):
                continue
            url = row["url"] or ""
            host = _host(url)
            title = (row["title"] or "").strip() or url
            trans = TRANSITION.get((row["transition"] or 0) & 0xFF, "")
            fields = {"浏览器": browser, "配置文件": profile, "域名": _domain_label(host) or "—"}
            if row["visit_duration"]:
                fields["停留时长"] = f"{row['visit_duration'] / 1_000_000:.0f} 秒"
            if trans:
                fields["打开方式"] = trans
            if row["visit_count"]:
                fields["累计访问"] = f"{row['visit_count']} 次"
            fields["完整域名"] = host or "—"
            events.append(Event(dt, NAME, "网页访问", title[:90], url, host or url,
                                fields=fields))

        try:
            for row in con.execute(
                "SELECT term, url_id FROM keyword_search_terms ORDER BY url_id DESC LIMIT 120"
            ).fetchall():
                term = (row["term"] or "").strip()
                if not term:
                    continue
                visit = con.execute(
                    "SELECT MAX(visit_time) FROM visits WHERE url = ?", (row["url_id"],)
                ).fetchone()
                dt = filetime_to_dt(((visit[0] if visit else 0) or 0) * 10)
                if not ctx.keep(dt):
                    continue
                events.append(Event(dt, NAME, "搜索关键词", term[:60], "",
                                    f"{browser} 搜索",
                                    fields={"浏览器": browser, "配置文件": profile}))
        except sqlite3.Error:
            pass

        try:
            for row in con.execute(
                "SELECT target_path, tab_url, total_bytes, start_time, state FROM downloads "
                "ORDER BY start_time DESC LIMIT 80"
            ).fetchall():
                dt = filetime_to_dt((row["start_time"] or 0) * 10)
                if dt is None or not ctx.keep(dt):
                    continue
                path = row["target_path"] or ""
                name = os.path.basename(path.replace("/", "\\")) or path
                size = row["total_bytes"] or 0
                fields = {
                    "浏览器": browser, "配置文件": profile,
                    "来源页面": row["tab_url"] or "—",
                    "文件大小": f"{size / 1024 / 1024:.1f} MB" if size else "—",
                    "状态": "已完成" if row["state"] == 1 else "未完成",
                }
                events.append(Event(dt, NAME, "下载文件", name, path,
                                    f"来自 {_domain_label(_host(row['tab_url'] or '')) or '未知站点'}",
                                    fields=fields))
        except sqlite3.Error:
            pass
        con.close()
    except sqlite3.Error:
        pass
    finally:
        _cleanup(tmp)
    return events


def _chromium(ctx: Context) -> list[Event]:
    events: list[Event] = []
    for user_data, browser in CHROMIUM:
        if not os.path.isdir(user_data):
            continue
        profiles = glob.glob(os.path.join(user_data, "*", "History"))
        for history in profiles:
            profile = os.path.basename(os.path.dirname(history))
            events.extend(_chromium_profile(history, browser, profile, ctx))
    return events


# ---------------------------------------------------------------- Firefox
def _firefox(ctx: Context) -> list[Event]:
    events: list[Event] = []
    base = os.path.join(ROAMING, "Mozilla", "Firefox", "Profiles")
    for places in glob.glob(os.path.join(base, "*", "places.sqlite")):
        profile = os.path.basename(os.path.dirname(places))
        tmp = _copy_db(places)
        if not tmp:
            continue
        try:
            con = sqlite3.connect(f"file:{tmp}?mode=ro", uri=True)
            con.row_factory = sqlite3.Row
            rows = con.execute(
                "SELECT v.visit_date, p.url, p.title, p.visit_count "
                "FROM moz_historyvisits v JOIN moz_places p ON p.id = v.place_id "
                "ORDER BY v.visit_date DESC LIMIT 320"
            ).fetchall()
            for row in rows:
                dt = unix_to_dt((row["visit_date"] or 0) / 1_000_000)
                if dt is None or not ctx.keep(dt):
                    continue
                url = row["url"] or ""
                host = _host(url)
                title = (row["title"] or "").strip() or url
                events.append(Event(dt, NAME, "网页访问", title[:90], url, host or url,
                                    fields={"浏览器": "Firefox", "配置文件": profile,
                                            "域名": _domain_label(host) or "—",
                                            "累计访问": f"{row['visit_count'] or 1} 次"}))
            con.close()
        except sqlite3.Error:
            pass
        finally:
            _cleanup(tmp)
    return events


def collect(ctx: Context) -> list[Event]:
    events = _chromium(ctx) + _firefox(ctx)
    events.sort(key=lambda e: (e.time is None, -(e.time.timestamp() if e.time else 0)))
    return events[: ctx.max_items]
