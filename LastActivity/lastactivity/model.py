"""统一事件模型。

一条记录不只回答“什么时候、谁做了什么”，还带上：
- 时间精度（精确到秒，还是只能到注册表键最后写入时间）
- 所属分组（用户行为 / 系统事件 / 设备与系统）
- 可展开的细化字段（进程、账号、参数、域名、大小、原始位置……）
"""
from __future__ import annotations

import datetime as _dt
from dataclasses import dataclass, field

from . import i18n

T = i18n.tr

GROUP_USER = "用户行为"
GROUP_SYSTEM = "系统事件"
GROUP_DEVICE = "设备与系统"

# 「运行程序」「打开文件」这类横向聚合视图：一个入口看全所有来源里的同类记录。
# 键是视图名，值是归入该视图的行为类型（kind）。
CATEGORIES: dict[str, frozenset[str]] = {
    "运行程序": frozenset({
        "程序执行", "快捷方式打开", "后台进程启动", "计划任务运行",
        "应用被启动", "应用切换到前台", "终端命令历史",
    }),
    "打开文件": frozenset({
        "文档/文件夹访问", "最近打开列表", "Office 最近文件",
        "打开/保存对话框", "跳转列表项目", "手动输入路径", "应用最近文件",
    }),
    "告警": frozenset({"高危", "注意", "提示"}),
    "驱动安装": frozenset({"驱动安装"}),
    "系统维护": frozenset(),
}
CATEGORY_ORDER = ("运行程序", "打开文件", "告警", "驱动安装", "系统维护")

# 按来源直接归类的视图（kind 太多、语义又统一的数据源走这里）
CATEGORY_SOURCES = {"系统维护": "系统维护", "驱动安装": "驱动安装"}


def category_of(kind: str, target: str = "", source: str = "") -> str | None:
    # 跳转列表里既有“打开过的文档”，也有“带参数启动的程序”，按目标是否可执行文件区分
    if kind == "跳转列表项目" and target.strip().lower().endswith((".exe", ".bat", ".cmd", ".com")):
        return "运行程序"
    if source and source in CATEGORY_SOURCES:
        return CATEGORY_SOURCES[source]
    for name in CATEGORY_ORDER:
        if kind in CATEGORIES[name]:
            return name
    return None


@dataclass(slots=True)
class Event:
    time: _dt.datetime | None
    source: str                                     # 数据来源，如 UserAssist
    kind: str                                       # 行为类型，如 程序执行
    name: str                                       # 主体：程序名 / 文件名 / 域名
    target: str = ""                                # 完整路径 / URL
    detail: str = ""                                # 一句话摘要
    approx: bool = False                            # True = 只能近似到“键最后写入”
    date_only: bool = False                         # True = 只精确到日期（如 InstallDate）
    precision_note: str = ""                        # 自定义精度说明（覆盖默认文案）
    group: str = GROUP_USER
    fields: dict[str, str] = field(default_factory=dict)   # 细化字段，界面详情面板逐条展示

    # ---------------------------------------------------------------- 展示
    @property
    def time_text(self) -> str:
        if not self.time:
            return "—"
        if self.date_only:
            return self.time.strftime("%Y-%m-%d") + (" (date)" if i18n.LANG == "en" else "（仅日期）")
        mark = "≈" if self.approx else ""
        return mark + self.time.strftime("%Y-%m-%d %H:%M:%S")

    @property
    def precision_text(self) -> str:
        if self.date_only:
            return T("仅日期（当日时刻未知）")
        if self.precision_note:
            return T(self.precision_note)
        return T("近似（注册表键最后写入）" if self.approx else "精确到秒")

    @property
    def category(self) -> str | None:
        return category_of(self.kind, self.target, self.source)

    @property
    def category_text(self) -> str:
        return T(self.category or "—")

    def as_row(self) -> tuple:
        return (self.time_text, T(self.source), T(self.kind), self.name, self.target, self.detail)

    def as_dict(self) -> dict:
        data = {
            "time": self.time.isoformat(sep=" ", timespec="seconds") if self.time else "",
            "precision": self.precision_text,
            "group": T(self.group),
            "source": T(self.source),
            "kind": T(self.kind),
            "name": self.name,
            "target": self.target,
            "detail": self.detail,
        }
        for key, value in self.fields.items():
            data[f"字段·{T(key)}"] = value
        return data

    def detail_pairs(self) -> list[tuple[str, str]]:
        """详情面板用：基础字段 + 细化字段，扁平有序。"""
        pairs = [
            ("时间", self.time_text),
            ("时间精度", self.precision_text),
            ("分组", T(self.group)),
            ("分类", self.category_text),
            ("来源", T(self.source)),
            ("行为类型", T(self.kind)),
            ("主体", self.name),
            ("路径 / 目标", self.target or "—"),
            ("摘要", self.detail or "—"),
        ]
        pairs = [(T(k), v) for k, v in pairs]
        for k, v in self.fields.items():
            if not v:
                continue
            pairs.append((T(k), T(v) if k in ("规则", "严重度", "维护类别") else v))
        return pairs


@dataclass
class SourceReport:
    """单个数据源的采集结果，用于界面上的“取证台账”。"""

    source: str
    group: str = GROUP_USER
    count: int = 0
    seconds: float = 0.0
    note: str = ""
    ok: bool = True


@dataclass
class ScanResult:
    events: list[Event] = field(default_factory=list)
    reports: list[SourceReport] = field(default_factory=list)
    alerts: list[Event] = field(default_factory=list)      # 由规则引擎派生的告警行
    started: _dt.datetime = field(default_factory=_dt.datetime.now)
    elapsed: float = 0.0

    @property
    def total(self) -> int:
        return len(self.events)

    @property
    def high_alerts(self) -> int:
        return sum(1 for a in self.alerts if a.kind == "高危")
