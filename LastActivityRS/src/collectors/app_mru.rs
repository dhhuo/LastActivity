//! 应用最近文件：通用 MRU 扫描器。
//!
//! 不针对某个软件写死键路径，而是在 `HKCU\Software` 下按"键名像 MRU"或"值像文件路径"两种线索
//! 走一遍（有键数上限），把各应用自己记的"最近打开过的文件"捞出来：Office / WPS / MMC /
//! 各种编辑器、播放器、看图工具都适用。时间取注册表键最后写入，属于近似值。

use super::Ctx;
use crate::model::{Event, GROUP_USER};
use crate::registry::{hkcu, last_write_of, subkeys_of, values_of, Value, RegKey};
use crate::util::{basename, dirname, plausible, utf16z};
use anyhow::Result;

pub const NAME: &str = "应用最近文件";
pub const GROUP: &str = GROUP_USER;

/// 走过的键数上限，避免在装了很多软件的机器上扫太久
const MAX_KEYS: usize = 4000;
/// 单个键读取的值的上限
const MAX_VALUES_PER_KEY: usize = 24;
/// 结果上限
const MAX_EVENTS: usize = 400;

/// 这些子树另有专门采集器负责，或者体积巨大且不含文件级 MRU，跳过以免重复和拖慢
const SKIP: [&str; 14] = [
    r"Software\Classes",
    r"Software\Microsoft\Windows\CurrentVersion\Explorer",
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts",
    r"Software\Microsoft\Windows\CurrentVersion\Policies",
    r"Software\Microsoft\Windows\CurrentVersion\AppModel",
    r"Software\Microsoft\Windows\CurrentVersion\CloudStore",
    r"Software\Microsoft\Windows\CurrentVersion\Extensions",
    r"Software\Microsoft\Windows NT",
    r"Software\Microsoft\Office",
    r"Software\Policies",
    r"Software\RegisteredApplications",
    r"Software\Microsoft\Windows\Shell",
    r"Software\DownloadManager",
    r"Software\Netscape",
];

/// 键名要像"最近用过的东西"才认：只靠"值里有路径"会把安装路径、下载记录全卷进来
fn mru_like(key_name: &str) -> bool {
    let lower = key_name.to_lowercase();
    ["mru", "recent", "history", "lastopen", "last open", "recentfile", "lastused"]
        .iter()
        .any(|needle| lower.contains(needle))
}

/// 值名像配置项的直接丢：这些键里的路径通常是安装目录/配置文件，不是"打开过的文件"
fn config_like_value(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["install", "path", "folder", "dir", "exe", "app", "bin", "update", "icon", "viewer", "profile"]
        .iter()
        .any(|needle| lower.contains(needle))
}

/// 程序自身产生的中间文件与二进制，不算用户"打开的文件"
const BAD_EXT: [&str; 20] = [
    "log", "dll", "sys", "tmp", "dat", "cfg", "ini", "json", "xml", "bin", "pdb", "lib", "mo",
    "pak", "exe", "msi", "ico", "cur", "crx", "dmp",
];

fn skipped(path: &str) -> bool {
    SKIP.iter().any(|p| path == *p || path.starts_with(&format!("{p}\\")))
}

/// 值里可能带 Office 那种 “[F...][T...]*C:\dir\file.docx” 前缀，取 '*' 之后的真实路径
fn unwrap_prefix(text: &str) -> &str {
    match text.rsplit_once('*') {
        Some((head, tail)) if head.contains('[') && tail.trim().len() >= 3 => tail,
        _ => text,
    }
}

fn looks_like_file(text: &str) -> bool {
    let t = text.trim();
    if t.len() < 5 || t.len() > 260 {
        return false;
    }
    let lower = t.to_lowercase();
    if lower.contains("://")
        || lower.starts_with("http")
        || lower.starts_with("ms-")
        || lower.starts_with("shell:")
        || lower.contains('{')
    {
        return false;
    }
    let bytes = t.as_bytes();
    let drive = bytes.len() > 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic();
    let unc = t.starts_with(r"\\");
    let env = t.starts_with('%') && t[1..].contains('%');
    if !(drive || unc || env) {
        return false;
    }
    // 必须落到"文件"而不是目录：末尾要有一段像扩展名的东西
    let name = basename(t.trim_end_matches('\\'));
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    if ext.is_empty() || ext.len() > 6 || !ext.chars().all(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    if BAD_EXT.contains(&ext.to_lowercase().as_str()) || name.starts_with('.') {
        return false;
    }
    // 系统目录、临时目录、应用私有缓存里的文件不是"用户打开的文件"
    let lower_path = t.to_lowercase();
    if ["\\windows\\", "\\temp\\", "\\dwnldata\\", "\\windowsapps\\", "\\$recycle.bin\\"]
        .iter()
        .any(|seg| lower_path.contains(seg))
    {
        return false;
    }
    true
}

fn paths_in_value(value: &Value) -> Vec<String> {
    let mut out = Vec::new();
    match value {
        Value::Str(s) => out.push(unwrap_prefix(s).to_string()),
        Value::Expand(s) => out.push(unwrap_prefix(s).to_string()),
        Value::Multi(items) => {
            for item in items {
                out.push(unwrap_prefix(item).to_string());
            }
        }
        Value::Binary(bytes) | Value::Other(_, bytes) => {
            let text = utf16z(bytes);
            for line in text.split(['\0', '\n']) {
                if !line.trim().is_empty() {
                    out.push(unwrap_prefix(line).to_string());
                }
            }
        }
        _ => {}
    }
    out.into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| looks_like_file(s))
        .collect()
}

fn walk(
    root: &RegKey,
    path: &str,
    depth: usize,
    keys: &mut usize,
    ctx: &Ctx,
    seen: &mut Vec<String>,
    events: &mut Vec<Event>,
) {
    if depth > 5 || *keys >= MAX_KEYS || events.len() >= MAX_EVENTS {
        return;
    }
    for sub in subkeys_of(root, path) {
        if *keys >= MAX_KEYS || events.len() >= MAX_EVENTS {
            return;
        }
        let child = format!("{path}\\{sub}");
        if skipped(&child) {
            continue;
        }
        *keys += 1;
        let dt = last_write_of(root, &child);
        if let Some(dt) = dt {
            if !plausible(Some(dt)) || !ctx.keep(Some(dt)) {
                // 时间不可信或不在窗口内，仍要往下走（子键可能更新）
            }
        }
        let values = values_of(root, &child);
        let key_name = sub.clone();
        if !values.is_empty() && mru_like(&key_name) {
            if let Some(dt) = dt {
                if plausible(Some(dt)) && ctx.keep(Some(dt)) {
                    for (name, value) in values.iter().take(MAX_VALUES_PER_KEY) {
                        if name == "MRUList" || name == "MRUListEx" || config_like_value(name) {
                            continue;
                        }
                        for file in paths_in_value(value) {
                            let key = format!("{}|{}", child.to_lowercase(), file.to_lowercase());
                            if seen.contains(&key) {
                                continue;
                            }
                            seen.push(key);
                            let base = basename(file.trim_end_matches('\\'));
                            let ext = std::path::Path::new(&file)
                                .extension()
                                .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
                                .unwrap_or_else(|| "—".to_string());
                            let app = child
                                .trim_start_matches(r"Software\")
                                .split('\\')
                                .next()
                                .unwrap_or("")
                                .to_string();
                            events.push(
                                Event::new(Some(dt), NAME, "应用最近文件", base.clone())
                                    .target(file.clone())
                                    .detail(format!("应用 MRU 记录 · {child}"))
                                    .approx(true)
                                    .field("应用", app)
                                    .field("文件类型", ext)
                                    .field("MRU 值名", name.clone())
                                    .field("所在目录", {
                                        let d = dirname(&file);
                                        if d.is_empty() { "—".to_string() } else { d }
                                    })
                                    .field("注册表位置", child.clone()),
                            );
                            if events.len() >= MAX_EVENTS {
                                return;
                            }
                        }
                    }
                }
            }
        }
        walk(root, &child, depth + 1, keys, ctx, seen, events);
    }
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let root = hkcu();
    let mut events: Vec<Event> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut keys = 0usize;
    walk(&root, "Software", 0, &mut keys, ctx, &mut seen, &mut events);
    events.truncate(ctx.max_items);
    Ok(events)
}

pub fn note() -> String {
    String::new()
}
