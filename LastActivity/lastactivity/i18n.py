"""中英文文案表：界面与导出统一走 tr()，内部数据仍用中文常量。

设计取舍：采集器、过滤、排序、告警规则内部一律继续使用中文值（避免把语言
参数穿进 20 个模块），只在「显示」和「导出」时翻译。翻译表以中文原文为键，
未知字符串原样返回，所以新增文案不会因为漏翻译而报错。

带变量的句子写成模板，键与代码里的字符串完全一致，例如
    tr("共 {n} 条 · {m} 个数据源 · 耗时 {e} 秒").format(n=1, m=2, e=3.0)
"""
from __future__ import annotations

LANG = "zh"                     # "zh" / "en"

EN: dict[str, str] = {
    # ---------------------------------------------------------------- 界面骨架
    "本机活动汇总": "Activity Summary",
    "多数据源活动汇总": "Multi-source activity summary",
    "程序执行 · 网页与下载 · 删除与安装 · 事件日志":
        "Program runs · Web & downloads · Deletions & installs · Event log",
    "准备中": "Preparing",
    "就绪": "Ready",
    "采集中": "Scanning",
    "采集失败": "Scan failed",
    "重新扫描": "Rescan",
    "深色": "Dark",
    "浅色": "Light",
    "中文": "中文",
    "EN": "EN",
    "搜索程序名、路径、域名、参数…（空格分隔多个关键词）":
        "Search program, path, domain, arguments… (space separates keywords)",
    "快捷视图": "Quick views",
    "全部": "All",
    "全部来源": "All sources",
    "全部类型": "All types",
    "全部时间": "All time",
    "最近 24 小时": "Last 24 hours",
    "最近 7 天": "Last 7 days",
    "最近 30 天": "Last 30 days",
    "最近 90 天": "Last 90 days",
    "导出": "Export",
    "导出为 CSV（含细化字段）": "Export as CSV (with detail fields)",
    "导出为 JSON（含时间精度）": "Export as JSON (with time precision)",
    "来源": "Sources",
    "详情": "Details",
    "清空筛选": "Clear filters",
    "类别筛选": "Categories",
    "全选": "All",
    "复制": "Copy",
    "视图": "View",
    "搜索": "Search",
    "日期": "Day",
    "时间": "Time",
    "分组": "Group",
    "告警等级": "Severity",
    "生效中的条件": "Active filters",
    "点这里清除筛选": "Click here to clear filters",
    "当前条件下没有记录": "No records match",
    "近似时间（注册表键最后写入）": "Approximate (registry last write)",
    "精确到秒": "Precise to the second",
    "近似时间": "Approximate time",
    "数据源": "Data sources",
    "按分组查看 · 点击筛选": "Grouped · click to filter",
    "时间分布": "Time distribution",
    "点击柱子只看该时段，再点取消": "Click a bar to filter that period, click again to clear",
    "暂无时间分布": "No time distribution",
    "{h}时": "{h}:00",
    "条数": "Count",
    "耗时": "Elapsed",
    "合计 {total} 条，总耗时 {e}s，其中 {a} 条时间为近似值":
        "Total {total} records, {e}s elapsed, {a} with approximate timestamps",
    "告警 {n} 条（高危 {h}）：": "Alerts: {n} (high {h}):",
    "已写入 {f}（{n} 条）": "Written to {f} ({n} records)",
    "需要管理员权限，已跳过": "Needs administrator privileges, skipped",
    "未发现浏览器历史数据库": "No browser history database found",
    "回收站为空": "Recycle bin is empty",
    "本机无可用记录": "No usable records on this machine",
    "记录为空（可能已被清理或未使用过）":
        "No records (may have been cleared or never used)",
    "时间分布 · 仅看 {d}": "Time distribution · {d} only",
    "正在采集数据源…": "Collecting data sources…",
    "没有采集到记录": "No records collected",
    "当前筛选条件下没有记录": "No records match the current filters",
    "{n} / {m} 条": "{n} / {m} records",
    "字段": "Field",
    "值": "Value",
    "复制详情": "Copy details",
    "复制值": "Copy value",
    "打开": "Open",
    "打开路径": "Open path",
    "打开所在文件夹": "Open containing folder",
    "在浏览器打开链接": "Open link in browser",
    "复制路径 / 目标": "Copy path / target",
    "复制整行": "Copy row",
    "只看这个主体": "Filter by this subject",
    "只看这个来源": "Filter by this source",
    "只看这个类型": "Filter by this type",
    "关于 LastActivity": "About LastActivity",
    "双击打开 · 右键更多操作": "Double-click to open · right-click for more",
    "已复制详情": "Details copied",
    "已按主体筛选：{app}": "Filtered by subject: {app}",
    "已复制到剪贴板": "Copied to clipboard",
    "已复制整行": "Row copied",
    "已复制路径 / 目标": "Path / target copied",
    "无数据": "No data",
    "当前没有可导出的记录。": "There is nothing to export.",
    "导出当前结果": "Export current results",
    "CSV 文件": "CSV files",
    "JSON 文件": "JSON files",
    "导出失败": "Export failed",
    "该记录没有可打开的路径，已复制整行":
        "This record has no openable path; the row was copied instead",
    "该记录的路径 / 目标不是网址": "The path / target is not a URL",
    "目标路径已不存在（可能被删除或已卸载）":
        "The target no longer exists (deleted or uninstalled)",
    "已按主体筛选：{name}": "Filtered by subject: {name}",
    "已导出 {n} 条到 {f}": "Exported {n} records to {f}",
    # ---------------------------------------------------------------- 表头
    "时间": "Time",
    "类型": "Type",
    "主体": "Subject",
    "路径 / 目标": "Path / Target",
    "行为类型": "Action",
    "摘要": "Summary",
    "时间精度": "Time precision",
    "分组": "Group",
    "分类": "Category",
    "提示": "Note",
    "近似时间": "Approximate",
    "该时间来自注册表键最后写入时间，仅供大致参考":
        "Time comes from the registry key's last write time; treat it as approximate",
    # ---------------------------------------------------------------- 状态与汇总
    "正在采集…": "Scanning…",
    "正在采集：{name}（{i}/{total}）": "Scanning: {name} ({i}/{total})",
    "采集失败：{msg}": "Scan failed: {msg}",
    "{n} 条 · {m} 告警": "{n} records · {m} alerts",
    "共 {n} 条 · {m} 个数据源 · 耗时 {e} 秒":
        "{n} records · {m} sources · {e}s",
    " · 最近一次活动 {t}": " · latest activity {t}",
    " · 普通权限（Prefetch / BAM / 安全日志需管理员）":
        " · standard user (Prefetch / BAM / Security log need admin)",
    " · 告警 {n} 条（高危 {h}）": " · {n} alerts ({h} high)",
    "全部记录": "All records",
    # ---------------------------------------------------------------- 分组 / 分类 / 严重度
    "用户行为": "User activity",
    "系统事件": "System events",
    "设备与系统": "Devices & system",
    "运行程序": "Program runs",
    "打开文件": "Files opened",
    "告警": "Alerts",
    "驱动安装": "Driver installs",
    "系统维护": "System maintenance",
    "高危": "High",
    "注意": "Warning",
    "提示级别": "Info",
    # ---------------------------------------------------------------- 数据源
    "UserAssist": "UserAssist",
    "最近文档": "Recent documents",
    "应用最近文件": "App recent files",
    "资源管理器": "Explorer MRU",
    "跳转列表": "Jump lists",
    "浏览器": "Browser",
    "下载目录": "Downloads",
    "回收站": "Recycle bin",
    "文件夹痕迹": "Folder traces",
    "时间线": "Timeline",
    "事件日志": "Event log",
    "计划任务": "Scheduled tasks",
    "已安装程序": "Installed programs",
    "驱动安装源": "Drivers",
    "外接设备": "USB devices",
    "Prefetch": "Prefetch",
    "后台活动": "Background activity",
    "脚本历史": "Shell history",
    # ---------------------------------------------------------------- 行为类型
    "网页访问": "Web visit",
    "文件夹浏览痕迹": "Folder browsing",
    "驱动安装": "Driver install",
    "文件被删除": "File deleted",
    "搜索关键词": "Search query",
    "程序执行": "Program run",
    "设备接入记录": "Device connection",
    "下载文件": "Download",
    "快捷方式打开": "Shortcut opened",
    "跳转列表项目": "Jump list item",
    "电源/时间变更": "Power / time change",
    "系统开关机": "System start / shutdown",
    "打开/保存对话框": "Open / save dialog",
    "设备接入": "Device attached",
    "更新安装失败": "Update install failed",
    "更新安装开始": "Update install started",
    "更新安装成功": "Update install succeeded",
    "安装回滚": "Install rollback",
    "计划任务注册": "Task registered",
    "计划任务执行": "Task run",
    "活动记录": "Activity record",
    "手动输入路径": "Typed path",
    "运行对话框命令": "Run dialog command",
    "下载目录文件": "File in Downloads",
    "服务安装": "Service install",
    "终端命令历史": "Terminal history",
    "程序安装/更新": "Program install / update",
    "服务/驱动安装": "Service / driver install",
    "日志被清空": "Log cleared",
    "防护被关闭": "Protection disabled",
    "检出威胁": "Threat detected",
    "账户登录": "Account logon",
    "登录失败": "Logon failure",
    "登录注销": "Logoff",
    "崩溃": "Crash",
    "内核启动": "Kernel boot",
    "磁盘检查": "Disk check",
    "还原点创建": "Restore point created",
    "后台进程启动": "Background process",
    "已安装程序": "Installed program",
    "系统时间变更": "System time changed",
    # ---------------------------------------------------------------- 精度
    "精确到秒": "Exact to the second",
    "近似（注册表键最后写入）": "Approximate (registry last write)",
    "近似（跳转列表容器最后写入）": "Approximate (jump list container last write)",
    "仅日期（当日时刻未知）": "Date only (time of day unknown)",
    # ---------------------------------------------------------------- 细化字段名
    "浏览器": "Browser",
    "配置文件": "Profile",
    "注册表位置": "Registry",
    "域名": "Domain",
    "完整域名": "Full host",
    "打开方式": "Transition",
    "累计访问": "Visit count",
    "停留时长": "Dwell time",
    "层级": "Depth",
    "条目类型": "Item type",
    "来源 hive": "Hive",
    "上级文件夹": "Parent folder",
    "文件大小": "Size",
    "原始位置": "Original path",
    "所在磁盘": "Volume",
    "记录文件": "Index file",
    "服务名": "Service",
    "驱动类型": "Driver type",
    "启动方式": "Start type",
    "映像路径": "Image path",
    "运行次数": "Run count",
    "记录类型": "Record type",
    "原始名称": "Raw name",
    "原始显示名": "Raw display name",
    "日志": "Log",
    "事件 ID": "Event ID",
    "体系": "Architecture",
    "发布者": "Publisher",
    "版本": "Version",
    "占用空间": "Size on disk",
    "类别": "Class",
    "实例 ID": "Instance ID",
    "状态": "State",
    "序列号": "Serial",
    "来源页面": "Referrer",
    "所属应用": "App",
    "来源文件": "Source file",
    "记录方式": "Recorded by",
    "命令行参数": "Arguments",
    "文件类型": "File type",
    "所在目录": "Directory",
    "维护类别": "Maintenance type",
    "提供程序": "Provider",
    "任务名": "Task",
    "补丁编号": "KB",
    "创建者": "Author",
    "说明": "Description",
    "命令": "Command",
    "应用标识": "App id",
    "活动类型": "Activity type",
    "数据库": "Database",
    "参数": "Arguments",
    "MRU 序列": "MRU position",
    "严重度": "Severity",
    "规则": "Rule",
    "判定依据": "Evidence",
    "处置建议": "Action",
    "命中条数": "Hits",
    "路径": "Path",
    "目录层级": "Path depth",
    "大小": "Size",
    "所在子目录": "Subfolder",
    "完整命令": "Full command",
    "命令条数": "Command count",
    "最近命令": "Recent command",
    "历史文件": "History file",
    "账户": "Account",
    "登录类型": "Logon type",
    "来源地址": "Source address",
    "认证包": "Auth package",
    "账户 SID": "Account SID",
    "完整路径": "Full path",
    "键最后写入": "Key last write",
    "归属": "Owner",
    "更新时间": "Updated",
    # ---------------------------------------------------------------- 告警规则与文案
    "日志被清空": "Log cleared",
    "事件日志被清除": "Event log was cleared",
    "{log} 日志被清空（事件 {eid}）": "The {log} log was cleared (event {eid})",
    "确认是否为运维操作；结合登录记录排查清除者":
        "Confirm whether this was maintenance; check logon records for who did it",
    "防护被关闭": "Protection disabled",
    "Defender 实时防护被关闭": "Defender real-time protection was disabled",
    "Windows Defender 实时保护被关闭": "Windows Defender real-time protection was turned off",
    "确认是谁关闭的；检查是否有后续可疑程序运行":
        "Find out who disabled it; check for suspicious programs run afterwards",
    "检出威胁": "Threat detected",
    "Defender 检出恶意软件": "Defender detected malware",
    "隔离样本并排查来源": "Quarantine the sample and trace its origin",
    "无痕浏览": "Private browsing",
    "浏览器以无痕/隐私模式启动": "Browser started in private / incognito mode",
    "共 {n} 次（{app}）": "{n} times ({app})",
    "跳转列表/命令行含 --incognito / -inprivate":
        "Jump list / command line contains --incognito or -inprivate",
    "无痕模式不留网页历史，注意其前后时段的文件与下载活动":
        "Private mode leaves no history; check file and download activity around it",
    "临时目录运行": "Run from temp folder",
    "程序从临时/下载目录直接执行": "Program executed directly from a temp / download folder",
    "核对文件来源与哈希；临时目录运行的 exe 是常见投递手法":
        "Verify file origin and hash; running exe from temp is a common delivery trick",
    "可疑计划任务": "Suspicious scheduled task",
    "计划任务调用了脚本解释器或下载命令":
        "Scheduled task calls a script interpreter or download command",
    "确认任务来源与创建者；必要时禁用": "Confirm the task's origin and author; disable if needed",
    "可疑驱动": "Suspicious driver",
    "驱动映像不在系统目录": "Driver image is outside the system directory",
    "确认驱动签名与来源": "Verify the driver's signature and origin",
    "暴力破解迹象": "Brute-force signs",
    "多次登录失败": "Multiple failed logons",
    "共 {n} 次登录失败": "{n} failed logons",
    "安全日志 4625 计数": "Security log 4625 count",
    "确认来源地址；必要时锁定账户或断网":
        "Check the source address; lock the account or disconnect if needed",
    "远程登录": "Remote logon",
    "远程桌面登录": "Remote Desktop logon",
    "有人通过远程桌面登录本机": "Someone logged on via Remote Desktop",
    "账户 {a} · 来源 {s}": "Account {a} · from {s}",
    "确认是否为授权运维": "Confirm whether this was authorized administration",
    "集中删除": "Bulk deletion",
    "{day} 集中删除 {n} 个文件": "{n} files deleted on {day}",
    "单日删除量异常偏高": "Unusually many deletions in one day",
    "回收站记录 {n} 条（当天最后一次删除的时间）":
        "{n} recycle-bin records (time of the last deletion that day)",
    "确认是否为清理操作；核对是否有数据被批量销毁":
        "Confirm whether this was cleanup; check whether data was destroyed in bulk",
    "深夜活动": "Late-night activity",
    "{day} 凌晨有 {n} 次程序执行": "{n} program runs in the small hours of {day}",
    "00:00–06:00 出现程序执行": "Program runs between 00:00 and 06:00",
    "{n} 条程序执行记录（显示当天最后一条的时间）":
        "{n} program-run records (showing the last one that day)",
    "确认是否为本人操作或后台更新": "Confirm whether this was you or a background update",
    "外接存储": "External storage",
    "最近 30 天接入 {n} 个移动存储设备":
        "{n} removable storage devices connected in the last 30 days",
    "有 U 盘/移动硬盘接入记录": "USB drive / portable HDD connection recorded",
    "{n} 个不同设备（按名称去重）": "{n} distinct devices (deduplicated by name)",
    "确认设备归属；重点关注接入后是否有大量文件复制":
        "Confirm device ownership; watch for bulk file copies after connection",
    "更新反复失败": "Repeated update failures",
    "{kb} 安装失败 {n} 次": "{kb} failed to install {n} times",
    "同一补丁多次安装未成功": "The same update failed to install repeatedly",
    "{n} 条失败记录": "{n} failure records",
    "可能被策略或第三方安全软件阻止，也可能组件损坏（可查 CBS 日志）":
        "May be blocked by policy or third-party security software, or a damaged component "
        "(check CBS logs)",
    "组件包安装失败": "Component package failures",
    "{n} 个系统组件包安装失败": "{n} system component packages failed to install",
    "CBS 组件包多次安装失败": "CBS component packages failed repeatedly",
    "通常不影响使用；若伴随功能异常可运行 DISM /RestoreHealth":
        "Usually harmless; if features misbehave, run DISM /RestoreHealth",
    # ---------------------------------------------------------------- 关于 / 版权
    "版权所有 © 2026 墨云": "Copyright © 2026 墨云",
    "查看版权与版本": "View copyright and version",
    "本机活动汇总 · 多数据源取证（类 NirSoft LastActivityView）":
        "Activity summary · multi-source forensics (NirSoft LastActivityView style)",
    "作者": "Author",
    "18 个数据源 · 纯 Python 标准库实现":
        "18 data sources · pure Python standard library",
    "全程本机读取，不联网、不上传任何数据":
        "Everything is read locally; no network access, no data upload",
}

# 「提示」既是严重度也是详情面板的备注标签，英文下分别用 Info 与 Note
_EN_SEVERITY = {"高危": "High", "注意": "Warning", "提示": "Info"}


def tr(text: str) -> str:
    """中文 -> 当前语言；未知串原样返回。"""
    if LANG == "en":
        return EN.get(text, text)
    return text


def severity(text: str) -> str:
    return _EN_SEVERITY.get(text, text) if LANG == "en" else text


_REVERSE: dict[str, str] | None = None


def _reverse() -> dict[str, str]:
    """英文显示值 -> 中文内部值。与当前语言无关，切语言时也能回读旧值。"""
    global _REVERSE
    if _REVERSE is None:
        _REVERSE = {}
        for zh, en in EN.items():
            _REVERSE.setdefault(en, zh)
    return _REVERSE


def untr(text: str) -> str:
    """显示值 -> 内部中文值（下拉框回读用）。

    注意：不能按当前语言提前返回。toggle_lang() 会先切语言再回读旧控件里的值，
    此时控件里是旧语言的文案，按 LANG 短路会把 "All time" 当成内部值传下去。
    """
    return _reverse().get(text, text)


def set_lang(code: str) -> None:
    global LANG
    LANG = "en" if code == "en" else "zh"
