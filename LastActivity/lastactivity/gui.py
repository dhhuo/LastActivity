"""LastActivity 桌面界面。

三条主线：
1. 看得全 —— 左侧按“用户行为 / 系统事件 / 设备与系统”分组的来源树，带条数与耗时；
2. 看得细 —— 右侧详情面板逐条列出细化字段（进程、账号、参数、域名、大小、原始位置）；
3. 看得懂 —— 底部时间轴直方图，点一下就能只看那一天（或那一小时）。

布局响应式：窄屏自动收起侧栏与详情面板、按宽度隐藏次要列，600px 高度也能完整操作。
"""
from __future__ import annotations

import csv
import ctypes
import datetime as _dt
import json
import os
import queue
import subprocess
import threading
import tkinter as tk
import webbrowser
from tkinter import filedialog, font as tkfont, messagebox, ttk

from . import engine
from . import i18n
from . import __author__, __copyright__, __version__
from .i18n import severity as sev_text, tr, untr
from .model import (CATEGORIES, CATEGORY_ORDER, GROUP_DEVICE, GROUP_SYSTEM, GROUP_USER,
                    Event)
from .util import is_admin

# 窄窗口下快捷视图按钮的短标签，避免挤成一条out
CHIP_SHORT = {"运行程序": "程序", "打开文件": "文件", "告警": "告警",
              "驱动安装": "驱动", "系统维护": "维护"}

LIGHT = {
    "bg": "#f4f6fa", "panel": "#ffffff", "ink": "#111827", "muted": "#6b7280",
    "accent": "#1d4ed8", "header": "#0f1b2d", "stripe": "#f7f9fc", "sel": "#dbeafe",
    "head": "#eaeff7", "head_ink": "#334155", "field": "#f1f4fa", "hint": "#9aa4b2",
    "status": "#e9eef7", "status_ink": "#44506b", "chart": "#c7d7ef", "chart_hi": "#1d4ed8",
    "ghost": "#1b2a41", "ghost_ink": "#dbe6f5", "tool": "#e8edf6", "tool_hi": "#d7e0ef",
}
DARK = {
    "bg": "#151a21", "panel": "#1c232d", "ink": "#e6edf7", "muted": "#93a1b5",
    "accent": "#3b82f6", "header": "#0b1119", "stripe": "#212a35", "sel": "#24384f",
    "head": "#243040", "head_ink": "#b9c7da", "field": "#232c37", "hint": "#76839a",
    "status": "#1a212a", "status_ink": "#93a1b5", "chart": "#33445c", "chart_hi": "#60a5fa",
    "ghost": "#243040", "ghost_ink": "#cbd8e8", "tool": "#242e3b", "tool_hi": "#2f3b4b",
}

# (字段, 标题, 宽度, 对齐, 显示所需宽度)
COLUMNS = [
    ("time", "时间", 176, "w", 0),
    ("source", "来源", 88, "center", 500),
    ("kind", "类型", 104, "w", 680),
    ("name", "主体", 232, "w", 0),
    ("target", "路径 / 目标", 300, "w", 840),
    ("detail", "详情", 320, "w", 1020),
]

TIME_RANGES = ["全部时间", "最近 24 小时", "最近 7 天", "最近 30 天", "最近 90 天"]


def _range_index(display: str) -> int:
    """下拉框里的显示值 -> TIME_RANGES 下标；认不出来就当“全部时间”。"""
    try:
        return TIME_RANGES.index(untr(display))
    except ValueError:
        return 0
RANGE_DAYS = {1: 1, 2: 7, 3: 30, 4: 90}
GROUPS = (GROUP_USER, GROUP_SYSTEM, GROUP_DEVICE)


def _enable_dpi_awareness() -> None:
    """让 Tk 直接工作在物理像素上，否则打包成 exe 后窗口尺寸会算错、字发虚。"""
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(1)
        return
    except Exception:
        pass
    try:
        ctypes.windll.user32.SetProcessDPIAware()
    except Exception:
        pass


class ActivityApp(tk.Tk):
    def __init__(self) -> None:
        _enable_dpi_awareness()
        super().__init__()
        self.title(f"LastActivity v{__version__} · {tr('本机活动汇总')}")
        sw, sh = self.winfo_screenwidth(), self.winfo_screenheight()
        w = min(1440, max(520, sw - 40))
        h = min(900, max(560, sh - 90))
        self.geometry(f"{w}x{h}+{max(0, (sw - w) // 2)}+{max(0, (sh - h) // 3)}")
        self.minsize(520, 560)

        self.dark = False
        self.lang = i18n.LANG
        self.palette = dict(LIGHT)
        self.events: list[Event] = []
        self.alerts: list[Event] = []
        self.rows: list[Event] = []
        self._base_total = 0
        self._chips_narrow = None
        self.reports = []
        self.sort_col = "time"
        self.sort_desc = True
        self.active_filter: str | None = None        # None / "g:分组" / "s:来源"
        self.day_filter: _dt.date | None = None
        self.day_bars: list[tuple[_dt.date | int, int, float, float]] = []
        self.sidebar_visible = True
        self.detail_visible = True
        self.side_user_hidden = False
        self.detail_user_hidden = False
        self.detail_forced = False          # 用户手动点开详情后，无论窗口多窄都保留
        self._detail_side = ""
        self._queue: queue.Queue = queue.Queue()
        self._scanning = False
        self._last_width = 0
        self._resize_job: str | None = None
        self._themed: list[tuple[tk.Widget, str]] = []
        self._autofit = True
        self._long_span = False

        self._init_style()
        self._build_header()
        self._build_toolbar()
        self._build_body()
        self._build_status()
        self.bind("<Configure>", self._on_configure)
        self.after(120, self.start_scan)

    # ------------------------------------------------------------------ 主题
    def _reg(self, widget: tk.Widget, role: str) -> tk.Widget:
        self._themed.append((widget, role))
        return widget

    def _init_style(self) -> None:
        p = self.palette
        self.style = ttk.Style(self)
        try:
            self.style.theme_use("clam")
        except tk.TclError:
            pass
        self.font = ("Microsoft YaHei UI", 9)
        self.font_bold = ("Microsoft YaHei UI", 9, "bold")
        s = self.style
        s.configure(".", font=self.font, background=p["bg"], foreground=p["ink"])
        s.configure("TFrame", background=p["bg"])
        s.configure("Panel.TFrame", background=p["panel"])
        s.configure("Head.TFrame", background=p["header"])
        s.configure("TLabel", background=p["bg"], foreground=p["ink"])
        s.configure("Panel.TLabel", background=p["panel"], foreground=p["ink"])
        s.configure("Muted.TLabel", background=p["panel"], foreground=p["muted"],
                    font=("Microsoft YaHei UI", 8))
        s.configure("Title.TLabel", background=p["header"], foreground="#ffffff",
                    font=("Microsoft YaHei UI", 14, "bold"))
        s.configure("Sub.TLabel", background=p["header"], foreground="#8fa2bd",
                    font=("Microsoft YaHei UI", 8))
        s.configure("Accent.TButton", background=p["accent"], foreground="#ffffff",
                    borderwidth=0, padding=(12, 6), font=("Microsoft YaHei UI", 9, "bold"))
        s.map("Accent.TButton", background=[("active", "#1e40af")])
        s.configure("Ghost.TButton", background=p["ghost"], foreground=p["ghost_ink"],
                    borderwidth=0, padding=(10, 6), font=("Microsoft YaHei UI", 9))
        s.map("Ghost.TButton", background=[("active", p["tool_hi"])])
        s.configure("Tool.TButton", background=p["tool"], foreground=p["ink"], borderwidth=0,
                    padding=(9, 5), font=("Microsoft YaHei UI", 9))
        s.map("Tool.TButton", background=[("active", p["tool_hi"])])
        s.configure("Tool.TMenubutton", background=p["tool"], foreground=p["ink"],
                    borderwidth=0, padding=(9, 5), font=("Microsoft YaHei UI", 9))
        s.map("Tool.TMenubutton", background=[("active", p["tool_hi"])])
        s.configure("Chip.TButton", background=p["tool"], foreground=p["ink"], borderwidth=0,
                    padding=(10, 4), font=("Microsoft YaHei UI", 9))
        s.map("Chip.TButton", background=[("active", p["tool_hi"])])
        s.configure("ChipOn.TButton", background=p["accent"], foreground="#ffffff",
                    borderwidth=0, padding=(10, 4), font=("Microsoft YaHei UI", 9, "bold"))
        s.map("ChipOn.TButton", background=[("active", p["accent"])])
        s.configure("TCombobox", padding=3, fieldbackground=p["field"], background=p["tool"],
                    foreground=p["ink"], arrowcolor=p["ink"], selectbackground=p["sel"],
                    selectforeground=p["ink"], bordercolor=p["bg"])
        s.map("TCombobox",
              fieldbackground=[("readonly", p["field"]), ("disabled", p["field"])],
              foreground=[("readonly", p["ink"]), ("disabled", p["muted"])],
              selectbackground=[("readonly", p["sel"])],
              selectforeground=[("readonly", p["ink"])],
              arrowcolor=[("readonly", p["ink"])])
        s.configure("Treeview", background=p["panel"], fieldbackground=p["panel"],
                    foreground=p["ink"], rowheight=25, borderwidth=0, font=self.font)
        s.configure("Treeview.Heading", background=p["head"], foreground=p["head_ink"],
                    font=self.font_bold, relief="flat", padding=(5, 6))
        s.map("Treeview.Heading", background=[("active", p["tool_hi"])])
        s.map("Treeview", background=[("selected", p["sel"])], foreground=[("selected", p["ink"])])
        s.configure("Side.Treeview", background=p["panel"], fieldbackground=p["panel"],
                    foreground=p["ink"], rowheight=24, borderwidth=0, font=("Microsoft YaHei UI", 9))
        s.configure("Detail.Treeview", background=p["panel"], fieldbackground=p["panel"],
                    foreground=p["ink"], rowheight=23, borderwidth=0, font=("Microsoft YaHei UI", 9))
        s.configure("Vertical.TScrollbar", background=p["tool"], troughcolor=p["bg"], borderwidth=0)
        s.configure("Horizontal.TScrollbar", background=p["tool"], troughcolor=p["bg"], borderwidth=0)
        s.configure("Status.TLabel", background=p["status"], foreground=p["status_ink"],
                    font=("Microsoft YaHei UI", 8))

    def _apply_theme(self) -> None:
        p = self.palette
        self._init_style()
        for widget, role in self._themed:
            try:
                if isinstance(widget, (tk.Frame, tk.Canvas)):
                    widget.configure(bg=p[role])
                elif isinstance(widget, tk.Label):
                    widget.configure(bg=p[role], fg=p.get(role + "_ink", p["ink"]))
                elif isinstance(widget, tk.Entry):
                    widget.configure(bg=p["field"], fg=p["ink"], insertbackground=p["ink"])
            except tk.TclError:
                continue
        self.configure(bg=p["bg"])
        self.tree.tag_configure("odd", background=p["stripe"])
        self.tree.tag_configure("even", background=p["panel"])
        self.tree.tag_configure("approx", foreground=p["muted"])
        self._draw_timeline()

    # ------------------------------------------------------------------ 头部
    def _build_header(self) -> None:
        # 不要写死高度：标题 + 副标题两行在 125% 缩放下会被裁掉半行
        head = self._reg(tk.Frame(self, bg=self.palette["header"]), "header")
        head.pack(fill="x")
        self.head = head

        right = tk.Frame(head, bg=self.palette["header"])
        right.pack(side="right", padx=(6, 14), pady=14)

        self.badge = tk.Label(right, text=tr("准备中"), bg=self.palette["ghost"],
                              fg=self.palette["ghost_ink"], font=("Microsoft YaHei UI", 8),
                              padx=8, pady=4)
        self.badge.pack(side="right", padx=(6, 0))
        ttk.Button(right, text=tr("重新扫描"), style="Accent.TButton",
                   command=self.start_scan).pack(side="right")
        self.theme_btn = ttk.Button(right, text=tr("深色"), style="Ghost.TButton",
                                    command=self.toggle_theme)
        self.theme_btn.pack(side="right", padx=(0, 6))
        self.lang_btn = ttk.Button(right, text="EN" if self.lang == "zh" else "中文",
                                   style="Ghost.TButton", command=self.toggle_lang)
        self.lang_btn.pack(side="right", padx=(0, 6))

        left = tk.Frame(head, bg=self.palette["header"])
        left.pack(side="left", fill="x", expand=True, padx=(16, 8), pady=(10, 10))
        title_row = tk.Frame(left, bg=self.palette["header"])
        title_row.pack(anchor="w")
        ttk.Label(title_row, text="LastActivity", style="Title.TLabel").pack(side="left")
        self._reg(tk.Label(title_row, text=f"v{__version__}", bg=self.palette["header"],
                           fg="#7dd3fc", font=("Microsoft YaHei UI", 8)),
                  "header").pack(side="left", padx=(7, 0), pady=(3, 0))
        self._reg(tk.Label(title_row, text="墨云", bg=self.palette["header"],
                           fg="#94a3b8", font=("Microsoft YaHei UI", 8)),
                  "header").pack(side="left", padx=(8, 0), pady=(3, 0))
        self.subtitle = ttk.Label(left, text=tr("多数据源活动汇总"), style="Sub.TLabel")
        self.subtitle.pack(anchor="w")

    # ------------------------------------------------------------------ 工具条
    SEARCH_HINT = "搜索程序名、路径、域名、参数…（空格分隔多个关键词）"

    def _build_toolbar(self) -> None:
        outer = self._reg(tk.Frame(self, bg=self.palette["panel"]), "panel")
        outer.pack(fill="x", padx=10, pady=(8, 0))

        self.search_var = tk.StringVar()
        self.search = tk.Entry(outer, textvariable=self.search_var, relief="flat",
                               font=("Microsoft YaHei UI", 9), highlightthickness=0)
        self.search.pack(fill="x", padx=10, pady=(8, 0), ipady=5)
        self._reg(self.search, "field")
        self.search.insert(0, tr(self.SEARCH_HINT))
        self._placeholder = True
        self.search.bind("<FocusIn>", self._clear_placeholder)
        self.search.bind("<FocusOut>", self._restore_placeholder)
        self.search.bind("<KeyRelease>", lambda _e: self.apply_filters())

        # 快捷视图：把「运行程序」「打开文件」做成独立入口，跨来源聚合
        chips = self._reg(tk.Frame(outer, bg=self.palette["panel"]), "panel")
        chips.pack(fill="x", padx=10, pady=(6, 0))
        tk.Label(chips, text=tr("快捷视图"), bg=self.palette["panel"], fg=self.palette["muted"],
                 font=("Microsoft YaHei UI", 8)).pack(side="left", padx=(0, 8))
        self._chip_btns: dict[str | None, ttk.Button] = {}
        for name in (None,) + CATEGORY_ORDER:
            btn = ttk.Button(chips, text=tr(name or "全部"), style="Chip.TButton",
                             command=lambda n=name: self._select_view(n))
            btn.pack(side="left", padx=(0, 6))
            self._chip_btns[name] = btn
        self._sync_chips()

        bar = self._reg(tk.Frame(outer, bg=self.palette["panel"]), "panel")
        bar.pack(fill="x", padx=10, pady=(6, 7))

        self.source_var = tk.StringVar(value=tr("全部来源"))
        self.source_box = ttk.Combobox(bar, textvariable=self.source_var, state="readonly",
                                       width=11, values=[tr("全部来源")])
        self.source_box.pack(side="left", padx=(0, 6))
        self.source_box.bind("<<ComboboxSelected>>", lambda _e: self._on_combo_source())

        self.range_var = tk.StringVar(value=tr(TIME_RANGES[0]))
        self.range_box = ttk.Combobox(bar, textvariable=self.range_var, state="readonly",
                                      width=8, values=[tr(r) for r in TIME_RANGES])
        self.range_box.pack(side="left", padx=(0, 6))
        self.range_box.bind("<<ComboboxSelected>>", lambda _e: self.start_scan())

        self.kind_var = tk.StringVar(value=tr("全部类型"))
        self.kind_box = ttk.Combobox(bar, textvariable=self.kind_var, state="readonly",
                                     width=9, values=[tr("全部类型")])
        self.kind_box.pack(side="left", padx=(0, 6))
        self.kind_box.bind("<<ComboboxSelected>>", lambda _e: self.apply_filters())

        self.export_btn = ttk.Menubutton(bar, text=tr("导出"), style="Tool.TMenubutton")
        menu = tk.Menu(self.export_btn, tearoff=0, font=("Microsoft YaHei UI", 9))
        menu.add_command(label=tr("导出为 CSV（含细化字段）"), command=lambda: self.export("csv"))
        menu.add_command(label=tr("导出为 JSON（含时间精度）"), command=lambda: self.export("json"))
        self.export_btn["menu"] = menu
        self.export_btn.pack(side="left", padx=(0, 6))

        self.side_btn = ttk.Button(bar, text=tr("来源"), style="Tool.TButton",
                                   command=self.toggle_sidebar)
        self.side_btn.pack(side="left", padx=(0, 6))
        self.detail_btn = ttk.Button(bar, text=tr("详情"), style="Tool.TButton",
                                     command=self.toggle_detail)
        self.detail_btn.pack(side="left")

        self.clear_btn = ttk.Button(bar, text=tr("清空筛选"), style="Tool.TButton",
                                    command=self.clear_filters)
        self.clear_btn.pack(side="right")
        self._clear_packed = True

    def _clear_placeholder(self, _event=None) -> None:
        if self._placeholder:
            self._placeholder = False
            self.search.delete(0, "end")
            self.search.configure(fg=self.palette["ink"])

    def _restore_placeholder(self, _event=None) -> None:
        if not self.search_var.get().strip():
            self._placeholder = True
            self.search.insert(0, tr(self.SEARCH_HINT))
            self.search.configure(fg=self.palette["hint"])

    def toggle_theme(self) -> None:
        self.dark = not self.dark
        self.palette = dict(DARK if self.dark else LIGHT)
        self.theme_btn.configure(text=tr("浅色") if self.dark else tr("深色"))
        self._apply_theme()
        self._sync_chips()

    # ------------------------------------------------------------------ 快捷视图
    def _select_view(self, name: str | None) -> None:
        self.active_filter = None if name is None else f"c:{name}"
        self.source_var.set(tr(name or "全部来源"))
        if name and self.side.exists(f"c:{name}"):
            self.side.selection_set(f"c:{name}")
            self.side.see(f"c:{name}")
        elif not name and self.side.exists("__all__"):
            self.side.selection_set("__all__")
        self._sync_chips()
        self.apply_filters()

    def _sync_chips(self) -> None:
        for name, btn in getattr(self, "_chip_btns", {}).items():
            active = (self.active_filter is None) if name is None else \
                     (self.active_filter == f"c:{name}")
            btn.configure(style="ChipOn.TButton" if active else "Chip.TButton")

    def _refresh_chips(self) -> None:
        counts: dict[str, int] = {}
        for ev in self.events:
            cat = ev.category
            if cat:
                counts[cat] = counts.get(cat, 0) + 1
        counts["告警"] = len(self.alerts)
        narrow = self.winfo_width() < 860
        self._chips_narrow = narrow
        for name, btn in self._chip_btns.items():
            if name is None:
                continue
            label = tr(CHIP_SHORT.get(name, name)) if narrow else tr(name)
            btn.configure(text=f"{label} {counts.get(name, 0)}")
        self._sync_chips()

    # ------------------------------------------------------------------ 主体
    def _build_body(self) -> None:
        self.body = self._reg(tk.Frame(self, bg=self.palette["bg"]), "bg")
        self.body.pack(fill="both", expand=True, padx=10, pady=(8, 6))

        # 左侧来源树
        self.side_card = self._reg(tk.Frame(self.body, bg=self.palette["panel"], width=196), "panel")
        self.side_card.pack(side="left", fill="y")
        self.side_card.pack_propagate(False)
        top = tk.Frame(self.side_card, bg=self.palette["panel"])
        top.pack(fill="x", padx=11, pady=(9, 2))
        self._reg(top, "panel")
        tk.Label(top, text=tr("数据源"), bg=self.palette["panel"], fg=self.palette["ink"],
                 font=("Microsoft YaHei UI", 9, "bold")).pack(side="left")
        hint = tk.Label(self.side_card, text=tr("按分组查看 · 点击筛选"), bg=self.palette["panel"],
                        fg=self.palette["muted"], font=("Microsoft YaHei UI", 8))
        hint.pack(anchor="w", padx=11, pady=(0, 5))
        self._reg(hint, "panel")

        self.side = ttk.Treeview(self.side_card, columns=("n",), show="tree",
                                 style="Side.Treeview", selectmode="browse", height=13)
        self.side.column("#0", width=132, stretch=True)
        self.side.column("n", width=44, anchor="e", stretch=False)
        self.side.pack(fill="both", expand=True, padx=5, pady=(0, 6))
        self.side.bind("<<TreeviewSelect>>", self._on_side_select)

        self.gap = tk.Frame(self.body, bg=self.palette["bg"], width=8)
        self.gap.pack(side="left")
        self._reg(self.gap, "bg")

        # 中间：表格 + 时间轴
        self.table_card = self._reg(tk.Frame(self.body, bg=self.palette["panel"]), "panel")
        self.table_card.pack(side="left", fill="both", expand=True)
        self.table_card.rowconfigure(0, weight=1)
        self.table_card.columnconfigure(0, weight=1)

        self.tree = ttk.Treeview(self.table_card, columns=[c[0] for c in COLUMNS],
                                 show="headings", selectmode="browse")
        for key, title, width, anchor, _min in COLUMNS:
            self.tree.heading(key, text=tr(title), command=lambda k=key: self.sort_by(k))
            self.tree.column(key, width=width, anchor=anchor,
                             stretch=(key in ("name", "target", "detail")), minwidth=54)
        vsb = ttk.Scrollbar(self.table_card, orient="vertical", command=self.tree.yview)
        hsb = ttk.Scrollbar(self.table_card, orient="horizontal", command=self.tree.xview)
        self.tree.configure(yscrollcommand=vsb.set, xscrollcommand=hsb.set)
        self.tree.grid(row=0, column=0, sticky="nsew")
        vsb.grid(row=0, column=1, sticky="ns")
        hsb.grid(row=1, column=0, sticky="ew")
        self.tree.tag_configure("odd", background=self.palette["stripe"])
        self.tree.tag_configure("even", background=self.palette["panel"])
        self.tree.tag_configure("approx", foreground=self.palette["muted"])
        self.tree.bind("<<TreeviewSelect>>", self._on_row_select)
        self.tree.bind("<Double-1>", self._open_selected)
        self.tree.bind("<Button-3>", self._popup)
        self.tree.bind("<Return>", self._open_selected)
        self.tree.bind("<Control-c>", lambda _e: self._copy(False))

        # 时间轴
        chart_box = self._reg(tk.Frame(self.table_card, bg=self.palette["panel"], height=64), "panel")
        chart_box.grid(row=2, column=0, columnspan=2, sticky="ew")
        chart_box.pack_propagate(False)
        chart_head = tk.Frame(chart_box, bg=self.palette["panel"])
        chart_head.pack(fill="x", padx=8, pady=(2, 0))
        self._reg(chart_head, "panel")
        self.chart_title = tk.Label(chart_head, text=tr("时间分布"), bg=self.palette["panel"],
                                    fg=self.palette["muted"], font=("Microsoft YaHei UI", 8))
        self.chart_title.pack(side="left")
        self.chart_note = tk.Label(chart_head, text=tr("点击柱子只看该时段，再点取消"),
                                   bg=self.palette["panel"], fg=self.palette["muted"],
                                   font=("Microsoft YaHei UI", 8))
        self.chart_note.pack(side="right")
        self._reg(self.chart_note, "panel")
        self.chart = tk.Canvas(chart_box, height=40, highlightthickness=0, bd=0)
        self._reg(self.chart, "panel")
        self.chart.pack(fill="both", expand=True, padx=8, pady=(0, 4))
        self.chart.bind("<Button-1>", self._on_chart_click)

        self.empty = tk.Label(self.table_card, text=tr("正在采集数据源…"), bg=self.palette["panel"],
                              fg=self.palette["muted"], font=("Microsoft YaHei UI", 9))
        self._reg(self.empty, "panel")
        self.empty.place(relx=0.5, rely=0.5, anchor="center")

        # 右侧详情
        self.detail_card = self._reg(tk.Frame(self.body, bg=self.palette["panel"], width=300), "panel")
        # 是否显示交给 _apply_layout 决定（默认窄屏不占位，点“详情”再展开）
        self.detail_card.pack_propagate(False)
        self.detail_card.columnconfigure(0, weight=1)
        self.detail_card.rowconfigure(1, weight=1)

        head = tk.Frame(self.detail_card, bg=self.palette["panel"])
        head.grid(row=0, column=0, sticky="ew", padx=11, pady=(9, 4))
        self._reg(head, "panel")
        tk.Label(head, text=tr("详情"), bg=self.palette["panel"], fg=self.palette["ink"],
                 font=("Microsoft YaHei UI", 9, "bold")).pack(side="left")
        self.precision_lbl = tk.Label(head, text="", bg=self.palette["panel"],
                                      fg=self.palette["muted"], font=("Microsoft YaHei UI", 8))
        self.precision_lbl.pack(side="right")
        self._reg(self.precision_lbl, "panel")

        holder = tk.Frame(self.detail_card, bg=self.palette["panel"])
        holder.grid(row=1, column=0, sticky="nsew", padx=(6, 4))
        self._reg(holder, "panel")
        holder.rowconfigure(0, weight=1)
        holder.columnconfigure(0, weight=1)

        self.detail = ttk.Treeview(holder, columns=("k", "v"), show="headings",
                                   style="Detail.Treeview", selectmode="browse")
        self.detail.heading("k", text=tr("字段"))
        self.detail.heading("v", text=tr("值"))
        self.detail.column("k", width=76, anchor="w", stretch=False, minwidth=60)
        self.detail.column("v", width=196, anchor="w", stretch=True, minwidth=90)
        dvsb = ttk.Scrollbar(holder, orient="vertical", command=self.detail.yview)
        self.detail.configure(yscrollcommand=dvsb.set)
        self.detail.grid(row=0, column=0, sticky="nsew")
        dvsb.grid(row=0, column=1, sticky="ns")
        self.detail.bind("<<TreeviewSelect>>", self._on_detail_select)

        self.dbtn = _SmallBar(self, self.detail_card)
        self.dbtn.grid(row=2, column=0, sticky="ew", padx=8, pady=(4, 7))
        self.dbtn.add(tr("复制详情"), lambda: self._copy_detail(False))
        self.dbtn.add(tr("复制值"), lambda: self._copy_detail(True))
        self.dbtn.add(tr("打开"), self._open_selected)

        # 右键菜单
        self.menu = tk.Menu(self, tearoff=0, font=("Microsoft YaHei UI", 9))
        self.menu.add_command(label=tr("打开路径"), command=self._open_selected)
        self.menu.add_command(label=tr("打开所在文件夹"), command=lambda: self._reveal(True))
        self.menu.add_command(label=tr("在浏览器打开链接"), command=self._open_url)
        self.menu.add_separator()
        self.menu.add_command(label=tr("复制路径 / 目标"), command=lambda: self._copy(False))
        self.menu.add_command(label=tr("复制整行"), command=lambda: self._copy(True))
        self.menu.add_command(label=tr("复制详情"), command=lambda: self._copy_detail(False))
        self.menu.add_separator()
        self.menu.add_command(label=tr("只看这个主体"), command=self._filter_subject)
        self.menu.add_command(label=tr("只看这个来源"), command=self._filter_source)
        self.menu.add_command(label=tr("只看这个类型"), command=self._filter_kind)
        self.menu.add_separator()
        self.menu.add_command(label=tr("关于 LastActivity"), command=self.show_about)

    # ------------------------------------------------------------------ 关于
    def show_about(self) -> None:
        messagebox.showinfo(
            tr("关于 LastActivity"),
            f"LastActivity v{__version__}\n"
            + tr("本机活动汇总 · 多数据源取证（类 NirSoft LastActivityView）") + "\n\n"
            + f"{tr('作者')}：{__author__}\n"
            + f"{__copyright__}\n\n"
            + tr("18 个数据源 · 纯 Python 标准库实现") + "\n"
            + tr("全程本机读取，不联网、不上传任何数据"),
            parent=self,
        )

    # ------------------------------------------------------------------ 语言
    def toggle_lang(self) -> None:
        """中英切换：重建界面（文案全部在构建时取词），保留当前数据与筛选。"""
        keep = {
            "filter": self.active_filter,
            "day": self.day_filter,
            "search": "" if self._placeholder else self.search_var.get(),
            "kind": untr(self.kind_var.get()) if hasattr(self, "kind_var") else "全部类型",
            "range": untr(self.range_var.get()) if hasattr(self, "range_var") else TIME_RANGES[0],
        }
        # 先回读旧控件里的值（untr 不再依赖 LANG），再切语言重建界面
        i18n.set_lang("en" if i18n.LANG == "zh" else "zh")
        self.lang = i18n.LANG
        for child in list(self.winfo_children()):
            child.destroy()
        self._themed.clear()
        self._chip_btns = {}
        self.dark = self.dark
        self.palette = dict(DARK if self.dark else LIGHT)
        self._init_style()
        self._build_header()
        self._build_toolbar()
        self._build_body()
        self._build_status()
        self.title(f"LastActivity v{__version__} · {tr('本机活动汇总')}")
        if self.events:
            self._fill_sources()
            self._fill_kinds()
            self.active_filter = keep["filter"]
            self.day_filter = keep["day"]
            if keep["search"]:
                self._placeholder = False
                self.search.delete(0, "end")
                self.search.insert(0, keep["search"])
            if keep["kind"] and keep["kind"] in list(self.kind_box["values"]):
                self.kind_var.set(tr(keep["kind"]))
            if keep["range"]:
                self.range_var.set(tr(keep["range"]))
            if self.active_filter and self.active_filter.startswith("s:"):
                self.source_var.set(tr(self.active_filter[2:]))
            elif self.active_filter and self.active_filter.startswith("c:"):
                self.source_var.set(tr(self.active_filter[2:]))
            elif self.active_filter and self.active_filter.startswith("a:"):
                self.source_var.set(tr("告警"))
            self._sync_chips()
            self.apply_filters()
            self._show_summary()
        else:
            self.empty.configure(text=tr("正在采集数据源…"))
            self.after(120, self.start_scan)

    # ------------------------------------------------------------------ 状态栏
    def _build_status(self) -> None:
        bar = self._reg(tk.Frame(self, bg=self.palette["status"], height=24), "status")
        bar.pack(fill="x", side="bottom")
        bar.pack_propagate(False)
        self.status = ttk.Label(bar, text=tr("就绪"), style="Status.TLabel")
        self.status.pack(side="left", padx=10)
        self.copy_label = ttk.Label(bar, text=f"© 2026 墨云 · v{__version__}", style="Status.TLabel")
        self.copy_label.pack(side="right", padx=(10, 10))
        self.copy_label.bind("<Button-1>", lambda _e: self.show_about())
        try:
            self.copy_label.configure(cursor="hand2")
        except tk.TclError:
            pass
        self.hint = ttk.Label(bar, text=tr("双击打开 · 右键更多操作"), style="Status.TLabel")
        self.hint.pack(side="right", padx=0)

    # ------------------------------------------------------------------ 响应式
    def _on_configure(self, event) -> None:
        if event.widget is not self or event.width == self._last_width:
            return
        self._last_width = event.width
        if self._resize_job:
            self.after_cancel(self._resize_job)
        self._resize_job = self.after(80, self._apply_layout)

    def _apply_layout(self) -> None:
        self._resize_job = None
        width = self.winfo_width()
        show_detail = (self.detail_visible and not self.detail_user_hidden
                       and (width >= 1240 or self.detail_forced))
        # 详情面板占去 300px 后表格会很挤，这时自动收起来源树，把空间让给表格
        side_min = 1240 if show_detail else 940
        show_side = self.sidebar_visible and not self.side_user_hidden and width >= side_min
        if show_side and self.side_card.winfo_manager() != "pack":
            self.side_card.pack(side="left", fill="y", before=self.gap)
            self.gap.pack(side="left", before=self.table_card)
        elif not show_side and self.side_card.winfo_manager() == "pack":
            self.side_card.pack_forget()
            self.gap.pack_forget()
        if show_detail and self.detail_card.winfo_manager() != "pack":
            # 必须在会 expand 的表格之前排进 pack 列表，否则拿不到宽度
            self.detail_card.pack(side="right", fill="y", padx=(8, 0), before=self.table_card)
        if show_detail and width < 1000 and self._detail_side != "bottom":
            # 竖屏/窄窗口时详情改到表格下方，把横向空间全留给表格
            self.detail_card.pack_forget()
            self.detail_card.configure(width=1, height=232)
            self.detail_card.pack(side="bottom", fill="x", pady=(8, 0), before=self.table_card)
            self._detail_side = "bottom"
        elif show_detail and width >= 1000 and self._detail_side != "right":
            self.detail_card.pack_forget()
            self.detail_card.configure(width=300, height=1)
            self.detail_card.pack(side="right", fill="y", padx=(8, 0), before=self.table_card)
            self._detail_side = "right"
        elif not show_detail and self.detail_card.winfo_manager() == "pack":
            self.detail_card.pack_forget()
        visible = [c[0] for c in COLUMNS if width >= c[4]]
        self.tree.configure(displaycolumns=visible)
        if self._autofit:
            self._fit_columns(width)
        narrow = width < 860
        if narrow != getattr(self, "_chips_narrow", None):
            self.after(10, self._refresh_chips)
        if width >= 900 and not self._clear_packed:
            self.clear_btn.pack(side="right")
            self._clear_packed = True
        elif width < 900 and self._clear_packed:
            self.clear_btn.pack_forget()
            self._clear_packed = False
        if width >= 1020:
            self.subtitle.configure(text=tr("程序执行 · 网页与下载 · 删除与安装 · 事件日志"))
        else:
            self.subtitle.configure(text=tr("多数据源活动汇总"))
        self._draw_timeline()

    def toggle_sidebar(self) -> None:
        self.side_user_hidden = not self.side_user_hidden
        self._apply_layout()

    def toggle_detail(self) -> None:
        if self.detail_card.winfo_manager() == "pack":
            self.detail_user_hidden = True
            self.detail_forced = False
        else:
            self.detail_user_hidden = False
            self.detail_forced = True
        self._apply_layout()

    # ------------------------------------------------------------------ 采集
    def start_scan(self) -> None:
        if self._scanning:
            return
        self._scanning = True
        idx = _range_index(self.range_var.get())
        days = RANGE_DAYS.get(idx, 0)
        self.empty.configure(text=tr("正在采集数据源…"))
        self.empty.place(relx=0.5, rely=0.5, anchor="center")
        self.status.configure(text=tr("正在采集…"))
        self.badge.configure(text=tr("采集中"), bg=self.palette["ghost"])
        self.tree.delete(*self.tree.get_children())
        self.day_filter = None
        threading.Thread(target=self._scan_worker, args=(days,), daemon=True).start()
        self.after(100, self._poll_queue)

    def _scan_worker(self, days: int) -> None:
        try:
            result = engine.scan(days=days,
                                 progress=lambda n, i, t: self._queue.put(("progress", n, i, t)))
            self._queue.put(("done", result))
        except Exception as exc:
            self._queue.put(("error", repr(exc)))

    def _poll_queue(self) -> None:
        try:
            while True:
                msg = self._queue.get_nowait()
                if msg[0] == "progress":
                    _, name, i, total = msg
                    self.status.configure(text=tr("正在采集：{name}（{i}/{total}）")
                                          .format(name=tr(name), i=i, total=total))
                    self.badge.configure(text=f"{i}/{total}")
                elif msg[0] == "done":
                    self._on_done(msg[1])
                    return
                elif msg[0] == "error":
                    self._scanning = False
                    self.badge.configure(text=tr("采集失败"), bg="#4a1d1d")
                    self.status.configure(text=tr("采集失败：{msg}").format(msg=msg[1][:120]))
                    return
        except queue.Empty:
            pass
        self.after(100, self._poll_queue)

    def _on_done(self, result) -> None:
        self._scanning = False
        self._result = result
        self.events = result.events
        self.alerts = list(getattr(result, "alerts", []))
        self.reports = result.reports
        self._fill_sources()
        self._fill_kinds()
        self.apply_filters()
        if not self.events:
            self.empty.configure(text=tr("没有采集到记录"))
            self.empty.place(relx=0.5, rely=0.5, anchor="center")
        self._show_summary()
        if self._autofit:
            self.after(80, self._fit_columns)

    def _show_summary(self) -> None:
        """把「N 条 · M 个数据源 · 告警」这类汇总重新画一遍（切语言时也用）。"""
        result = getattr(self, "_result", None)
        if result is None:
            return
        high = sum(1 for a in self.alerts if a.kind == "高危")
        self.badge.configure(
            text=tr("{n} 条 · {m} 告警").format(n=result.total, m=len(self.alerts)),
            bg="#7f1d1d" if high else "#123522")
        newest = next((e for e in result.events if e.time), None)
        tail = tr(" · 最近一次活动 {t}").format(t=f"{newest.time:%m-%d %H:%M}") if newest else ""
        perm = tr(" · 普通权限（Prefetch / BAM / 安全日志需管理员）") if not is_admin() else ""
        alert_text = tr(" · 告警 {n} 条（高危 {h}）").format(
            n=len(self.alerts), h=high) if self.alerts else ""
        self.status.configure(
            text=tr("共 {n} 条 · {m} 个数据源 · 耗时 {e} 秒").format(
                n=result.total, m=len(result.reports), e=result.elapsed)
            + alert_text + tail + perm)

    # ------------------------------------------------------------------ 侧栏
    def _fill_sources(self) -> None:
        counts: dict[str, int] = {}
        for ev in self.events:
            counts[ev.source] = counts.get(ev.source, 0) + 1
        self.side.delete(*self.side.get_children())
        self.side.insert("", "end", iid="__all__", text=tr("全部记录"), values=(len(self.events),))
        cat_counts: dict[str, int] = {}
        for ev in self.events:
            cat = ev.category
            if cat:
                cat_counts[cat] = cat_counts.get(cat, 0) + 1
        cat_counts["告警"] = len(self.alerts)
        cnode = "g:view"
        self.side.insert("", "end", iid=cnode, text=tr("快捷视图"), open=True,
                         values=(sum(cat_counts.values()),))
        for name in CATEGORY_ORDER:
            label = "   " + tr(name)
            if name == "告警":
                label = f"   {tr(name)} {len(self.alerts)}"
            self.side.insert(cnode, "end", iid=f"c:{name}", text=label,
                             values=(cat_counts.get(name, 0),))
            if name == "告警":
                severities: dict[str, int] = {}
                for a in self.alerts:
                    severities[a.kind] = severities.get(a.kind, 0) + 1
                for sev in ("高危", "注意", "提示"):
                    if severities.get(sev):
                        self.side.insert(f"c:{name}", "end", iid=f"a:{sev}",
                                         text="      " + sev_text(sev), values=(severities[sev],))
        by_group: dict[str, list] = {g: [] for g in GROUPS}
        for rep in self.reports:
            by_group.setdefault(rep.group, []).append(rep)
        for group in GROUPS:
            reps = [r for r in by_group.get(group, []) if counts.get(r.source) or not r.ok]
            if not reps:
                continue
            node = f"g:{group}"
            self.side.insert("", "end", iid=node, text=tr(group), open=True,
                             values=(sum(counts.get(r.source, 0) for r in reps),))
            for rep in reps:
                label = tr(rep.source) + ("" if rep.ok else " ⚠")
                self.side.insert(node, "end", iid=f"s:{rep.source}", text="   " + label,
                                 values=(counts.get(rep.source, 0),))
        self.source_box.configure(values=[tr("全部来源")] + [tr(c) for c in CATEGORY_ORDER]
                                  + [tr(r.source) for r in self.reports])
        self._refresh_chips()
        self.side.selection_set("__all__")
        self.active_filter = None
        self.source_var.set(tr("全部来源"))

    def _fill_kinds(self) -> None:
        kinds: dict[str, int] = {}
        for ev in self.events:
            kinds[ev.kind] = kinds.get(ev.kind, 0) + 1
        for al in self.alerts:
            kinds[al.kind] = kinds.get(al.kind, 0) + 1
        ordered = sorted(kinds.items(), key=lambda kv: -kv[1])
        self.kind_box.configure(values=[tr("全部类型")] + [tr(k) for k, _n in ordered])
        self.kind_var.set(tr("全部类型"))

    def _on_side_select(self, _event=None) -> None:
        sel = self.side.selection()
        if not sel:
            return
        iid = sel[0]
        self.active_filter = None if iid == "__all__" else iid
        if iid.startswith("s:"):
            self.source_var.set(tr(iid[2:]))
        elif iid.startswith("a:"):
            self.source_var.set(tr("告警"))
        elif iid.startswith("c:"):
            self.source_var.set(tr(iid[2:]))
        elif iid.startswith("g:view"):
            self.active_filter = None
            self.source_var.set(tr("全部来源"))
        elif iid.startswith("g:"):
            self.source_var.set(tr("全部来源"))
        else:
            self.source_var.set(tr("全部来源"))
        self._sync_chips()
        self.apply_filters()

    def _on_combo_source(self) -> None:
        value = untr(self.source_var.get())
        if value in CATEGORIES:
            self.active_filter = f"c:{value}"
            if self.side.exists(f"c:{value}"):
                self.side.selection_set(f"c:{value}")
                self.side.see(f"c:{value}")
        else:
            self.active_filter = None if value == "全部来源" else f"s:{value}"
            if value != "全部来源" and self.side.exists(f"s:{value}"):
                self.side.selection_set(f"s:{value}")
            elif value == "全部来源":
                self.side.selection_set("__all__")
        self._sync_chips()
        self.apply_filters()

    # ------------------------------------------------------------------ 过滤/排序
    def _since(self):
        idx = _range_index(self.range_var.get())
        return _dt.datetime.now() - _dt.timedelta(days=RANGE_DAYS[idx]) if idx else None

    def apply_filters(self) -> None:
        keyword = "" if self._placeholder else self.search_var.get().strip().lower()
        tokens = [t for t in keyword.split() if t]
        want = self.active_filter
        kind = untr(self.kind_var.get())
        since = self._since()
        self._long_span = self._compute_long_span()

        # 告警视图（c:告警 / a:高危…）看的是规则引擎派生的行，不是原始记录
        in_alerts = bool(want) and (want.startswith("a:")
                                    or (want.startswith("c:") and want[2:] == "告警"))
        base = self.alerts if in_alerts else self.events
        self._base_total = len(base)
        severity = want[2:] if want and want.startswith("a:") else ""

        rows = []
        for ev in base:
            if want:
                if want.startswith("s:") and ev.source != want[2:]:
                    continue
                if want.startswith("g:") and ev.group != want[2:]:
                    continue
                if want.startswith("c:") and ev.category != want[2:]:
                    continue
                if severity and ev.kind != severity:
                    continue
            if kind and kind != "全部类型" and ev.kind != kind:
                continue
            if since and ev.time and ev.time < since:
                continue
            if self.day_filter and ev.time and self._bucket(ev) != self.day_filter:
                continue
            if tokens:
                blob = (f"{ev.source}{ev.kind}{ev.name}{ev.target}{ev.detail}"
                        f"{tr(ev.source)}{tr(ev.kind)}{' '.join(ev.fields.values())}").lower()
                if not all(t in blob for t in tokens):
                    continue
            rows.append(ev)
        rows.sort(key=self._sort_key, reverse=self.sort_desc)
        self.rows = rows
        self._render()

    def clear_filters(self) -> None:
        self.active_filter = None
        self.day_filter = None
        self.source_var.set(tr("全部来源"))
        self.kind_var.set(tr("全部类型"))
        self.range_var.set(tr(TIME_RANGES[0]))
        if self._placeholder:
            pass
        else:
            self.search_var.set("")
        self.side.selection_set("__all__")
        self._sync_chips()
        self.start_scan()

    def _compute_long_span(self) -> bool:
        """事件跨度过大（>150 天）时，时间轴按月分桶，否则按天。"""
        if untr(self.range_var.get()) == "最近 24 小时":
            return False
        stamps = [ev.time for ev in self.events if ev.time]
        if not stamps:
            return False
        return (max(stamps) - min(stamps)).days > 150

    def _sort_key(self, ev: Event):
        if self.sort_col == "time":
            return ev.time.timestamp() if ev.time else -1
        return {"source": ev.source, "kind": ev.kind, "name": ev.name,
                "target": ev.target, "detail": ev.detail}.get(self.sort_col, "")

    def sort_by(self, col: str) -> None:
        if self.sort_col == col:
            self.sort_desc = not self.sort_desc
        else:
            self.sort_col, self.sort_desc = col, col == "time"
        self.apply_filters()

    def _render(self) -> None:
        tree = self.tree
        tree.delete(*tree.get_children())
        for i, ev in enumerate(self.rows):
            tags = ("odd" if i % 2 else "even",)
            if ev.approx:
                tags += ("approx",)
            tree.insert("", "end", values=ev.as_row(), tags=tags)
        for key, title, _w, _a, _m in COLUMNS:
            mark = " ▼" if self.sort_desc else " ▲"
            tree.heading(key, text=tr(title) + (mark if key == self.sort_col else ""))
        if self.rows:
            self.empty.place_forget()
            if not tree.selection():
                first = tree.get_children()
                if first:
                    tree.selection_set(first[0])
                    tree.focus(first[0])
        else:
            self.empty.configure(text=tr("当前筛选条件下没有记录"))
            self.empty.place(relx=0.5, rely=0.5, anchor="center")
        self.hint.configure(text=tr("{n} / {m} 条").format(n=len(self.rows), m=self._base_total))
        self._draw_timeline()

    def _fit_columns(self, width: int | None = None) -> None:
        """按当前可用宽度分配列宽：固定的三列按内容收紧，其余三列平分剩余空间。

        不这么做的话，收起/展开侧栏与详情面板后列宽会错位，出现半截的“路”字。
        """
        width = width or self.winfo_width()
        side = 196 + 8 if self.side_card.winfo_manager() == "pack" else 0
        detail = 308 if (self.detail_card.winfo_manager() == "pack"
                         and self._detail_side == "right") else 0
        available = max(320, width - side - detail - 24)
        visible = [c[0] for c in COLUMNS if width >= c[4]]
        fixed = {"time": 176, "source": 88, "kind": 104}
        flexible = [key for key in visible if key not in fixed]
        used = sum(fixed[key] for key in visible if key in fixed)
        share = max(90, (available - used - 18) // max(1, len(flexible)))
        for key in visible:
            self.tree.column(key, width=fixed.get(key, share))

    # ------------------------------------------------------------------ 时间轴
    def _bucket(self, ev: Event):
        """时间轴分桶：24 小时视图按小时，跨度过大时按月，其余按天。"""
        if not ev.time:
            return None
        if untr(self.range_var.get()) == "最近 24 小时":
            return ev.time.replace(minute=0, second=0, microsecond=0).hour
        if self._long_span:
            return f"{ev.time:%Y-%m}"
        return ev.time.date()

    def _draw_timeline(self) -> None:
        canvas = getattr(self, "chart", None)
        if canvas is None:
            return
        p = self.palette
        canvas.delete("all")
        width = max(120, canvas.winfo_width())
        height = max(30, canvas.winfo_height())
        buckets: dict = {}
        for ev in self.rows:
            key = self._bucket(ev)
            if key is None:
                continue
            buckets[key] = buckets.get(key, 0) + 1
        if not buckets:
            canvas.create_text(width // 2, height // 2, text=tr("暂无时间分布"),
                               fill=p["muted"], font=("Microsoft YaHei UI", 8))
            self.day_bars = []
            return
        keys = sorted(buckets)
        top = max(buckets.values())
        n = len(keys)
        gap = 1 if n > 40 else 2
        slot = max(2.0, (width - 4) / max(1, n))
        bar_h_area = height - 12
        self.day_bars = []
        for i, key in enumerate(keys):
            count = buckets[key]
            x0 = 2 + i * slot
            x1 = x0 + max(1.5, slot - gap)
            # 平方根缩放：极少数高峰不会把其余时段压成一条线
            h = max(3.0, bar_h_area * (count / top) ** 0.5)
            active = (self.day_filter == key)
            color = p["chart_hi"] if active else p["chart"]
            canvas.create_rectangle(x0, height - 2 - h, x1, height - 2, fill=color, outline="")
            self.day_bars.append((key, count, x0, x1))
        label_step = max(1, n // 7)
        last_x = -999
        for i, key in enumerate(keys):
            if i % label_step and i != n - 1:
                continue
            text = self._axis_label(key)
            x = min(max(14, 2 + i * slot + 1), width - 20)
            if x - last_x < 34:                       # 标签太挤就跳过，避免叠字
                continue
            canvas.create_text(x, height - 7, text=text, fill=p["muted"],
                               font=("Microsoft YaHei UI", 7), anchor="s")
            last_x = x
        if self.day_filter:
            self.chart_title.configure(text=tr("时间分布 · 仅看 {d}").format(d=self._day_text(self.day_filter)))
        else:
            self.chart_title.configure(text=tr("时间分布"))

    @staticmethod
    def _axis_label(key) -> str:
        if isinstance(key, int):
            return tr("{h}时").format(h=f"{key:02d}")
        if isinstance(key, str):
            return key[2:].replace("-", "/")          # 2026-12 → 26/12
        return key.strftime("%m-%d")

    @staticmethod
    def _day_text(key) -> str:
        if isinstance(key, int):
            return f"{key:02d}:00–{key:02d}:59"
        if isinstance(key, str):
            return key
        return key.strftime("%Y-%m-%d")

    def _on_chart_click(self, event) -> None:
        for key, _count, x0, x1 in self.day_bars:
            if x0 - 1 <= event.x <= x1 + 1:
                self.day_filter = None if self.day_filter == key else key
                self.apply_filters()
                return
        if self.day_filter is not None:
            self.day_filter = None
            self.apply_filters()

    # ------------------------------------------------------------------ 详情
    def _on_row_select(self, _event=None) -> None:
        ev = self._current()
        self.detail.delete(*self.detail.get_children())
        if not ev:
            self.precision_lbl.configure(text="")
            return
        for key, value in ev.detail_pairs():
            self.detail.insert("", "end", values=(key, value), tags=("pair",))
        self.precision_lbl.configure(text=tr("近似时间") if ev.approx else tr("精确到秒"))
        if ev.approx:
            self.detail.insert("", "end", values=(tr("提示"), tr("该时间来自注册表键最后写入时间，仅供大致参考")))

    def _on_detail_select(self, _event=None) -> None:
        sel = self.detail.selection()
        if sel:
            values = self.detail.item(sel[0], "values")
            self.status.configure(text=f"{values[0]}：{values[1]}")

    def _copy_detail(self, value_only: bool) -> None:
        ev = self._current()
        if not ev:
            return
        if value_only:
            sel = self.detail.selection()
            if not sel:
                return
            text = str(self.detail.item(sel[0], "values")[1])
        else:
            text = "\n".join(f"{k}：{v}" for k, v in ev.detail_pairs())
        self._to_clipboard(text, tr("已复制详情"))

    # ------------------------------------------------------------------ 行操作
    def _current(self) -> Event | None:
        sel = self.tree.selection()
        if not sel:
            return None
        idx = self.tree.index(sel[0])
        return self.rows[idx] if 0 <= idx < len(self.rows) else None

    def _to_clipboard(self, text: str, note: str = "") -> None:
        self.clipboard_clear()
        self.clipboard_append(text)
        self.status.configure(text=note or tr("已复制到剪贴板"))

    def _open_selected(self, _event=None) -> None:
        ev = self._current()
        if not ev:
            return
        path = ev.target
        if path.startswith(("http://", "https://")):
            webbrowser.open(path)
            return
        if not path:
            self._copy(True)
            self.status.configure(text=tr("该记录没有可打开的路径，已复制整行"))
            return
        if os.path.isdir(path):
            subprocess.Popen(["explorer", os.path.normpath(path)])
        elif os.path.isfile(path):
            subprocess.Popen(["explorer", "/select,", os.path.normpath(path)])
        else:
            self._reveal(True)

    def _open_url(self) -> None:
        ev = self._current()
        if ev and ev.target.startswith(("http://", "https://")):
            webbrowser.open(ev.target)
        elif ev:
            self.status.configure(text=tr("该记录的路径 / 目标不是网址"))

    def _reveal(self, quiet: bool = False) -> None:
        ev = self._current()
        if not ev or not ev.target:
            return
        folder = ev.target
        while folder and not os.path.exists(folder):
            parent = os.path.dirname(folder.rstrip("\\"))
            if parent == folder:
                break
            folder = parent
        if folder and os.path.exists(folder):
            subprocess.Popen(["explorer", os.path.normpath(folder)])
        elif not quiet:
            self.status.configure(text=tr("目标路径已不存在（可能被删除或已卸载）"))

    def _copy(self, whole: bool) -> None:
        ev = self._current()
        if not ev:
            return
        text = "  |  ".join(str(x) for x in ev.as_row()) if whole else (ev.target or ev.name)
        self._to_clipboard(text)

    def _popup(self, event) -> None:
        row = self.tree.identify_row(event.y)
        if row:
            self.tree.selection_set(row)
            self.tree.focus(row)
            self._on_row_select()
            self.menu.tk_popup(event.x_root, event.y_root)

    def _filter_subject(self) -> None:
        ev = self._current()
        if not ev:
            return
        self._placeholder = False
        self.search.configure(fg=self.palette["ink"])
        self.search_var.set(ev.name)
        self.apply_filters()
        self.status.configure(text=tr("已按主体筛选：{app}").format(app=ev.name))

    def _filter_source(self) -> None:
        ev = self._current()
        if not ev:
            return
        self.source_var.set(tr(ev.source))
        self.active_filter = f"s:{ev.source}"
        try:
            self.side.selection_set(f"s:{ev.source}")
            self.side.see(f"s:{ev.source}")
        except tk.TclError:
            pass
        self.apply_filters()

    def _filter_kind(self) -> None:
        ev = self._current()
        if not ev:
            return
        self.kind_var.set(tr(ev.kind))
        self.apply_filters()

    # ------------------------------------------------------------------ 导出
    def export(self, kind: str) -> None:
        if not self.rows:
            messagebox.showinfo(tr("无数据"), tr("当前没有可导出的记录。"))
            return
        stamp = _dt.datetime.now().strftime("%Y%m%d_%H%M%S")
        path = filedialog.asksaveasfilename(
            title=tr("导出当前结果"),
            initialfile=f"lastactivity_{stamp}.{kind}",
            defaultextension=f".{kind}",
            filetypes=[(tr("CSV 文件"), "*.csv")] if kind == "csv" else [(tr("JSON 文件"), "*.json")],
        )
        if not path:
            return
        try:
            if kind == "csv":
                extra: list[str] = []
                for ev in self.rows:
                    for key in ev.fields:
                        if key not in extra:
                            extra.append(key)
                with open(path, "w", newline="", encoding="utf-8-sig") as fh:
                    writer = csv.writer(fh)
                    writer.writerow([tr("时间"), tr("时间精度"), tr("分组"), tr("来源"), tr("类型"),
                                     tr("主体"), tr("路径 / 目标"), tr("详情")] + [tr(k) for k in extra])
                    for ev in self.rows:
                        writer.writerow(list(ev.as_row()[:1]) + [ev.precision_text, tr(ev.group)]
                                        + list(ev.as_row()[1:])
                                        + [ev.fields.get(k, "") for k in extra])
            else:
                with open(path, "w", encoding="utf-8") as fh:
                    json.dump([ev.as_dict() for ev in self.rows], fh, ensure_ascii=False, indent=2)
        except OSError as exc:
            messagebox.showerror(tr("导出失败"), str(exc))
            return
        self.status.configure(text=tr("已导出 {n} 条到 {f}").format(n=len(self.rows), f=os.path.basename(path)))


class _SmallBar(tk.Frame):
    """详情面板底部的小按钮条，避免在每个界面里重复摆三四个按钮。"""

    def __init__(self, app: "ActivityApp", parent) -> None:
        super().__init__(parent, bg=app.palette["panel"])
        self.app = app
        app._reg(self, "panel")

    def add(self, text: str, command) -> None:
        btn = tk.Button(self, text=text, command=command, relief="flat", bd=0,
                        bg=self.app.palette["tool"], fg=self.app.palette["ink"],
                        activebackground=self.app.palette["tool_hi"],
                        activeforeground=self.app.palette["ink"],
                        font=("Microsoft YaHei UI", 8), padx=6, pady=2)
        btn.pack(side="left", padx=(0, 4))
        self.app._reg(btn, "tool")


def main() -> None:
    ActivityApp().mainloop()


if __name__ == "__main__":
    main()
