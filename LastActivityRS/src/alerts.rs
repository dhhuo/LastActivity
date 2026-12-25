//! 告警引擎：把散落的痕迹按规则打分，回答“这台机器哪里不正常”。
//!
//! 不改动原始记录，只在其之上派生一批「告警」行（source=告警，kind=严重度）。
//! 每条告警都保留证据路径与判定依据，可以点回原始记录核对。

use crate::i18n::{is_english, t};
use crate::model::{Event, GROUP_SYSTEM, HIGH, LOW, MID, SOURCE_ALERT};
use chrono::{Duration, Local, NaiveDateTime, Timelike};
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

static INCOGNITO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)--incognito|-inprivate|--private-window|--guest").unwrap());
static TEMP_HINT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\\(temp|tmp|downloads|appdata\\local\\temp)\\").unwrap()
});
static TASK_RISKY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)powershell|pwsh|mshta|regsvr32|certutil|bitsadmin|curl|wscript|cscript|rundll32|cmd(\.exe)?\s*/c|-enc(odedcommand)?\b|invoke-webrequest|downloadstring|frombase64",
    )
    .unwrap()
});
static DRIVER_SUSPECT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\\(temp|tmp|users\\|downloads|programdata)\\").unwrap());
static TEMP_DIR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\\(temp|tmp)\\").unwrap());
static KB_FULL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^KB\d{6,8}$").unwrap());

fn severity_order(kind: &str) -> u8 {
    match kind {
        HIGH => 0,
        MID => 1,
        LOW => 2,
        _ => 9,
    }
}

fn take(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

#[allow(clippy::too_many_arguments)]
fn alert(
    when: Option<NaiveDateTime>,
    severity: &str,
    rule: &str,
    name: &str,
    target: &str,
    detail: &str,
    evidence: &str,
    advice: &str,
    count: usize,
) -> Event {
    Event::new(when, SOURCE_ALERT, severity, take(name, 80))
        .target(take(target, 200))
        .detail(take(detail, 220))
        .group(GROUP_SYSTEM)
        .field("严重度", severity)
        .field("规则", rule)
        .field("判定依据", evidence)
        .field("处置建议", advice)
        .field("命中条数", count.to_string())
}

fn field<'a>(ev: &'a Event, key: &str) -> &'a str {
    ev.fields
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or("")
}

fn is_run(ev: &Event) -> bool {
    ev.category() == Some(crate::model::CATEGORY_RUN)
}

fn newest(items: &[&Event]) -> Option<NaiveDateTime> {
    items.iter().filter_map(|e| e.time).max()
}

pub fn build(events: &[Event]) -> Vec<Event> {
    let mut alerts: Vec<Event> = Vec::new();
    let now = Local::now().naive_local();
    let en = is_english();

    // 1) 审计/事件日志被清空 —— 最典型的“擦痕迹”动作
    for ev in events {
        let eid = field(ev, "事件 ID");
        if eid == "1102" || eid == "104" {
            let log = field(ev, "日志").to_string();
            let detail = if en {
                format!("{log} log was cleared (event {eid})")
            } else {
                format!("{log} 日志被清空（事件 {eid}）")
            };
            alerts.push(alert(
                ev.time,
                HIGH,
                t("日志被清空", "Event log cleared"),
                t("事件日志被清除", "Event log was cleared"),
                &log,
                &detail,
                &format!("{} · 事件 {eid}", ev.source),
                t(
                    "确认是否为运维操作；结合登录记录排查清除者",
                    "Confirm whether this was an admin action; cross-check logon records",
                ),
                1,
            ));
        }
    }

    // 2) Defender 防护被关闭 / 检出威胁
    for ev in events {
        let eid = field(ev, "事件 ID");
        if eid == "5001" || eid == "5010" {
            alerts.push(alert(
                ev.time,
                HIGH,
                t("防护被关闭", "Protection disabled"),
                t("Defender 实时防护被关闭", "Defender real-time protection was disabled"),
                "",
                t("Windows Defender 实时保护被关闭", "Windows Defender real-time protection was turned off"),
                &format!("事件 {eid}"),
                t(
                    "确认是谁关闭的；检查是否有后续可疑程序运行",
                    "Find out who disabled it; look for suspicious programs run afterwards",
                ),
                1,
            ));
        } else if eid == "1116" || eid == "1117" {
            let name = if ev.name.is_empty() {
                t("Defender 检出恶意软件", "Defender detected malware").to_string()
            } else {
                ev.name.clone()
            };
            alerts.push(alert(
                ev.time,
                HIGH,
                t("检出威胁", "Threat detected"),
                &name,
                &ev.target,
                &ev.detail,
                &format!("事件 {eid}"),
                t("隔离样本并排查来源", "Quarantine the sample and trace its origin"),
                1,
            ));
        }
    }

    // 3) 无痕 / 隐私窗口
    let mut stealth: Vec<&Event> = events
        .iter()
        .filter(|ev| {
            INCOGNITO.is_match(&format!("{} {} {}", ev.name, ev.target, ev.detail))
        })
        .collect();
    if !stealth.is_empty() {
        stealth.sort_by(|a, b| match (a.time, b.time) {
            (Some(x), Some(y)) => y.cmp(&x),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        });
        let first = stealth[0];
        let detail = if en {
            format!("{} times ({})", stealth.len(), first.name)
        } else {
            format!("共 {} 次（{}）", stealth.len(), first.name)
        };
        alerts.push(alert(
            first.time,
            MID,
            t("无痕浏览", "Private browsing"),
            t("浏览器以无痕/隐私模式启动", "Browser started in private mode"),
            &first.target,
            &detail,
            t(
                "跳转列表/命令行含 --incognito / -inprivate",
                "Jump list / command line contains --incognito or -inprivate",
            ),
            t(
                "无痕模式不留网页历史，注意其前后时段的文件与下载活动",
                "Private mode leaves no history; check files and downloads around that time",
            ),
            stealth.len(),
        ));
    }

    // 4) 从临时目录 / 下载目录直接运行的程序
    let risky_run: Vec<&Event> = events
        .iter()
        .filter(|ev| {
            is_run(ev)
                && !ev.target.is_empty()
                && [".exe", ".scr", ".bat", ".cmd", ".ps1"]
                    .iter()
                    .any(|ext| ev.target.to_lowercase().ends_with(ext))
                && TEMP_HINT.is_match(&ev.target)
        })
        .collect();
    for ev in risky_run.iter().take(12) {
        let low = ev.target.to_lowercase();
        let sev = if low.contains("\\temp\\") { HIGH } else { MID };
        alerts.push(alert(
            ev.time,
            sev,
            t("临时目录运行", "Run from temp folder"),
            &ev.name,
            &ev.target,
            t(
                "程序从临时/下载目录直接执行",
                "Program executed directly from a temp / download folder",
            ),
            &ev.target,
            t(
                "核对文件来源与哈希；临时目录运行的 exe 是常见投递手法",
                "Check origin and hash; executables run from temp folders are a common delivery trick",
            ),
            1,
        ));
    }

    // 5) 计划任务里隐藏脚本/远程下载
    for ev in events {
        if ev.source != "计划任务" {
            continue;
        }
        let mut blob = format!("{} {}", ev.target, ev.detail);
        for (_, value) in &ev.fields {
            blob.push(' ');
            blob.push_str(value);
        }
        if TASK_RISKY.is_match(&blob) {
            let evidence = if ev.detail.is_empty() {
                take(&blob, 160)
            } else {
                ev.detail.clone()
            };
            alerts.push(alert(
                ev.time,
                MID,
                t("可疑计划任务", "Suspicious scheduled task"),
                &ev.name,
                &ev.target,
                t(
                    "计划任务调用了脚本解释器或下载命令",
                    "Scheduled task invokes a script host or download command",
                ),
                &evidence,
                t(
                    "确认任务来源与创建者；必要时禁用",
                    "Verify author and origin; disable it if necessary",
                ),
                1,
            ));
        }
    }

    // 6) 驱动从非系统目录加载
    for ev in events {
        if ev.kind != "驱动安装" || ev.target.is_empty() {
            continue;
        }
        let low = ev.target.to_lowercase();
        if low.contains("system32") || low.contains("\\windows\\") {
            continue;
        }
        if !DRIVER_SUSPECT.is_match(&low) {
            continue;
        }
        let sev = if TEMP_DIR.is_match(&low) { HIGH } else { MID };
        let evidence = {
            let reg = field(ev, "注册表位置");
            if reg.is_empty() {
                ev.target.clone()
            } else {
                reg.to_string()
            }
        };
        alerts.push(alert(
            ev.time,
            sev,
            t("可疑驱动", "Suspicious driver"),
            &ev.name,
            &ev.target,
            t("驱动映像不在系统目录", "Driver image lives outside system folders"),
            &evidence,
            t("确认驱动签名与来源", "Verify the driver's signature and origin"),
            1,
        ));
    }

    // 7) 登录异常：失败多次 / 远程桌面登录
    let mut fails: Vec<&Event> = events
        .iter()
        .filter(|ev| field(ev, "事件 ID") == "4625")
        .collect();
    if fails.len() >= 3 {
        fails.sort_by(|a, b| match (a.time, b.time) {
            (Some(x), Some(y)) => y.cmp(&x),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        });
        let mut counts: HashMap<String, usize> = HashMap::new();
        for ev in &fails {
            let account = {
                let value = field(ev, "账户");
                if value.is_empty() {
                    "?".to_string()
                } else {
                    value.to_string()
                }
            };
            *counts.entry(account).or_insert(0) += 1;
        }
        let mut ranked: Vec<(String, usize)> = counts.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1));
        let names: Vec<String> = ranked.iter().take(3).map(|(a, _)| a.clone()).collect();
        let detail = if en {
            format!("{} failed logon attempts", fails.len())
        } else {
            format!("共 {} 次登录失败", fails.len())
        };
        alerts.push(alert(
            fails[0].time,
            HIGH,
            t("暴力破解迹象", "Brute-force attempt"),
            t("多次登录失败", "Multiple failed logons"),
            &names.join(if en { ", " } else { "、" }),
            &detail,
            t("安全日志 4625 计数", "Security log 4625 count"),
            t(
                "确认来源地址；必要时锁定账户或断网",
                "Check the source address; lock the account or disconnect if needed",
            ),
            fails.len(),
        ));
    }
    for ev in events {
        if field(ev, "事件 ID") == "4624" && field(ev, "登录类型").starts_with("10") {
            let source = field(ev, "来源地址").to_string();
            let account = {
                let value = field(ev, "账户");
                if value.is_empty() {
                    "?".to_string()
                } else {
                    value.to_string()
                }
            };
            let evidence = if en {
                format!(
                    "Account {account} · source {}",
                    if source.is_empty() { "unknown" } else { &source }
                )
            } else {
                format!(
                    "账户 {account} · 来源 {}",
                    if source.is_empty() { "未知" } else { &source }
                )
            };
            alerts.push(alert(
                ev.time,
                MID,
                t("远程登录", "Remote logon"),
                t("远程桌面登录", "Remote desktop logon"),
                &source,
                t("有人通过远程桌面登录本机", "Someone logged on through Remote Desktop"),
                &evidence,
                t("确认是否为授权运维", "Confirm whether this was an authorized session"),
                1,
            ));
        }
    }

    // 8) 集中删除：同一天删除文件过多（时间取当天最后一次删除，不用合成时间）
    let mut per_day: HashMap<String, Vec<&Event>> = HashMap::new();
    for ev in events {
        if ev.kind == "文件被删除" {
            if let Some(when) = ev.time {
                per_day
                    .entry(when.format("%Y-%m-%d").to_string())
                    .or_default()
                    .push(ev);
            }
        }
    }
    let mut days: Vec<(String, Vec<&Event>)> = per_day.into_iter().collect();
    days.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
    for (day, items) in days {
        let count = items.len();
        if count < 50 {
            continue;
        }
        let when = newest(&items);
        let name = if en {
            format!("{count} files deleted on {day}")
        } else {
            format!("{day} 集中删除 {count} 个文件")
        };
        let evidence = if en {
            format!("{count} recycle bin records (time of the last delete that day)")
        } else {
            format!("回收站记录 {count} 条（当天最后一次删除的时间）")
        };
        alerts.push(alert(
            when,
            MID,
            t("集中删除", "Mass deletion"),
            &name,
            "",
            t("单日删除量异常偏高", "Deletion volume on a single day is unusually high"),
            &evidence,
            t(
                "确认是否为清理操作；核对是否有数据被批量销毁",
                "Confirm whether this was cleanup; verify nothing was destroyed in bulk",
            ),
            count,
        ));
    }

    // 9) 深夜活动（时间取当天最后一条凌晨记录）
    let mut night: HashMap<String, Vec<&Event>> = HashMap::new();
    for ev in events {
        if let Some(when) = ev.time {
            if is_run(ev) && when.hour() < 6 {
                night
                    .entry(when.format("%Y-%m-%d").to_string())
                    .or_default()
                    .push(ev);
            }
        }
    }
    let mut nights: Vec<(String, Vec<&Event>)> = night.into_iter().collect();
    nights.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
    for (day, items) in nights.into_iter().take(3) {
        let count = items.len();
        let when = newest(&items);
        let name = if en {
            format!("{count} programs ran after midnight on {day}")
        } else {
            format!("{day} 凌晨有 {count} 次程序执行")
        };
        let evidence = if en {
            format!("{count} program-run records (showing the last one that day)")
        } else {
            format!("{count} 条程序执行记录（显示当天最后一条的时间）")
        };
        alerts.push(alert(
            when,
            LOW,
            t("深夜活动", "Late-night activity"),
            &name,
            "",
            t(
                "00:00–06:00 出现程序执行",
                "Program execution between 00:00 and 06:00",
            ),
            &evidence,
            t(
                "确认是否为本人操作或后台更新",
                "Confirm whether this was you or a background update",
            ),
            count,
        ));
    }

    // 10) 新接入的移动存储（按设备去重，避免一堆 USB 输入设备刷屏）
    let mut storage: HashMap<String, &Event> = HashMap::new();
    for ev in events {
        if ev.kind != "设备接入记录" || field(ev, "类别") != "USB 存储" {
            continue;
        }
        let Some(when) = ev.time else { continue };
        if (now - when) > Duration::days(30) {
            continue;
        }
        let key = ev.name.trim().to_lowercase();
        if key.is_empty() {
            continue;
        }
        let replace = match storage.get(&key) {
            None => true,
            Some(prev) => when > prev.time.unwrap_or(now),
        };
        if replace {
            storage.insert(key, ev);
        }
    }
    if !storage.is_empty() {
        let mut items: Vec<&Event> = storage.values().copied().collect();
        items.sort_by_key(|e| std::cmp::Reverse(e.time.unwrap_or(now)));
        let newest_time = items.first().and_then(|e| e.time);
        let names: Vec<String> = items.iter().take(3).map(|e| take(&e.name, 26)).collect();
        let name = if en {
            format!(
                "{} removable devices connected in the last 30 days",
                storage.len()
            )
        } else {
            format!("最近 30 天接入 {} 个移动存储设备", storage.len())
        };
        let evidence = if en {
            format!("{} distinct devices (deduplicated by name)", storage.len())
        } else {
            format!("{} 个不同设备（按名称去重）", storage.len())
        };
        alerts.push(alert(
            newest_time,
            LOW,
            t("外接存储", "Removable storage"),
            &name,
            &names.join(if en { ", " } else { "、" }),
            t("有 U 盘/移动硬盘接入记录", "USB drive / portable disk connection records found"),
            &evidence,
            t(
                "确认设备归属；重点关注接入后是否有大量文件复制",
                "Confirm device ownership; watch for bulk file copies afterwards",
            ),
            storage.len(),
        ));
    }

    // 11) 同一补丁反复安装失败（KB 编号逐条列，组件包只汇总一条）
    let mut kb_fails: HashMap<String, Vec<&Event>> = HashMap::new();
    let mut pkg_fails: Vec<&Event> = Vec::new();
    for ev in events {
        if ev.source != "系统维护" || ev.kind != "更新安装失败" {
            continue;
        }
        let key = {
            let kb = field(ev, "补丁编号");
            if kb.is_empty() {
                ev.name.clone()
            } else {
                kb.to_string()
            }
        };
        if KB_FULL.is_match(&key) {
            kb_fails.entry(key.to_uppercase()).or_default().push(ev);
        } else {
            pkg_fails.push(ev);
        }
    }
    let mut kb_list: Vec<(String, Vec<&Event>)> = kb_fails.into_iter().collect();
    kb_list.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
    for (kb, items) in kb_list.into_iter().take(5) {
        if items.len() < 2 {
            continue;
        }
        let when = newest(&items);
        let name = if en {
            format!("{kb} failed {} times", items.len())
        } else {
            format!("{kb} 安装失败 {} 次", items.len())
        };
        let evidence = if en {
            format!("{} failure records", items.len())
        } else {
            format!("{} 条失败记录", items.len())
        };
        alerts.push(alert(
            when,
            MID,
            t("更新反复失败", "Update keeps failing"),
            &name,
            &kb,
            t(
                "同一补丁多次安装未成功",
                "The same patch failed to install repeatedly",
            ),
            &evidence,
            t(
                "可能被策略或第三方安全软件阻止，也可能组件损坏（可查 CBS 日志）",
                "Blocked by policy or third-party security software, or the component store is damaged (check CBS logs)",
            ),
            items.len(),
        ));
    }
    if pkg_fails.len() >= 5 {
        let when = newest(&pkg_fails);
        let name = if en {
            format!("{} component packages failed to install", pkg_fails.len())
        } else {
            format!("{} 个系统组件包安装失败", pkg_fails.len())
        };
        let evidence = if en {
            format!("{} failure records", pkg_fails.len())
        } else {
            format!("{} 条失败记录", pkg_fails.len())
        };
        alerts.push(alert(
            when,
            LOW,
            t("组件包安装失败", "Component package failures"),
            &name,
            "",
            t("CBS 组件包多次安装失败", "CBS component packages failed repeatedly"),
            &evidence,
            t(
                "通常不影响使用；若伴随功能异常可运行 DISM /RestoreHealth",
                "Usually harmless; run DISM /RestoreHealth if features misbehave",
            ),
            pkg_fails.len(),
        ));
    }

    alerts.sort_by(|a, b| {
        let ka = severity_order(&a.kind);
        let kb = severity_order(&b.kind);
        ka.cmp(&kb).then_with(|| match (a.time, b.time) {
            (Some(x), Some(y)) => y.cmp(&x),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        })
    });
    alerts
}
