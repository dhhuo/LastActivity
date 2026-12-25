//! 回收站：被删除的文件（$I 记录里有原始路径、大小与删除时间，时间精确到秒）。

use super::Ctx;
use crate::model::{Event, GROUP_USER};
use crate::util::{basename, clean, ft_to_local, plausible, systemtime_to_local};
use anyhow::Result;
use std::path::{Path, PathBuf};

pub const NAME: &str = "回收站";
pub const GROUP: &str = GROUP_USER;

/// 解析 $I 文件：版本、文件大小、删除时间、原始路径
fn parse_i(path: &Path) -> Option<(u64, Option<chrono::NaiveDateTime>, String)> {
    let data = read_head(path, 4096)?;
    if data.len() < 24 {
        return None;
    }
    let version = u64::from_le_bytes(data[0..8].try_into().ok()?);
    let size = u64::from_le_bytes(data[8..16].try_into().ok()?);
    let dt = ft_to_local(u64::from_le_bytes(data[16..24].try_into().ok()?));
    let mut name = String::new();
    if version == 2 && data.len() >= 28 {
        let chars = u32::from_le_bytes(data[24..28].try_into().ok()?) as usize;
        if chars > 0 && chars <= 2000 && 28 + chars * 2 <= data.len() {
            name = decode_until_nul(&data[28..28 + chars * 2]);
        }
    }
    if name.is_empty() && data.len() >= 24 + 520 {
        name = decode_until_nul(&data[24..24 + 520]);
    }
    Some((size, dt, clean(&name, 0)))
}

fn read_head(path: &Path, limit: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; limit];
    let mut filled = 0;
    while filled < limit {
        match file.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(_) => return None,
        }
    }
    buf.truncate(filled);
    Some(buf)
}

fn decode_until_nul(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|u| *u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    // 先按 $I 文件的修改时间挑最近的若干条再解析，避免几千个待删文件拖慢扫描
    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for letter in b'A'..=b'Z' {
        let root = format!("{}:\\$Recycle.Bin", letter as char);
        if !Path::new(&root).is_dir() {
            continue;
        }
        let Ok(sids) = std::fs::read_dir(&root) else { continue };
        for sid in sids.flatten() {
            let Ok(entries) = std::fs::read_dir(sid.path()) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.starts_with("$I") {
                    continue;
                }
                if let Ok(meta) = entry.metadata() {
                    if let Ok(mtime) = meta.modified() {
                        candidates.push((mtime, entry.path()));
                    }
                }
            }
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));

    let mut events = Vec::new();
    for (_mtime, path) in candidates.into_iter().take(400) {
        let Some((size, dt, original)) = parse_i(&path) else {
            continue;
        };
        if original.is_empty() || !plausible(dt) || !ctx.keep(dt) {
            continue;
        }
        let size_text = if size >= 1024 * 1024 {
            format!("{:.2} MB", size as f64 / 1024.0 / 1024.0)
        } else {
            format!("{:.0} KB", size as f64 / 1024.0)
        };
        let drive = original
            .split_once(':')
            .map(|(d, _)| format!("{}:", d))
            .unwrap_or_else(|| path.to_string_lossy()[..2].to_string());
        events.push(
            Event::new(
                dt,
                NAME,
                "文件被删除",
                basename(original.trim_end_matches('\\')),
            )
            .target(original.clone())
            .detail(format!("删除到回收站 · {size_text}"))
            .field("原始位置", original)
            .field("文件大小", size_text)
            .field("所在磁盘", drive)
            .field(
                "记录文件",
                path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            ),
        );
    }
    events.sort_by(|a, b| b.time.cmp(&a.time));
    events.truncate(300);
    // 记录文件本身的时间也算一条时间线索，避免完全空结果
    let _ = systemtime_to_local(std::time::SystemTime::now());
    Ok(events)
}
