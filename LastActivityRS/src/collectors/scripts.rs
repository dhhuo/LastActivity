//! 脚本与终端痕迹：PowerShell 命令历史。
//!
//! PSReadLine 把历史写在两条纯文本里，本身不带时间戳，
//! 只能用文件修改时间代表“最后一次敲命令的时刻”。

use crate::collectors::Ctx;
use crate::model::{Event, GROUP_USER};
use crate::util::{basename, plausible, systemtime_to_local};
use anyhow::Result;

pub const NAME: &str = "脚本历史";
pub const GROUP: &str = GROUP_USER;

fn history_files() -> Vec<std::path::PathBuf> {
    let base = match std::env::var("APPDATA") {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let dir = std::path::Path::new(&base)
        .join("Microsoft")
        .join("Windows")
        .join("PowerShell")
        .join("PSReadLine");
    ["ConsoleHost_history.txt", "Visual Studio Code Host_history.txt"]
        .iter()
        .map(|name| dir.join(name))
        .filter(|p| p.is_file())
        .collect()
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let mut events = Vec::new();
    for path in history_files() {
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        let mtime = meta.modified().ok().and_then(systemtime_to_local);
        if !plausible(mtime) || !ctx.keep(mtime) {
            continue;
        }
        let Ok(raw) = std::fs::read(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&raw);
        let lines: Vec<&str> = text
            .lines()
            .map(|ln| ln.trim())
            .filter(|ln| !ln.is_empty())
            .collect();
        let last = lines.last().copied().unwrap_or("");
        let short: String = last.chars().take(80).collect();
        let long: String = last.chars().take(200).collect();
        let path_text = path.to_string_lossy().to_string();
        events.push(
            Event::new(mtime, NAME, "终端命令历史", basename(&path_text))
                .target(path_text.clone())
                .detail(format!("共 {} 条命令 · 最近：{short}", lines.len()))
                .field("命令条数", lines.len().to_string())
                .field("最近命令", long)
                .field("历史文件", path_text),
        );
    }
    Ok(events)
}
