//! 资源管理器交互痕迹：运行对话框、手输路径、搜索词、打开/保存对话框历史。
//!
//! 这些痕迹都在 HKCU\...\Explorer 下，且都没有逐条时间戳，只能借
//! “所在注册表键的最后写入时间”近似——所以全部标 approx。

use crate::collectors::Ctx;
use crate::model::{Event, GROUP_USER};
use crate::registry::{self, hkcu, Value};
use crate::util::{basename, dirname, plausible, utf16z};
use anyhow::Result;

pub const NAME: &str = "资源管理器";
pub const GROUP: &str = GROUP_USER;

const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer";

/// OpenSavePidlMRU 的值是 PIDL 二进制，里面按 ITEMID 分段存路径/文件名。
/// 直接整块解 UTF-16 会混进大量乱码，所以只挑“像文件名、扩展名还对得上”的片段。
fn allowed(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            '_' | '.' | '-' | ' ' | '(' | ')' | '（' | '）' | '[' | ']' | '@' | '#' | '&' | '+'
                | ',' | '=' | '!' | '$' | '%' | '\'' | '~'
        )
        || ('\u{4e00}'..='\u{9fff}').contains(&c)
}

fn decode_utf16_all(data: &[u8]) -> String {
    let units: Vec<u16> = data
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

fn text_from_binary(data: &[u8], ext: &str) -> String {
    let text = decode_utf16_all(data);
    let want = if ext.is_empty() || ext == "*" {
        String::new()
    } else {
        format!(".{}", ext.to_lowercase())
    };
    let mut candidates: Vec<String> = Vec::new();
    let mut buf = String::new();
    for ch in text.chars().chain(std::iter::once('\u{0}')) {
        if allowed(ch) {
            buf.push(ch);
            continue;
        }
        let seg = buf.trim_matches(|c| c == ' ' || c == '.').to_string();
        if seg.chars().count() >= 3 {
            if !want.is_empty() {
                if seg.to_lowercase().ends_with(&want) {
                    candidates.push(seg);
                }
            } else if (seg.contains('\\') || seg.contains(':')) && seg.contains('.') {
                candidates.push(seg);
            }
        }
        buf.clear();
    }
    candidates
        .into_iter()
        .max_by_key(|s| s.chars().count())
        .unwrap_or_default()
}

fn run_mru(ctx: &Ctx, out: &mut Vec<Event>) {
    let path = format!("{EXPLORER}\\RunMRU");
    let Some(dt) = registry::last_write_of(&hkcu(), &path) else {
        return;
    };
    if !plausible(Some(dt)) || !ctx.keep(Some(dt)) {
        return;
    }
    for (name, value) in registry::values_of(&hkcu(), &path) {
        if name == "MRUList" {
            continue;
        }
        let (Value::Str(data) | Value::Expand(data)) = value else {
            continue;
        };
        let cmd = data.trim_end_matches('\\').to_string();
        let head: String = cmd.split('\\').next().unwrap_or("").chars().take(60).collect();
        let label = if head.is_empty() { cmd.clone() } else { head };
        out.push(
            Event::new(Some(dt), NAME, "运行对话框命令", label)
                .target(cmd.clone())
                .detail(format!("RunMRU 序列 {name}"))
                .approx(true)
                .field("MRU 序列", name)
                .field("完整命令", cmd)
                .field("注册表位置", "Explorer\\RunMRU"),
        );
    }
}

fn typed_paths(ctx: &Ctx, out: &mut Vec<Event>) {
    let path = format!("{EXPLORER}\\TypedPaths");
    let Some(dt) = registry::last_write_of(&hkcu(), &path) else {
        return;
    };
    if !plausible(Some(dt)) || !ctx.keep(Some(dt)) {
        return;
    }
    for (name, value) in registry::values_of(&hkcu(), &path) {
        let data = value.as_text();
        if data.trim().is_empty() {
            continue;
        }
        let trimmed = data.trim_end_matches('\\').to_string();
        let base = basename(&trimmed);
        let label = if base.is_empty() { data.clone() } else { base };
        let depth = data.matches('\\').count();
        out.push(
            Event::new(Some(dt), NAME, "手动输入路径", label)
                .target(data.clone())
                .detail(format!("地址栏输入 · {name}"))
                .approx(true)
                .field("MRU 序列", name)
                .field("路径", data)
                .field("目录层级", depth.to_string())
                .field("注册表位置", "Explorer\\TypedPaths"),
        );
    }
}

fn word_wheel(ctx: &Ctx, out: &mut Vec<Event>) {
    let path = format!("{EXPLORER}\\WordWheelQuery");
    let Some(dt) = registry::last_write_of(&hkcu(), &path) else {
        return;
    };
    if !plausible(Some(dt)) || !ctx.keep(Some(dt)) {
        return;
    }
    for (name, value) in registry::values_of(&hkcu(), &path) {
        if name == "MRUListEx" {
            continue;
        }
        let Some(bytes) = value.as_bytes() else { continue };
        let text = utf16z(bytes);
        if text.is_empty() {
            continue;
        }
        out.push(
            Event::new(Some(dt), NAME, "搜索关键词", text.clone())
                .detail("资源管理器搜索框")
                .approx(true)
                .field("搜索词", text)
                .field("注册表位置", "Explorer\\WordWheelQuery"),
        );
    }
}

fn comdlg(ctx: &Ctx, out: &mut Vec<Event>) {
    let base = format!("{EXPLORER}\\ComDlg32\\OpenSavePidlMRU");
    for sub in registry::subkeys_of(&hkcu(), &base) {
        let path = format!("{base}\\{sub}");
        let Some(dt) = registry::last_write_of(&hkcu(), &path) else {
            continue;
        };
        if !plausible(Some(dt)) || !ctx.keep(Some(dt)) {
            continue;
        }
        for (name, value) in registry::values_of(&hkcu(), &path) {
            if name == "MRUListEx" {
                continue;
            }
            let Some(bytes) = value.as_bytes() else { continue };
            let text = text_from_binary(bytes, &sub);
            if text.is_empty() {
                continue;
            }
            let base_name = basename(&text.trim_end_matches('\\'));
            let label = if base_name.is_empty() { text.clone() } else { base_name };
            let ext_text = if sub.is_empty() || sub == "*" {
                "任意类型".to_string()
            } else {
                format!("文件类型 .{sub}")
            };
            let ext_field = if sub.is_empty() || sub == "*" {
                "任意".to_string()
            } else {
                format!(".{sub}")
            };
            let folder = dirname(&text);
            out.push(
                Event::new(Some(dt), NAME, "打开/保存对话框", label)
                    .target(text)
                    .detail(ext_text)
                    .approx(true)
                    .field("文件类型", ext_field)
                    .field("所在目录", if folder.is_empty() { "—".to_string() } else { folder })
                    .field("注册表位置", "Explorer\\ComDlg32\\OpenSavePidlMRU"),
            );
        }
    }
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let mut events = Vec::new();
    run_mru(ctx, &mut events);
    typed_paths(ctx, &mut events);
    word_wheel(ctx, &mut events);
    comdlg(ctx, &mut events);
    events.truncate(ctx.max_items);
    Ok(events)
}
