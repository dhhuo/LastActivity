//! 通用工具：时间换算、路径与文本处理。
//!
//! 时间约定（与 Python 版完全一致）：
//! FILETIME / Unix 时间戳都表达 UTC 时刻，展示前一律换成本机本地时间；
//! 只有归一到同一基准，多来源的记录才能对齐到同一根时间轴上。

use chrono::{DateTime, Local, NaiveDateTime, Utc};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// 1601-01-01 到 1970-01-01 的秒数
const FILETIME_EPOCH_OFFSET: i64 = 11_644_473_600;

/// FILETIME（1601 起 100ns，UTC）-> 本地时间
pub fn ft_to_local(ft: u64) -> Option<NaiveDateTime> {
    if ft == 0 {
        return None;
    }
    let secs = (ft / 10_000_000) as i64 - FILETIME_EPOCH_OFFSET;
    let nanos = ((ft % 10_000_000) * 100) as u32;
    DateTime::<Utc>::from_timestamp(secs, nanos).map(|dt| dt.with_timezone(&Local).naive_local())
}

/// Unix 秒（可带小数）-> 本地时间
pub fn unix_to_local(secs: f64) -> Option<NaiveDateTime> {
    if !secs.is_finite() || secs <= 0.0 {
        return None;
    }
    let whole = secs.trunc() as i64;
    let nanos = ((secs - secs.trunc()) * 1_000_000.0).round() as u32 * 1_000;
    DateTime::<Utc>::from_timestamp(whole, nanos.min(999_999_999))
        .map(|dt| dt.with_timezone(&Local).naive_local())
}

/// 文件系统时间戳（UTC 时刻）-> 本地时间
pub fn systemtime_to_local(t: SystemTime) -> Option<NaiveDateTime> {
    let d = t.duration_since(UNIX_EPOCH).ok()?;
    DateTime::<Utc>::from_timestamp(d.as_secs() as i64, d.subsec_nanos())
        .map(|dt| dt.with_timezone(&Local).naive_local())
}

/// 过滤明显异常的时间：早于 2000 年，或晚于现在一年
pub fn plausible(dt: Option<NaiveDateTime>) -> bool {
    let Some(dt) = dt else { return false };
    let now = Local::now().naive_local();
    dt >= NaiveDateTime::parse_from_str("2000-01-01 00:00:00", "%Y-%m-%d %H:%M:%S").unwrap()
        && dt <= now + chrono::Duration::days(366)
}

pub fn rot13(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'A'..='Z' => (((c as u8 - b'A' + 13) % 26) + b'A') as char,
            'a'..='z' => (((c as u8 - b'a' + 13) % 26) + b'a') as char,
            _ => c,
        })
        .collect()
}

/// 去掉控制字符并裁掉首尾空白
pub fn clean(text: &str, limit: usize) -> String {
    let filtered: String = text
        .chars()
        .filter(|c| !c.is_control() || *c == '\t')
        .collect();
    let trimmed = filtered.trim().to_string();
    if limit > 0 && trimmed.chars().count() > limit {
        trimmed.chars().take(limit).collect()
    } else {
        trimmed
    }
}

/// 从 UTF-16LE 缓冲区里取第一个 NUL 结尾的字符串
pub fn utf16z(buf: &[u8]) -> String {
    let mut units = Vec::with_capacity(buf.len() / 2);
    let mut i = 0;
    while i + 1 < buf.len() {
        let u = u16::from_le_bytes([buf[i], buf[i + 1]]);
        if u == 0 {
            break;
        }
        units.push(u);
        i += 2;
    }
    clean(&String::from_utf16_lossy(&units), 0)
}

pub fn basename(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

pub fn dirname(path: &str) -> String {
    Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    for (i, unit) in UNITS.iter().enumerate() {
        if value < 1024.0 || i == UNITS.len() - 1 {
            return if i == 0 {
                format!("{value:.0} {unit}")
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1024.0;
    }
    format!("{value:.1} GB")
}

/// 粗粒度字符串宽度：中日韩全角算 2 格，用于终端表格对齐
pub fn display_width(text: &str) -> usize {
    text.chars()
        .map(|c| {
            let cp = c as u32;
            let wide = (0x1100..=0x115F).contains(&cp)
                || (0x2E80..=0xA4CF).contains(&cp)
                || (0xAC00..=0xD7A3).contains(&cp)
                || (0xF900..=0xFAFF).contains(&cp)
                || (0xFE30..=0xFE6F).contains(&cp)
                || (0xFF00..=0xFF60).contains(&cp)
                || (0xFFE0..=0xFFE6).contains(&cp)
                || (0x20000..=0x3FFFD).contains(&cp);
            if wide {
                2
            } else {
                1
            }
        })
        .sum()
}

pub fn pad(text: &str, width: usize) -> String {
    let used = display_width(text);
    format!("{text}{}", " ".repeat(width.saturating_sub(used)))
}

pub fn is_admin() -> bool {
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}
