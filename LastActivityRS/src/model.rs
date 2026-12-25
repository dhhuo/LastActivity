//! 统一事件模型。
//!
//! 一条记录不只回答“什么时候、谁做了什么”，还带上：
//! - 时间精度（精确到秒，还是只能到注册表键最后写入时间）
//! - 所属分组（用户行为 / 系统事件 / 设备与系统）
//! - 可展开的细化字段（进程、账号、参数、域名、大小、原始位置……）

use chrono::{NaiveDateTime, Timelike};
use serde_json::{Map, Value};

pub const GROUP_USER: &str = "用户行为";
pub const GROUP_SYSTEM: &str = "系统事件";
pub const GROUP_DEVICE: &str = "设备与系统";

pub const HIGH: &str = "高危";
pub const MID: &str = "注意";
pub const LOW: &str = "提示";
pub const SOURCE_ALERT: &str = "告警";

pub const CATEGORY_RUN: &str = "运行程序";
pub const CATEGORY_OPEN: &str = "打开文件";
pub const CATEGORY_ALERT: &str = "告警";
pub const CATEGORY_DRIVER: &str = "驱动安装";
pub const CATEGORY_MAINT: &str = "系统维护";
pub const CATEGORY_ORDER: [&str; 5] = [
    CATEGORY_RUN,
    CATEGORY_OPEN,
    CATEGORY_ALERT,
    CATEGORY_DRIVER,
    CATEGORY_MAINT,
];

/// 「运行程序」「打开文件」这类横向聚合视图：一个入口看全所有来源里的同类记录。
pub fn category_of(kind: &str, target: &str, source: &str) -> Option<&'static str> {
    // 跳转列表里既有“打开过的文档”，也有“带参数启动的程序”，按目标是否可执行文件区分
    if kind == "跳转列表项目" {
        let lower = target.trim().to_lowercase();
        if [".exe", ".bat", ".cmd", ".com"].iter().any(|ext| lower.ends_with(ext)) {
            return Some(CATEGORY_RUN);
        }
    }
    match source {
        "系统维护" => return Some(CATEGORY_MAINT),
        "驱动安装" => return Some(CATEGORY_DRIVER),
        _ => {}
    }
    let run = [
        "程序执行",
        "快捷方式打开",
        "后台进程启动",
        "计划任务运行",
        "应用被启动",
        "应用切换到前台",
        "终端命令历史",
    ];
    let open = [
        "应用最近文件",
        "文档/文件夹访问",
        "最近打开列表",
        "Office 最近文件",
        "打开/保存对话框",
        "跳转列表项目",
        "手动输入路径",
    ];
    if run.contains(&kind) {
        return Some(CATEGORY_RUN);
    }
    if open.contains(&kind) {
        return Some(CATEGORY_OPEN);
    }
    if [HIGH, MID, LOW].contains(&kind) {
        return Some(CATEGORY_ALERT);
    }
    None
}

#[derive(Clone, Debug)]
pub struct Event {
    pub time: Option<NaiveDateTime>,
    pub source: &'static str,
    pub kind: String,
    pub name: String,
    pub target: String,
    pub detail: String,
    /// true = 只能近似到“键最后写入”
    pub approx: bool,
    /// true = 只精确到日期（如 InstallDate）
    pub date_only: bool,
    /// 自定义精度说明（覆盖默认文案）
    pub precision_note: String,
    pub group: String,
    /// 细化字段，界面详情面板逐条展示（保持插入顺序）
    pub fields: Vec<(String, String)>,
}

impl Event {
    pub fn new(
        time: Option<NaiveDateTime>,
        source: &'static str,
        kind: impl Into<String>,
        name: impl Into<String>,
    ) -> Self {
        Self {
            time,
            source,
            kind: kind.into(),
            name: name.into(),
            target: String::new(),
            detail: String::new(),
            approx: false,
            date_only: false,
            precision_note: String::new(),
            group: GROUP_USER.to_string(),
            fields: Vec::new(),
        }
    }

    pub fn target(mut self, value: impl Into<String>) -> Self {
        self.target = value.into();
        self
    }

    pub fn detail(mut self, value: impl Into<String>) -> Self {
        self.detail = value.into();
        self
    }

    pub fn group(mut self, value: &str) -> Self {
        self.group = value.to_string();
        self
    }

    pub fn approx(mut self, value: bool) -> Self {
        self.approx = value;
        self
    }

    pub fn date_only(mut self, value: bool) -> Self {
        self.date_only = value;
        self
    }

    pub fn precision_note(mut self, value: impl Into<String>) -> Self {
        self.precision_note = value.into();
        self
    }

    pub fn field(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        let value = value.into();
        if !value.is_empty() {
            self.fields.push((key.into(), value));
        }
        self
    }

    pub fn time_text(&self) -> String {
        let Some(t) = self.time else {
            return "—".to_string();
        };
        if self.date_only {
            return format!("{}（仅日期）", t.format("%Y-%m-%d"));
        }
        let mark = if self.approx { "≈" } else { "" };
        format!("{}{}", mark, t.format("%Y-%m-%d %H:%M:%S"))
    }

    pub fn precision_text(&self) -> String {
        if self.date_only {
            return "仅日期（当日时刻未知）".to_string();
        }
        if !self.precision_note.is_empty() {
            return self.precision_note.clone();
        }
        if self.approx {
            "近似（注册表键最后写入）".to_string()
        } else {
            "精确到秒".to_string()
        }
    }

    pub fn category(&self) -> Option<&'static str> {
        category_of(&self.kind, &self.target, self.source)
    }

    pub fn hour(&self) -> Option<u32> {
        self.time.map(|t| t.hour())
    }

    /// 表格一行：时间 / 来源 / 类型 / 主体 / 路径 / 详情
    pub fn as_row(&self) -> [String; 6] {
        [
            self.time_text(),
            self.source.to_string(),
            self.kind.clone(),
            self.name.clone(),
            self.target.clone(),
            self.detail.clone(),
        ]
    }

    pub fn as_dict(&self) -> Value {
        let mut map = Map::new();
        map.insert(
            "time".into(),
            Value::String(
                self.time
                    .map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string())
                    .unwrap_or_default(),
            ),
        );
        map.insert("precision".into(), Value::String(self.precision_text()));
        map.insert("group".into(), Value::String(self.group.clone()));
        map.insert("source".into(), Value::String(self.source.to_string()));
        map.insert("kind".into(), Value::String(self.kind.clone()));
        map.insert("name".into(), Value::String(self.name.clone()));
        map.insert("target".into(), Value::String(self.target.clone()));
        map.insert("detail".into(), Value::String(self.detail.clone()));
        for (key, value) in &self.fields {
            map.insert(format!("字段·{key}"), Value::String(value.clone()));
        }
        Value::Object(map)
    }

    /// 详情面板用：基础字段 + 细化字段，扁平有序
    pub fn detail_pairs(&self) -> Vec<(String, String)> {
        let mut pairs = vec![
            ("时间".to_string(), self.time_text()),
            ("时间精度".to_string(), self.precision_text()),
            ("分组".to_string(), self.group.clone()),
            ("分类".to_string(), self.category().unwrap_or("—").to_string()),
            ("来源".to_string(), self.source.to_string()),
            ("行为类型".to_string(), self.kind.clone()),
            ("主体".to_string(), self.name.clone()),
            (
                "路径 / 目标".to_string(),
                if self.target.is_empty() {
                    "—".to_string()
                } else {
                    self.target.clone()
                },
            ),
            (
                "摘要".to_string(),
                if self.detail.is_empty() {
                    "—".to_string()
                } else {
                    self.detail.clone()
                },
            ),
        ];
        for (key, value) in &self.fields {
            if value.is_empty() {
                continue;
            }
            pairs.push((key.clone(), value.clone()));
        }
        pairs
    }
}

/// 单个数据源的采集结果，用于界面上的“取证台账”
#[derive(Clone, Debug)]
pub struct SourceReport {
    pub source: &'static str,
    pub group: &'static str,
    pub count: usize,
    pub seconds: f64,
    pub note: String,
    pub ok: bool,
}

impl SourceReport {
    pub fn new(source: &'static str, group: &'static str) -> Self {
        Self {
            source,
            group,
            count: 0,
            seconds: 0.0,
            note: String::new(),
            ok: true,
        }
    }
}

#[derive(Default)]
pub struct ScanResult {
    pub events: Vec<Event>,
    pub reports: Vec<SourceReport>,
    pub alerts: Vec<Event>,
    pub elapsed: f64,
}

impl ScanResult {
    pub fn total(&self) -> usize {
        self.events.len()
    }

    pub fn high_alerts(&self) -> usize {
        self.alerts.iter().filter(|a| a.kind == HIGH).count()
    }
}
