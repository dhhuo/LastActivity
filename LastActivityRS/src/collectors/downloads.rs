//! 下载目录：不是浏览器下载也会落在这里（微信/QQ/网盘客户端、脚本、安装包）。

use super::Ctx;
use crate::model::{Event, GROUP_USER};
use crate::util::{basename, systemtime_to_local};
use anyhow::Result;
use std::path::{Path, PathBuf};

pub const NAME: &str = "下载目录";
pub const GROUP: &str = GROUP_USER;
const CAP: usize = 200;

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let Some(home) = std::env::var_os("USERPROFILE") else {
        return Ok(Vec::new());
    };
    let base = Path::new(&home).join("Downloads");
    if !base.is_dir() {
        return Ok(Vec::new());
    }

    let mut found: Vec<(std::time::SystemTime, PathBuf, u64)> = Vec::new();
    collect_files(&base, 0, &mut found);

    found.sort_by(|a, b| b.0.cmp(&a.0));
    let mut events = Vec::new();
    for (mtime, path, size) in found.into_iter().take(CAP) {
        let dt = systemtime_to_local(mtime);
        if !ctx.keep(dt) {
            continue;
        }
        let ext = path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
            .unwrap_or_else(|| "无扩展名".to_string());
        let size_text = if size >= 1024 * 1024 {
            format!("{:.1} MB", size as f64 / 1024.0 / 1024.0)
        } else {
            format!("{:.0} KB", size as f64 / 1024.0)
        };
        let sub = path
            .parent()
            .and_then(|p| p.strip_prefix(&base).ok())
            .map(|p| p.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "根目录".to_string());
        events.push(
            Event::new(dt, NAME, "下载目录文件", basename(&path.to_string_lossy()))
                .target(path.to_string_lossy().to_string())
                .detail(format!("{ext} · {size_text}"))
                .field("文件类型", ext)
                .field("大小", size_text)
                .field("所在子目录", sub),
        );
    }
    Ok(events)
}

fn collect_files(base: &Path, depth: usize, out: &mut Vec<(std::time::SystemTime, PathBuf, u64)>) {
    if depth > 2 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            collect_files(&path, depth + 1, out);
            continue;
        }
        if let Ok(mtime) = meta.modified() {
            out.push((mtime, path, meta.len()));
        }
    }
}
