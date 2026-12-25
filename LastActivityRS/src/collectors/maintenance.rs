//! 系统维护事件：Windows 更新、补丁安装、软件安装/卸载、磁盘检查、系统还原点。
//!
//! 这些不是“谁在用电脑”，而是“这台机器被谁维护过、动过什么”，
//! 排查“某天之后开始不对劲”时非常关键。

use crate::collectors::Ctx;
use crate::model::{Event, GROUP_DEVICE};
use crate::ps;
use anyhow::Result;
use chrono::NaiveDateTime;
use regex::Regex;
use std::sync::LazyLock;
use std::time::Duration;

pub const NAME: &str = "系统维护";
pub const GROUP: &str = GROUP_DEVICE;

/// (日志名, 事件 ID 列表, 单类上限, 限定提供程序)
/// 注意：这里和 Python 版逐条对应，顺序决定脚本里的查询顺序。
const QUERIES: [(&str, &[i64], usize, Option<&str>); 6] = [
    (
        "Microsoft-Windows-WindowsUpdateClient/Operational",
        &[19, 20, 43, 44],
        60,
        Some("Microsoft-Windows-WindowsUpdateClient"),
    ),
    ("Setup", &[1, 2, 3], 30, None),
    ("Application", &[11707, 11724, 1033, 1034], 60, Some("MsiInstaller")),
    ("System", &[26212, 26213, 26214, 26226], 20, None),
    ("Application", &[1001], 10, Some("Microsoft-Windows-Wininit")),
    ("System", &[8194], 10, None),
];

const SCRIPT_TEMPLATE: &str = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$ErrorActionPreference = 'SilentlyContinue'
$since = (Get-Date).AddDays(-__DAYS__)
$out = New-Object System.Collections.ArrayList
foreach ($q in @(__QUERIES__)) {
  try {
    Get-WinEvent -FilterHashtable $q.H -MaxEvents $q.Cap |
      ForEach-Object {
        $msg = ''
        try { $msg = $_.Message } catch { $msg = $_.ProviderName }
        if ($msg) { $msg = ($msg -replace "\s+", ' ') }
        [void]$out.Add([pscustomobject]@{
          t = $_.TimeCreated.ToString('yyyy-MM-dd HH:mm:ss'); log = $_.LogName
          id = $_.Id; m = $msg; p = $_.ProviderName
        })
      }
  } catch { }
}
if ($out.Count -eq 0) { '[]' } else { $out | ConvertTo-Json -Compress -Depth 3 }
"#;

static KB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(KB\d{6,8})").unwrap());
static UPDATE_TITLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:更新|更新程序|Update)[:：]?\s*([^;；。]{3,60}?)\s*(?:\(|$)").unwrap()
});
static MSI_PRODUCT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:产品|Product)[:：]\s*([^。;；]{2,60})").unwrap());
static RESTORE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:还原点|restore point)[:：]?\s*([^。;；]{0,50})").unwrap()
});

fn script(days: i64) -> String {
    let items: Vec<String> = QUERIES
        .iter()
        .map(|(log, ids, cap, provider)| {
            let id_list = ids
                .iter()
                .map(|i| i.to_string())
                .collect::<Vec<String>>()
                .join(",");
            let mut table = format!(
                "@{{LogName='{log}';Id=@({id_list});StartTime=$since"
            );
            if let Some(provider) = provider {
                table.push_str(&format!(";ProviderName='{provider}'"));
            }
            table.push('}');
            format!("[pscustomobject]@{{H={table};Cap={cap}}}")
        })
        .collect();
    SCRIPT_TEMPLATE
        .replace("__DAYS__", &days.max(1).to_string())
        .replace("__QUERIES__", &items.join(","))
}

fn update_kind(eid: i64) -> Option<&'static str> {
    match eid {
        19 | 3 => Some("更新安装成功"),
        20 | 2 => Some("更新安装失败"),
        43 => Some("更新开始安装"),
        44 => Some("更新开始下载"),
        1 => Some("更新安装开始"),
        _ => None,
    }
}

fn msi_kind(eid: i64) -> Option<&'static str> {
    match eid {
        11707 | 1033 => Some("软件安装成功"),
        11724 | 1034 => Some("软件卸载成功"),
        _ => None,
    }
}

fn disk_kind(eid: i64) -> Option<&'static str> {
    match eid {
        26212 => Some("磁盘检查完成"),
        26213 => Some("磁盘检查发现错误"),
        26214 => Some("磁盘检查已取消"),
        26226 => Some("磁盘检查已跳过"),
        1001 => Some("磁盘检查"),
        _ => None,
    }
}

fn take(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

/// 返回（行为类型, 主体）
fn subject(eid: i64, msg: &str) -> (String, String) {
    if let Some(kind) = update_kind(eid) {
        if let Some(m) = KB.captures(msg) {
            return (kind.to_string(), m[1].to_uppercase());
        }
        if let Some(m) = UPDATE_TITLE.captures(msg) {
            return (kind.to_string(), take(m[1].trim(), 60));
        }
        let fallback = if msg.is_empty() {
            format!("更新事件 {eid}")
        } else {
            take(msg, 50)
        };
        return (kind.to_string(), fallback);
    }
    if let Some(kind) = msi_kind(eid) {
        let who = match MSI_PRODUCT.captures(msg) {
            Some(m) => take(m[1].trim(), 60),
            None => take(msg, 50),
        };
        return (kind.to_string(), who);
    }
    if let Some(kind) = disk_kind(eid) {
        return (
            kind.to_string(),
            if msg.is_empty() {
                "磁盘检查".to_string()
            } else {
                take(msg, 60)
            },
        );
    }
    if eid == 8194 {
        if let Some(m) = RESTORE.captures(msg) {
            let title = m[1].trim();
            if !title.is_empty() {
                return ("系统还原点".to_string(), take(title, 50));
            }
        }
        return ("系统还原点".to_string(), "创建了还原点".to_string());
    }
    (format!("维护事件 {eid}"), take(msg, 60))
}

fn category_of(eid: i64) -> &'static str {
    if update_kind(eid).is_some() {
        "Windows 更新"
    } else if msi_kind(eid).is_some() {
        "软件安装/卸载"
    } else if disk_kind(eid).is_some() {
        "磁盘检查"
    } else if eid == 8194 {
        "系统还原"
    } else {
        "其他维护"
    }
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let days = if ctx.days > 0 { ctx.days } else { 60 };
    let rows = ps::rows(&script(days), Duration::from_secs(180));
    let mut events = Vec::new();
    for row in rows {
        let dt = NaiveDateTime::parse_from_str(&ps::text_of(&row, "t"), "%Y-%m-%d %H:%M:%S").ok();
        if !ctx.keep(dt) {
            continue;
        }
        let eid = ps::int_of(&row, "id");
        let msg = ps::text_of(&row, "m");
        let (kind, who) = subject(eid, &msg);
        let mut fields = vec![
            ("日志".to_string(), ps::text_of(&row, "log")),
            ("事件 ID".to_string(), eid.to_string()),
            ("维护类别".to_string(), category_of(eid).to_string()),
            ("提供程序".to_string(), ps::text_of(&row, "p")),
        ];
        if let Some(m) = KB.captures(&msg) {
            fields.push(("补丁编号".to_string(), m[1].to_uppercase()));
        }
        let mut ev = Event::new(dt, NAME, kind, who).detail(take(&msg, 160));
        for (key, value) in fields {
            ev = ev.field(key, value);
        }
        events.push(ev);
    }
    events.sort_by(|a, b| match (a.time, b.time) {
        (Some(x), Some(y)) => y.cmp(&x),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    events.truncate(ctx.max_items);
    Ok(events)
}
