//! 跳转列表（Jump List）：任务栏右键菜单里的“最近 / 常用”项目。
//!
//! AutomaticDestinations 是复合文档，内含 DestList 与若干 LNK 流；
//! CustomDestinations 是若干 LNK 顺序拼接。这里两条路径都解析。

use crate::cfb::CompoundFile;
use crate::collectors::Ctx;
use crate::lnk;
use crate::model::{Event, GROUP_USER};
use crate::shellns::{resolve_known_folder, shell_name};
use crate::util::{basename, ft_to_local, plausible, systemtime_to_local};
use anyhow::Result;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const NAME: &str = "跳转列表";
pub const GROUP: &str = GROUP_USER;

/// 把 knownfolder:{GUID} / ::{GUID} 转成真实路径或中文名称
fn friendly_path(raw: &str) -> String {
    let text = raw.trim();
    let low = text.to_lowercase();
    if low.starts_with("knownfolder:") {
        let guid = text.split_once(':').map(|(_, rest)| rest).unwrap_or("");
        return resolve_known_folder(guid).unwrap_or_else(|| text.to_string());
    }
    if let Some(rest) = text.strip_prefix("::") {
        if rest.starts_with('{') {
            let guid = rest.trim_matches(|c| c == '{' || c == '}');
            return shell_name(guid)
                .map(|s| s.to_string())
                .unwrap_or_else(|| text.to_string());
        }
    }
    text.to_string()
}

/// 过滤解析错位产生的乱码（正常路径一定带分隔符或是 ::{GUID} 形式）
fn looks_plausible(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    if text.contains('\\') || text.contains(':') {
        return true;
    }
    let cjk = text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
    if cjk && text.chars().count() >= 8 {
        return false;
    }
    true
}

/// 启发式扫描 DestList：定位“长度前缀 + UTF-16 路径”，并回看最近的有效 FILETIME
fn destlist_entries(buf: &[u8]) -> Vec<(Option<chrono::NaiveDateTime>, String)> {
    let mut out = Vec::new();
    if buf.len() < 12 {
        return out;
    }
    let limit = buf.len() - 12;
    let mut i = 0usize;
    while i < limit {
        let n = u16::from_le_bytes([buf[i], buf[i + 1]]) as usize;
        if (3..=300).contains(&n) && i + 2 + n * 2 <= buf.len() {
            let units: Vec<u16> = buf[i + 2..i + 2 + n * 2]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let text = String::from_utf16_lossy(&units);
            let printable = text.chars().all(|c| c as u32 >= 32);
            if !text.is_empty()
                && printable
                && !text.trim().is_empty()
                && (text.contains('\\')
                    || text.contains(':')
                    || text.to_lowercase().starts_with("::{"))
            {
                let mut dt = None;
                for back in (8..48).step_by(2) {
                    if back > i {
                        break;
                    }
                    let off = i - back;
                    let mut raw = 0u64;
                    for k in 0..8 {
                        if let Some(byte) = buf.get(off + k) {
                            raw |= (*byte as u64) << (8 * k);
                        }
                    }
                    let cand = ft_to_local(raw);
                    if plausible(cand) {
                        dt = cand;
                        break;
                    }
                }
                out.push((dt, text));
                i += 2 + n * 2;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn mtime_of(path: &Path) -> Option<chrono::NaiveDateTime> {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(systemtime_to_local)
}

fn dir_entries(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect()
}

fn app_of(path: &Path) -> String {
    let name = basename(&path.to_string_lossy());
    name.split('.').next().unwrap_or("").to_string()
}

fn auto_files(ctx: &Ctx, dir: &Path) -> Vec<Event> {
    let mut events: Vec<Event> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for path in dir_entries(dir) {
        let app = app_of(&path);
        let mtime = mtime_of(&path);
        let Ok(blob) = std::fs::read(&path) else {
            continue;
        };
        let Some(cfb) = CompoundFile::new(blob) else {
            continue;
        };
        let streams = cfb.streams();
        let file_name = basename(&path.to_string_lossy());
        for (sname, data) in &streams {
            let base = sname.rsplit('/').next().unwrap_or("");
            if base.starts_with("DestList") || data.get(..4) != Some(lnk::MAGIC.as_slice()) {
                continue;
            }
            let Some(info) = lnk::parse(data) else {
                continue;
            };
            let target = if info.target.is_empty() {
                info.description.clone()
            } else {
                info.target.clone()
            };
            if target.is_empty() || !looks_plausible(&target) {
                continue;
            }
            let dt = if ctx.keep(mtime) { mtime } else { None };
            let key = target.to_lowercase();
            let label = {
                let trimmed = target.trim_end_matches('\\').to_string();
                let base = basename(&trimmed);
                if base.is_empty() {
                    target.clone()
                } else {
                    base
                }
            };
            let ev = Event::new(dt, NAME, "跳转列表项目", label)
                .target(target.clone())
                .detail(format!("应用 {app}"))
                .approx(true)
                .precision_note("近似（跳转列表容器最后写入）")
                .field("所属应用", app.clone())
                .field("来源文件", file_name.clone())
                .field("记录方式", "AutomaticDestinations");
            index.insert(key, events.len());
            events.push(ev);
        }

        // DestList 里的时间更接近真实“最近访问”，用于校正同名条目
        let destlist = streams
            .iter()
            .find(|(name, data)| name == "DestList" && !data.is_empty())
            .or_else(|| streams.iter().find(|(name, _)| name == "1/DestList"))
            .map(|(_, data)| data.clone())
            .unwrap_or_default();
        for (dt, raw) in destlist_entries(&destlist) {
            let resolved = friendly_path(&raw);
            let key = resolved.to_lowercase();
            if let Some(pos) = index.get(&key).copied() {
                if dt.is_some() {
                    let ev = &mut events[pos];
                    ev.time = dt;
                    ev.approx = false;
                    ev.precision_note.clear();
                    for field in ev.fields.iter_mut() {
                        if field.0 == "记录方式" {
                            field.1 = "DestList 条目".to_string();
                        }
                    }
                }
                continue;
            }
            if !ctx.keep(dt) {
                continue;
            }
            let trimmed = resolved.trim_end_matches('\\').to_string();
            let base = basename(&trimmed);
            let label = if base.is_empty() { resolved.clone() } else { base };
            let ev = Event::new(dt, NAME, "跳转列表项目", label)
                .target(resolved.clone())
                .detail(format!("应用 {app} · DestList"))
                .field("所属应用", app.clone())
                .field("来源文件", file_name.clone())
                .field("记录方式", "DestList 条目");
            index.insert(key, events.len());
            events.push(ev);
        }
    }
    events
}

fn custom_files(ctx: &Ctx, dir: &Path) -> Vec<Event> {
    let mut events = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for path in dir_entries(dir) {
        let app = app_of(&path);
        let mtime = mtime_of(&path);
        if !ctx.keep(mtime) {
            continue;
        }
        let Ok(blob) = std::fs::read(&path) else {
            continue;
        };
        let file_name = basename(&path.to_string_lossy());
        for chunk in lnk::scan_lnks(&blob).into_iter().take(60) {
            let Some(info) = lnk::parse(chunk) else {
                continue;
            };
            let target = if info.target.is_empty() {
                info.description.clone()
            } else {
                info.target.clone()
            };
            if target.is_empty() || !looks_plausible(&target) {
                continue;
            }
            let args = info.args.trim().to_string();
            let key = (target.to_lowercase(), args.clone());
            if !seen.insert(key) {
                continue;
            }
            let trimmed = target.trim_end_matches('\\').to_string();
            let base = basename(&trimmed);
            let mut name = if base.is_empty() { target.clone() } else { base };
            if !args.is_empty() {
                name = format!("{name} {}", take(&args, 40));
            }
            let mut detail = format!("应用 {app}");
            if args.chars().count() > 40 {
                detail.push_str(&format!(" · 参数 {}", take(&args, 90)));
            }
            let mut ev = Event::new(mtime, NAME, "跳转列表项目", name)
                .target(target.clone())
                .detail(detail)
                .approx(true)
                .precision_note("近似（跳转列表容器最后写入）")
                .field("所属应用", app.clone())
                .field("来源文件", file_name.clone())
                .field("记录方式", "CustomDestinations");
            if !args.is_empty() {
                ev = ev.field("命令行参数", take(&args, 200));
            }
            events.push(ev);
        }
    }
    events
}

fn take(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let recent = Path::new(&std::env::var("APPDATA").unwrap_or_default())
        .join(r"Microsoft\Windows\Recent");
    let mut events = auto_files(ctx, &recent.join("AutomaticDestinations"));
    events.extend(custom_files(ctx, &recent.join("CustomDestinations")));
    events.truncate(ctx.max_items);
    Ok(events)
}
