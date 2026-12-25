"""命令行入口：适合脚本化取证、导出 CSV/JSON 或做时间线比对。"""
from __future__ import annotations

import argparse
import csv
import json
import sys
import unicodedata

from . import __author__, __copyright__, __version__, engine, i18n
from .collectors import COLLECTORS


def _pad(text: str, width: int) -> str:
    """按显示宽度补空格（中文算 2 格），否则终端里的表格会歪。"""
    used = sum(2 if unicodedata.east_asian_width(ch) in "WF" else 1 for ch in text)
    return text + " " * max(0, width - used)


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        prog="lastactivity",
        description="汇总本机多数据源的最近活动记录（程序执行、网页与下载、删除与安装、事件日志等）",
    )
    p.add_argument("--days", type=int, default=0, help="只看最近 N 天（默认 0 = 全部）")
    p.add_argument("--source", action="append", default=[], help="只输出指定数据源，可重复")
    p.add_argument("--kind", action="append", default=[], help="只输出指定行为类型，可重复")
    p.add_argument("--view", action="append", default=[],
                   help="快捷视图：运行程序 / 打开文件 / 告警 / 驱动安装 / 系统维护，可重复")
    p.add_argument("--alerts", action="store_true", help="只输出告警（规则引擎派生）")
    p.add_argument("--version", action="version",
                   version=f"LastActivity {__version__} · 作者 {__author__} · {__copyright__}")
    p.add_argument("--grep", help="关键词过滤（空格分隔多个，全部命中才保留）")
    p.add_argument("--csv", metavar="FILE", help="导出 CSV（含时间精度、分组与细化字段）")
    p.add_argument("--json", metavar="FILE", help="导出 JSON")
    p.add_argument("--limit", type=int, default=0, help="最多输出条数")
    p.add_argument("--no-stdout", action="store_true", help="不在终端打印表格")
    p.add_argument("--report", action="store_true", help="打印各数据源采集台账")
    p.add_argument("--list-sources", action="store_true", help="列出全部数据源后退出")
    p.add_argument("--lang", choices=["zh", "en"], default=None,
                   help="输出语言：zh 中文（默认）/ en English")
    return p


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    if args.lang:
        i18n.set_lang(args.lang)
    T = i18n.tr

    if args.list_sources:
        for m in COLLECTORS:
            print(f"{_pad(getattr(m, 'NAME', m.__name__), 12)}"
                  f"{_pad(m.__name__.split('.')[-1], 14)}"
                  f"{_pad(getattr(m, 'GROUP', '用户行为'), 10)}")
        return 0

    result = engine.scan(days=args.days)
    events = result.events
    if args.alerts:
        events = list(result.alerts)
    if args.source:
        wanted = {s.lower() for s in args.source}
        events = [e for e in events if e.source.lower() in wanted or any(w in e.source.lower() for w in wanted)]
    if args.kind:
        wanted_kind = {k.lower() for k in args.kind}
        events = [e for e in events if e.kind.lower() in wanted_kind]
    if args.view:
        wanted_view = {i18n.untr(v) for v in args.view}
        events = [e for e in events if e.category in wanted_view]
    if args.grep:
        tokens = [t.lower() for t in args.grep.split() if t]
        events = [e for e in events
                  if all(t in f"{e.source}{e.kind}{e.name}{e.target}{e.detail}"
                         f"{' '.join(e.fields.values())}".lower() for t in tokens)]
    if args.limit:
        events = events[: args.limit]

    if args.report:
        print(_pad(T("数据源"), 20) + T("条数") + "  " + T("耗时") + "  " + _pad(T("分组"), 10) + T("说明"))
        for r in result.reports:
            print(_pad(T(r.source), 20) + f"{r.count:>5}  {r.seconds:>5.2f}s  "
                  + _pad(T(r.group), 18) + "  " + T(r.note))
        approx = sum(1 for e in result.events if e.approx)
        print(T("合计 {total} 条，总耗时 {e}s，其中 {a} 条时间为近似值").format(total=result.total, e=result.elapsed, a=approx))
        if result.alerts:
            high = sum(1 for a in result.alerts if a.kind == "高危")
            print(T("告警 {n} 条（高危 {h}）：").format(n=len(result.alerts), h=high))
            for a in result.alerts:
                print(f"  [{i18n.severity(a.kind)}] {a.name}" + (f" · {a.detail[:60]}" if a.detail else ""))
        print()

    if args.csv:
        extra: list[str] = []
        for e in events:
            for key in e.fields:
                if key not in extra:
                    extra.append(key)
        with open(args.csv, "w", newline="", encoding="utf-8-sig") as fh:
            writer = csv.writer(fh)
            writer.writerow(["时间", "时间精度", "分类", "分组", "来源", "类型", "主体",
                             "路径 / 目标", "详情"] + extra)
            for e in events:
                row = e.as_row()
                writer.writerow([row[0], e.precision_text, e.category_text or "", T(e.group), row[1],
                                 row[2], row[3], row[4], row[5]]
                                + [e.fields.get(k, "") for k in extra])
        print(T("已写入 {f}（{n} 条）").format(f=args.csv, n=len(events)))

    if args.json:
        with open(args.json, "w", encoding="utf-8") as fh:
            json.dump([e.as_dict() for e in events], fh, ensure_ascii=False, indent=2)
        print(T("已写入 {f}（{n} 条）").format(f=args.json, n=len(events)))

    if not args.no_stdout:
        for e in events:
            row = e.as_row()
            print("  ".join(str(x) for x in (row[0], f"[{row[1]}]", row[2], row[3], row[4][:70])))

    return 0


if __name__ == "__main__":
    sys.exit(main())
