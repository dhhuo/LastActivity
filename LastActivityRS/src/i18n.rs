//! 双语：全局语言开关 + 就地取词。
//!
//! 界面与告警文案都用 `t(中文, English)` 成对写死，
//! 比维护一张“中文 -> 英文”词典更不容易漏词，也不会因为拼接顺序失配。

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_english(value: bool) {
    ENGLISH.store(value, Ordering::Relaxed);
}

pub fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn toggle() -> bool {
    let next = !is_english();
    set_english(next);
    next
}

/// 取当前语言的文案
pub fn t(zh: &'static str, en: &'static str) -> &'static str {
    if is_english() {
        en
    } else {
        zh
    }
}

/// 数据源名称的英文名（侧栏、台账、筛选都用同一套）
pub fn source_en(name: &str) -> &'static str {
    match name {
        "UserAssist" => "UserAssist",
        "最近文档" => "Recent Docs",
        "应用最近文件" => "App Recent Files",
        "资源管理器" => "Explorer",
        "跳转列表" => "Jump Lists",
        "浏览器" => "Browser",
        "下载目录" => "Downloads",
        "回收站" => "Recycle Bin",
        "文件夹痕迹" => "ShellBags",
        "时间线" => "Timeline",
        "事件日志" => "Event Log",
        "计划任务" => "Scheduled Tasks",
        "已安装程序" => "Installed Apps",
        "驱动安装" => "Drivers",
        "系统维护" => "Maintenance",
        "外接设备" => "USB Devices",
        "Prefetch" => "Prefetch",
        "后台活动" => "BAM",
        "脚本历史" => "Script History",
        "告警" => "Alerts",
        _ => "Other",
    }
}

pub fn source_label(name: &str) -> String {
    if is_english() {
        source_en(name).to_string()
    } else {
        name.to_string()
    }
}

pub fn group_label(name: &str) -> String {
    match (name, is_english()) {
        ("用户行为", true) => "User Activity".to_string(),
        ("系统事件", true) => "System Events".to_string(),
        ("设备与系统", true) => "Devices & System".to_string(),
        (other, _) => other.to_string(),
    }
}

/// 行为类型 / 严重度 / 时间精度的英文映射（表格与详情都会用到）
pub fn kind_label(kind: &str) -> String {
    if !is_english() {
        return kind.to_string();
    }
    let text = match kind {
        "程序执行" => "Program run",
        "快捷方式打开" => "Shortcut opened",
        "Shell 对象" => "Shell object",
        "系统会话" => "Session",
        "文档/文件夹访问" => "Document / folder access",
        "最近打开列表" => "Recent list",
        "应用最近文件" => "App recent file",
        "Office 最近文件" => "Office recent file",
        "运行对话框命令" => "Run dialog command",
        "手动输入路径" => "Typed path",
        "搜索关键词" => "Search term",
        "打开/保存对话框" => "Open/Save dialog",
        "跳转列表项目" => "Jump list item",
        "网页访问" => "Web page visited",
        "下载文件" => "File downloaded",
        "文件被删除" => "File deleted",
        "程序安装" => "Program installed",
        "设备接入记录" => "Device connected",
        "后台进程启动" => "Background process started",
        "终端命令历史" => "Shell command history",
        "计划任务注册" => "Task registered",
        "计划任务运行" => "Task ran",
        "计划任务执行" => "Task executed",
        "程序安装/更新" => "Program installed / updated",
        "服务/驱动安装" => "Service / driver installed",
        "系统开关机" => "Power on / off",
        "日志被清空" => "Event log cleared",
        "程序崩溃" => "Application crash",
        "威胁检测" => "Threat detected",
        "电源/时间变更" => "Power / time change",
        "账户登录" => "Account logon",
        "登录成功" => "Logon success",
        "登录失败" => "Logon failure",
        "注销" => "Logoff",
        "用户发起注销" => "User-initiated logoff",
        "服务安装" => "Service installed",
        "防护被关闭" => "Protection disabled",
        "驱动安装" => "Driver installed",
        "更新安装成功" => "Update installed",
        "更新安装失败" => "Update failed",
        "更新开始安装" => "Update install started",
        "更新开始下载" => "Update download started",
        "更新安装开始" => "Update install began",
        "软件安装成功" => "Software installed",
        "软件卸载成功" => "Software uninstalled",
        "磁盘检查完成" => "Disk check finished",
        "磁盘检查发现错误" => "Disk check found errors",
        "磁盘检查已取消" => "Disk check cancelled",
        "磁盘检查已跳过" => "Disk check skipped",
        "磁盘检查" => "Disk check",
        "系统还原点" => "Restore point created",
        "文件夹浏览痕迹" => "Folder browsing trace",
        "卡片已固定" => "Card pinned",
        "打开" => "Open",
        "关闭" => "Close",
        "后台激活" => "Background activation",
        "前台使用" => "Foreground use",
        "后台运行" => "Background run",
        "活动记录" => "Activity record",
        "剪贴板" => "Clipboard",
        "应用通知" => "App notification",
        "高危" => "High",
        "注意" => "Medium",
        "提示" => "Low",
        "告警" => "Alert",
        _ => return kind.to_string(),
    };
    text.to_string()
}

pub fn precision_label(text: &str) -> String {
    if !is_english() {
        return text.to_string();
    }
    match text {
        "仅日期（当日时刻未知）" => "Date only (time of day unknown)".to_string(),
        "近似（注册表键最后写入）" => "Approximate (registry key last write)".to_string(),
        "近似（跳转列表容器最后写入）" => "Approximate (jump list container last write)".to_string(),
        "精确到秒" => "Exact to the second".to_string(),
        other => other.to_string(),
    }
}

pub fn field_label(key: &str) -> String {
    if !is_english() {
        return key.to_string();
    }
    let text = match key {
        "时间" => "Time",
        "时间精度" => "Precision",
        "分组" => "Group",
        "分类" => "Category",
        "来源" => "Source",
        "行为类型" => "Kind",
        "主体" => "Subject",
        "路径 / 目标" => "Path / target",
        "摘要" => "Summary",
        "严重度" => "Severity",
        "规则" => "Rule",
        "判定依据" => "Evidence",
        "处置建议" => "Recommendation",
        "命中条数" => "Hits",
        "日志" => "Log",
        "事件 ID" => "Event ID",
        "提供程序" => "Provider",
        "账户" => "Account",
        "登录类型" => "Logon type",
        "来源地址" => "Source address",
        "认证包" => "Authentication",
        "补丁编号" => "KB",
        "维护类别" => "Maintenance category",
        "任务名" => "Task name",
        "创建者" => "Author",
        "命令" => "Command",
        "参数" => "Arguments",
        "工作目录" => "Working directory",
        "说明" => "Description",
        "状态" => "State",
        "浏览器" => "Browser",
        "配置文件" => "Profile",
        "域名" => "Domain",
        "完整域名" => "Full host",
        "停留时长" => "Dwell time",
        "打开方式" => "Transition",
        "累计访问" => "Visit count",
        "来源页面" => "Referrer",
        "文件大小" => "Size",
        "类别" => "Category",
        "实例 ID" => "Instance ID",
        "序列号" => "Serial",
        "服务名" => "Service",
        "驱动类型" => "Driver type",
        "启动方式" => "Start type",
        "映像路径" => "Image path",
        "注册表位置" => "Registry",
        "原始显示名" => "Raw display name",
        "层级" => "Level",
        "条目类型" => "Item type",
        "来源 hive" => "Hive",
        "上级文件夹" => "Parent folder",
        "所属应用" => "Application",
        "来源文件" => "Source file",
        "记录方式" => "Record type",
        "命令行参数" => "Arguments",
        "应用标识" => "App id",
        "活动类型" => "Activity type",
        "结束时间" => "End time",
        "持续时长" => "Duration",
        "数据库" => "Database",
        "可执行文件" => "Executable",
        "Prefetch 文件" => "Prefetch file",
        "运行时间点数" => "Run timestamps",
        "命令条数" => "Command count",
        "最近命令" => "Latest command",
        "历史文件" => "History file",
        "账户 SID" => "Account SID",
        "完整路径" => "Full path",
        "MRU 序列" => "MRU index",
        "完整命令" => "Full command",
        "路径" => "Path",
        "目录层级" => "Depth",
        "搜索词" => "Search term",
        "文件类型" => "File type",
        "所在目录" => "Folder",
        other => other,
    };
    text.to_string()
}
