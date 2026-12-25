//! Windows 事件日志：计划任务、程序清单、服务安装、开关机、崩溃、登录、设备接入等。
//!
//! 走 Get-WinEvent（只读），一次脚本把所有关心的（日志, 事件 ID）查完；
//! 正文里的字段（账户、登录类型、来源地址）靠正则再抽一层。

use crate::collectors::Ctx;
use crate::model::{Event, GROUP_SYSTEM};
use crate::ps;
use crate::util::is_admin;
use anyhow::Result;
use chrono::NaiveDateTime;
use regex::Regex;
use std::sync::LazyLock;
use std::time::Duration;

pub const NAME: &str = "事件日志";
pub const GROUP: &str = GROUP_SYSTEM;

/// (日志名, 事件 ID, 行为类型, 单类上限, 限定提供程序)
const QUERIES: [(&str, &[i64], &str, usize, Option<&str>); 10] = [
    (
        "Microsoft-Windows-TaskScheduler/Operational",
        &[200, 201],
        "计划任务执行",
        120,
        Some("Microsoft-Windows-TaskScheduler"),
    ),
    (
        "Microsoft-Windows-Application-Experience/Program-Inventory",
        &[903],
        "程序安装/更新",
        120,
        Some("Microsoft-Windows-Application-Experience"),
    ),
    ("System", &[7045], "服务/驱动安装", 30, Some("Service Control Manager")),
    ("System", &[6005, 6006, 1074], "系统开关机", 40, None),
    ("System", &[104], "日志被清空", 10, Some("EventLog")),
    ("Application", &[1000, 1002], "程序崩溃", 40, None),
    (
        "Microsoft-Windows-Windows Defender/Operational",
        &[1116, 1117, 5001, 5010],
        "威胁检测",
        40,
        None,
    ),
    (
        "Microsoft-Windows-Kernel-PnP/Configuration",
        &[400],
        "设备接入",
        25,
        Some("Microsoft-Windows-Kernel-PnP"),
    ),
    ("System", &[1], "电源/时间变更", 40, Some("Microsoft-Windows-Kernel-General")),
    (
        "Security",
        &[4624, 4634, 4647, 4625, 1102],
        "账户登录",
        80,
        Some("Microsoft-Windows-Security-Auditing"),
    ),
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
          t = $_.TimeCreated.ToString('yyyy-MM-dd HH:mm:ss'); k = $q.K; log = $_.LogName; id = $_.Id; m = $msg
        })
      }
  } catch { }
}
if ($out.Count -eq 0) { '[]' } else { $out | ConvertTo-Json -Compress -Depth 3 }
"#;

static LOGON_ACCOUNT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:帐户名|账户名|Account Name)[:：]\s*([^\s,，]+)").unwrap());
static LOGON_TYPE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:登录类型|Logon Type)[:：]\s*(\d+)").unwrap());
static LOGON_IP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:源网络地址|源网络 IP 地址|Source Network Address)[:：]\s*([^\s,，]+)").unwrap()
});
static LOGON_AUTH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:身份验证程序包|Authentication Package)[:：]\s*([^\s,，]+)").unwrap());

static SVC_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"服务名称[:：]\s*([^\s。]+)").unwrap());
static APP_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"错误应用程序名称[:：]\s*([^,，\s]+)|应用程序名[:：]\s*([^,，\s]+)").unwrap()
});
static PROC_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"进程\s*([^\s(]+)").unwrap());
static TASK_START: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("任务计划程序已启动任务\\s*[“\"]?([^”\"。]+)").unwrap()
});
static TASK_END: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("任务计划程序已完成任务\\s*[“\"]?([^”\"。]+)").unwrap()
});
static DEFENDER_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"名称[:：]\s*([^\s。]+)").unwrap());
static PROG_INSTALLED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"程序\s*([^\s]+)\s*已").unwrap());

/// 系统内部组件产生的固定噪音，对“谁在用这台电脑”没有信息量
const NOISE: [&str; 1] = ["Secure Trustlet"];
/// 只有带崩溃特征的 1000/1002 才算“程序崩溃”，其余多为应用自行写入的日志文本
static CRASH_HINT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"错误应用程序|应用程序名|出错应用程序|异常代码|Faulting application|faulting module")
        .unwrap()
});
static DRIVER_HINT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)内核模式驱动程序|文件系统驱动程序|kernel mode driver|file system driver").unwrap()
});
static DRIVER_PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:服务文件名称|ImagePath|服务启动类型|Service File Name)[:：]\s*([^\s。]+)")
        .unwrap()
});

fn logon_type_text(code: &str) -> &'static str {
    match code {
        "2" => "交互式（本机登录）",
        "3" => "网络（共享/远程）",
        "4" => "批处理",
        "5" => "服务",
        "7" => "解锁",
        "8" => "网络明文",
        "9" => "新凭据",
        "10" => "远程桌面",
        "11" => "缓存凭据",
        _ => "其他",
    }
}

fn logon_kind(eid: i64) -> Option<&'static str> {
    match eid {
        4624 => Some("登录成功"),
        4625 => Some("登录失败"),
        4634 => Some("注销"),
        4647 => Some("用户发起注销"),
        _ => None,
    }
}

fn script(days: i64, admin: bool) -> String {
    let items: Vec<String> = QUERIES
        .iter()
        .filter(|(log, ..)| *log != "Security" || admin)
        .map(|(log, ids, kind, cap, provider)| {
            let id_list = ids
                .iter()
                .map(|i| i.to_string())
                .collect::<Vec<String>>()
                .join(",");
            let mut table = format!("@{{LogName='{log}';Id=@({id_list});StartTime=$since");
            if let Some(provider) = provider {
                table.push_str(&format!(";ProviderName='{provider}'"));
            }
            table.push('}');
            format!("[pscustomobject]@{{H={table};K='{kind}';Cap={cap}}}")
        })
        .collect();
    SCRIPT_TEMPLATE
        .replace("__DAYS__", &days.max(1).to_string())
        .replace("__QUERIES__", &items.join(","))
}

fn take(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

fn first_group(caps: &regex::Captures) -> String {
    for i in 1..caps.len() {
        if let Some(m) = caps.get(i) {
            let text = m.as_str();
            if !text.is_empty() {
                return text.to_string();
            }
        }
    }
    String::new()
}

fn subject(event_id: i64, msg: &str) -> String {
    let found = match event_id {
        7045 => Some((&*SVC_NAME, "服务 ")),
        1000 => Some((&*APP_NAME, "")),
        1074 => Some((&*PROC_NAME, "")),
        200 => Some((&*TASK_START, "任务 ")),
        201 => Some((&*TASK_END, "任务 ")),
        1116 => Some((&*DEFENDER_NAME, "威胁 ")),
        903 => Some((&*PROG_INSTALLED, "")),
        _ => None,
    };
    if let Some((pattern, prefix)) = found {
        if let Some(caps) = pattern.captures(msg) {
            let value = first_group(&caps);
            if !value.is_empty() {
                return take(&format!("{prefix}{value}"), 70);
            }
        }
    }
    if msg.starts_with("已配置设备") || msg.starts_with("已启动设备") {
        let tail = msg.split_once("设备").map(|(_, rest)| rest).unwrap_or("");
        return take(tail, 44);
    }
    let head = msg.split('。').next().unwrap_or("");
    let head = if head.is_empty() {
        format!("事件 {event_id}")
    } else {
        head.to_string()
    };
    take(&head, 70)
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let days = if ctx.days > 0 { ctx.days } else { 30 };
    let rows = ps::rows(&script(days, is_admin()), Duration::from_secs(240));
    let mut events = Vec::new();
    for row in rows {
        let dt = NaiveDateTime::parse_from_str(&ps::text_of(&row, "t"), "%Y-%m-%d %H:%M:%S").ok();
        let msg = ps::text_of(&row, "m");
        if NOISE.iter().any(|token| msg.contains(token)) {
            continue;
        }
        let eid = ps::int_of(&row, "id");
        if (eid == 1000 || eid == 1002) && !CRASH_HINT.is_match(&msg) {
            continue;
        }
        if !ctx.keep(dt) {
            continue;
        }
        let log = ps::text_of(&row, "log");
        let mut detail = format!("{log} · 事件 {eid}");
        if !msg.is_empty() {
            detail.push_str(" · ");
            detail.push_str(&take(&msg, 140));
        }
        let mut fields: Vec<(String, String)> = vec![
            ("日志".to_string(), log),
            ("事件 ID".to_string(), eid.to_string()),
        ];
        if !msg.is_empty() {
            let provider = msg.split(' ').next().unwrap_or("");
            if provider.ends_with(':') {
                fields.push(("提供程序".to_string(), provider.trim_end_matches(':').to_string()));
            }
        }

        let mut subject = subject(eid, &msg);
        let mut kind = {
            let k = ps::text_of(&row, "k");
            if k.is_empty() {
                "系统事件".to_string()
            } else {
                k
            }
        };
        let mut target = String::new();
        if eid == 7045 {
            // 7045 里既有内核驱动也有普通服务，按服务类型拆开
            kind = if DRIVER_HINT.is_match(&msg) {
                "驱动安装".to_string()
            } else {
                "服务安装".to_string()
            };
            if let Some(caps) = DRIVER_PATH.captures(&msg) {
                target = take(&caps[1], 200);
            }
        } else if eid == 104 || eid == 1102 {
            kind = "日志被清空".to_string();
        } else if eid == 5001 || eid == 5010 {
            kind = "防护被关闭".to_string();
        }

        if let Some(logon) = logon_kind(eid) {
            kind = logon.to_string();
            let mut account = String::new();
            let mut type_field = String::new();
            let mut source = String::new();
            if let Some(caps) = LOGON_ACCOUNT.captures(&msg) {
                account = take(&caps[1], 60);
                fields.push(("账户".to_string(), account.clone()));
            }
            if let Some(caps) = LOGON_TYPE.captures(&msg) {
                let code = caps[1].to_string();
                type_field = format!("{code} · {}", logon_type_text(&code));
                fields.push(("登录类型".to_string(), type_field.clone()));
            }
            if let Some(caps) = LOGON_IP.captures(&msg) {
                let ip = caps[1].to_string();
                if ip != "-" && ip != "127.0.0.1" && ip != "::1" {
                    source = ip.clone();
                    fields.push(("来源地址".to_string(), ip));
                }
            }
            if let Some(caps) = LOGON_AUTH.captures(&msg) {
                fields.push(("认证包".to_string(), caps[1].to_string()));
            }
            subject = take(
                if account.is_empty() { &subject } else { &account },
                60,
            );
            let mut bits = vec![logon.to_string()];
            if !type_field.is_empty() {
                bits.push(type_field);
            }
            if !source.is_empty() {
                bits.push(format!("来自 {source}"));
            }
            let mut text = bits.join(" · ");
            if eid != 4624 {
                text.push_str(&format!(" · 事件 {eid}"));
            }
            detail = text;
        }

        let mut ev = Event::new(dt, NAME, kind, subject).target(target).detail(detail);
        for (key, value) in fields {
            ev = ev.field(key, value);
        }
        events.push(ev);
    }
    events.truncate(ctx.max_items);
    Ok(events)
}
