//! 计划任务：注册了哪些任务、谁创建、跑什么命令（持久化痕迹里最值得看的一类）。
//!
//! 普通权限读不到 C:\Windows\System32\Tasks 下的 XML，所以走任务计划服务：
//! Get-ScheduledTask 只读，非管理员也能列出全部任务、作者、命令与运行时间。

use crate::collectors::Ctx;
use crate::model::{Event, GROUP_DEVICE};
use crate::ps;
use anyhow::Result;
use chrono::{DateTime, Local, NaiveDateTime, Utc};
use std::time::Duration;

pub const NAME: &str = "计划任务";
pub const GROUP: &str = GROUP_DEVICE;

const SCRIPT: &str = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$ErrorActionPreference = 'SilentlyContinue'
$out = New-Object System.Collections.ArrayList
foreach ($t in (Get-ScheduledTask)) {
  $exec = $null
  try { $exec = $t.Actions | Where-Object { $_.Execute } | Select-Object -First 1 } catch { }
  $date = [string]$t.Date
  $last = ''
  if ($t.LastRunTime -and $t.LastRunTime.Year -gt 1999) { $last = $t.LastRunTime.ToString('yyyy-MM-dd HH:mm:ss') }
  [void]$out.Add([pscustomobject]@{
    name = $t.TaskName
    path = $t.TaskPath
    author = $t.Author
    date = $date
    last = $last
    cmd = $(if ($exec) { [string]$exec.Execute } else { '' })
    args = $(if ($exec) { [string]$exec.Arguments } else { '' })
    dir = $(if ($exec) { [string]$exec.WorkingDirectory } else { '' })
    desc = [string]$t.Description
    state = [string]$t.State
  })
}
if ($out.Count -eq 0) { '[]' } else { $out | ConvertTo-Json -Compress -Depth 4 }
"#;

/// Task.Date 是 ISO 字符串（带 7 位小数），LastRunTime 是标准格式，都要能吃下。
/// 带 Z 的是 UTC，必须先换算成本地，否则整体差 8 小时。
pub fn parse_when(text: &str) -> Option<NaiveDateTime> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let is_utc = text.ends_with('Z');
    let head = text
        .trim_end_matches('Z')
        .split('.')
        .next()
        .unwrap_or("")
        .replace('T', " ");
    for fmt in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M", "%Y-%m-%d"] {
        if let Ok(dt) = NaiveDateTime::parse_from_str(&head, fmt) {
            return Some(if is_utc {
                DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc)
                    .with_timezone(&Local)
                    .naive_local()
            } else {
                dt
            });
        }
    }
    None
}

fn take(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let rows = ps::rows(SCRIPT, Duration::from_secs(120));
    let mut events = Vec::new();
    for row in rows {
        let name = ps::text_of(&row, "name");
        if name.is_empty() {
            continue;
        }
        let path = ps::text_of(&row, "path");
        let full = format!(
            "{}\\{}",
            path.trim_matches('\\'),
            name
        )
        .trim_start_matches('\\')
        .replace('\\', "/");
        let author = ps::text_of(&row, "author");
        let command = ps::text_of(&row, "cmd");
        let arguments = ps::text_of(&row, "args");
        let once = parse_when(&ps::text_of(&row, "date"));
        let last = parse_when(&ps::text_of(&row, "last"));

        let mut fields: Vec<(String, String)> = vec![("任务名".to_string(), full.clone())];
        for (key, value) in [
            ("创建者", author.clone()),
            ("命令", command.clone()),
            ("参数", arguments),
            ("工作目录", ps::text_of(&row, "dir")),
            ("说明", ps::text_of(&row, "desc")),
            ("状态", ps::text_of(&row, "state")),
        ] {
            if !value.is_empty() {
                fields.push((key.to_string(), take(&value, 200)));
            }
        }

        let build = |ev: Event| {
            let mut ev = ev;
            for (key, value) in &fields {
                ev = ev.field(key.clone(), value.clone());
            }
            ev
        };

        if let Some(once) = once {
            if !ctx.keep(Some(once)) {
                continue;
            }
            let who = if author.is_empty() { "未知".to_string() } else { author.clone() };
            let mut detail = format!("由 {who} 注册");
            if !command.is_empty() {
                detail.push_str(&format!(" · {}", take(&command, 60)));
            }
            events.push(build(
                Event::new(Some(once), NAME, "计划任务注册", take(&name, 80))
                    .target(command.clone())
                    .detail(detail),
            ));
        } else if let Some(last) = last {
            if !ctx.keep(Some(last)) {
                continue;
            }
            let who = if author.is_empty() { "未知".to_string() } else { author.clone() };
            let mut detail = format!("{who} 创建 · 最近运行于 {}", last.format("%Y-%m-%d %H:%M"));
            if !command.is_empty() {
                detail.push_str(&format!(" · {}", take(&command, 50)));
            }
            events.push(build(
                Event::new(Some(last), NAME, "计划任务运行", take(&name, 80))
                    .target(command.clone())
                    .detail(detail)
                    .approx(true),
            ));
        }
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
