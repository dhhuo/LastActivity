//! 最近使用的文档/文件夹：RecentDocs 注册表、Office 文件 MRU。
//!
//! Recent 目录下的 .lnk 解析在 lnk 模块补齐后接入（Python 版同一逻辑）。

use super::Ctx;
use crate::model::{Event, GROUP_USER};
use crate::registry::{hkcu, last_write_of, subkeys_of, value, values_of, Value};
use crate::util::{basename, clean, dirname, ft_to_local, plausible, utf16z};
use anyhow::Result;

pub const NAME: &str = "最近文档";
pub const GROUP: &str = GROUP_USER;
const RECENTDOCS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\RecentDocs";
const OFFICE: &str = r"Software\Microsoft\Office";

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

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let mut events = from_recentdocs(ctx);
    events.extend(from_office(ctx));
    // 顺手统计 Office 键里是否存在可读账号，方便后续加“账号维度”
    let _ = value(&hkcu(), OFFICE, "UserData");
    events.truncate(ctx.max_items);
    Ok(events)
}

/// 给台账用的补充说明：Recent 目录还没接入 .lnk 解析时先提示清楚
pub fn note() -> String {
    clean("", 0)
}
