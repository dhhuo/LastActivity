//! 最近使用的文档/文件夹：RecentDocs 注册表、Office 文件 MRU、Recent 目录快捷方式。
//!
//! 三条通道互补：RecentDocs 与 Office MRU 都是注册表里的 MRU 列表（只有"最近一次"级别的时间），
//! Recent 目录下的 .lnk 是系统在"双击打开的文档"时写的快捷方式，能拿到更细的单次记录。

use super::Ctx;
use crate::lnk;
use crate::model::{Event, GROUP_USER};
use crate::registry::{hkcu, last_write_of, subkeys_of, value, values_of, Value};
use crate::util::{basename, clean, dirname, ft_to_local, plausible, systemtime_to_local, utf16z};
use anyhow::Result;

pub const NAME: &str = "最近文档";
pub const GROUP: &str = GROUP_USER;
const RECENTDOCS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\RecentDocs";
const OFFICE: &str = r"Software\Microsoft\Office";
const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const POLICY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";

fn from_recentdocs(ctx: &Ctx) -> Vec<Event> {
    let root = hkcu();
    let mut events = Vec::new();
    if last_write_of(&root, RECENTDOCS).is_none() {
        return events;
    }
    let mut scopes = vec![RECENTDOCS.to_string()];
    for sub in subkeys_of(&root, RECENTDOCS) {
        scopes.push(format!("{RECENTDOCS}\\{sub}"));
    }
    for scope in scopes {
        let Some(dt) = last_write_of(&root, &scope) else {
            continue;
        };
        if !plausible(Some(dt)) || !ctx.keep(Some(dt)) {
            continue;
        }
        let ext = if scope == RECENTDOCS {
            "全部类型".to_string()
        } else {
            scope.rsplit('\\').next().unwrap_or("").to_string()
        };
        for (name, value) in values_of(&root, &scope) {
            if name == "MRUListEx" {
                continue;
            }
            let Value::Binary(bytes) = value else { continue };
            let text = utf16z(&bytes);
            if text.is_empty() {
                continue;
            }
            let base = basename(text.trim_end_matches('\\'));
            events.push(
                Event::new(Some(dt), NAME, "最近打开列表", if base.is_empty() { text.clone() } else { base })
                    .target(text.clone())
                    .detail(format!("RecentDocs 列表（{ext}）· 序列 {name}"))
                    .approx(true)
                    .field("列表类型", ext.clone())
                    .field("MRU 序列", name)
                    .field("所在目录", {
                        let d = dirname(&text);
                        if d.is_empty() { "—".to_string() } else { d }
                    })
                    .field("注册表位置", r"Explorer\RecentDocs"),
            );
        }
    }
    events
}

fn from_office(ctx: &Ctx) -> Vec<Event> {
    let root = hkcu();
    let mut events = Vec::new();
    for ver in subkeys_of(&root, OFFICE) {
        if !ver.chars().all(|c| c.is_ascii_digit()) || ver.is_empty() {
            continue;
        }
        for app in subkeys_of(&root, &format!("{OFFICE}\\{ver}")) {
            let key = format!("{OFFICE}\\{ver}\\{app}\\File MRU");
            if last_write_of(&root, &key).is_none() {
                continue;
            }
            for (name, value) in values_of(&root, &key) {
                let Value::Str(data) = value else { continue };
                let Some((_, path)) = data.split_once('*') else {
                    continue;
                };
                let path = path.to_string();
                // 记录形如 “[F...][T...]*C:\dir\file.docx”，[T 后面是 FILETIME 十六进制
                let dt = data
                    .split_once("[T")
                    .and_then(|(_, rest)| rest.split_once(']').map(|(token, _)| token))
                    .and_then(|token| u64::from_str_radix(token, 16).ok())
                    .and_then(ft_to_local);
                if !ctx.keep(dt) {
                    continue;
                }
                let base = basename(&path);
                let ext = std::path::Path::new(&path)
                    .extension()
                    .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
                    .unwrap_or_else(|| "—".to_string());
                events.push(
                    Event::new(dt, NAME, "Office 最近文件", if base.is_empty() { path.clone() } else { base })
                        .target(path.clone())
                        .detail(format!("{} {ver} · {name}", app.to_uppercase()))
                        .approx(dt.is_none())
                        .field("应用", app.to_uppercase())
                        .field("Office 版本", ver.clone())
                        .field("MRU 记录名", name)
                        .field("文件类型", ext)
                        .field("所在目录", {
                            let d = dirname(&path);
                            if d.is_empty() { "—".to_string() } else { d }
                        }),
                );
            }
        }
    }
    events
}

/// Recent 目录（%APPDATA%\Microsoft\Windows\Recent）里的快捷方式：
/// 双击打开一个文档时，Shell 会在这里留一个指向该文档的 .lnk，时间取链接的目标写入时间。
fn from_recent_lnk(ctx: &Ctx) -> Vec<Event> {
    let mut events = Vec::new();
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return events;
    };
    let dir = std::path::PathBuf::from(appdata).join(r"Microsoft\Windows\Recent");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return events;
    };
    let mut seen: Vec<String> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.extension().map(|e| e.eq_ignore_ascii_case("lnk")).unwrap_or(false) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let Some(info) = lnk::parse(&bytes) else { continue };
        let target = if info.target.is_empty() {
            info.relative.clone()
        } else {
            info.target.clone()
        };
        if target.trim().is_empty() {
            continue;
        }
        let key = target.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let dt = info
            .target_written
            .or_else(|| meta.modified().ok().and_then(systemtime_to_local));
        if !ctx.keep(dt) {
            continue;
        }
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let base = basename(target.trim_end_matches('\\'));
        let ext = std::path::Path::new(&target)
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
            .unwrap_or_else(|| "—".to_string());
        let exists = std::path::Path::new(&target).exists();
        events.push(
            Event::new(
                dt,
                NAME,
                "最近打开列表",
                if base.is_empty() { target.clone() } else { base },
            )
            .target(target.clone())
            .detail("Recent 目录快捷方式（打开文档时由 Shell 写入）")
            .approx(info.target_written.is_none())
            .field("通道", "Recent 目录 .lnk")
            .field("快捷方式", file_name)
            .field("文件类型", ext)
            .field("所在目录", {
                let d = dirname(&target);
                if d.is_empty() { "—".to_string() } else { d }
            })
            .field("目标仍在", if exists { "是" } else { "否" })
            .field("注册表位置", r"%APPDATA%\Microsoft\Windows\Recent"),
        );
        if events.len() >= 300 {
            break;
        }
    }
    events
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let mut events = from_recentdocs(ctx);
    events.extend(from_recent_lnk(ctx));
    events.extend(from_office(ctx));
    // 顺手统计 Office 键里是否存在可读账号，方便后续加“账号维度”
    let _ = value(&hkcu(), OFFICE, "UserData");
    events.truncate(ctx.max_items);
    Ok(events)
}

/// 空结果时给用户一句可核对的理由：很多时候不是工具漏采，而是系统把"最近使用的文件"关了。
pub fn empty_reason() -> Option<String> {
    let root = hkcu();
    let track = match value(&root, ADVANCED, "Start_TrackDocs") {
        Some(Value::Dword(v)) => Some(v as i64),
        _ => None,
    };
    let policy = match value(&root, POLICY, "NoRecentDocsHistory") {
        Some(Value::Dword(v)) => Some(v as i64),
        _ => None,
    };
    if track == Some(0) || policy == Some(1) {
        return Some(
            "系统已关闭「最近使用的文件」记录（设置 → 个性化 → 开始 → 显示最近使用的文件 / Start_TrackDocs=0），\
             因此最近文档、Recent 目录与打开对话框都不会留痕"
                .to_string(),
        );
    }
    None
}

/// 给台账用的补充说明
pub fn note() -> String {
    clean("", 0)
}
