//! ShellBags：资源管理器“打开过哪些文件夹”的痕迹。
//!
//! 数据在 BagMRU 键下按层级递归：值名 0/1/2… 是该文件夹里的条目序号，
//! 值体是 Shell 条目（ITEMID）二进制，里面带文件夹名（卷条目只有盘符）；
//! 同名子键继续记录更下一层。键的最后写入时间就是该文件夹最后一次被浏览的时间，所以标为近似。
//!
//! BagMRU 在 UsrClass.dat 与 NTUSER.DAT 两处，注册表 API 直接可读，不必解析 hive 文件。

use crate::collectors::Ctx;
use crate::model::{Event, GROUP_USER};
use crate::registry::{self, hkcu};
use crate::shellns::{resolve_known_folder, shell_name};
use crate::util::plausible;
use anyhow::Result;
use std::collections::HashSet;

pub const NAME: &str = "文件夹痕迹";
pub const GROUP: &str = GROUP_USER;

const ROOTS: [(&str, &str); 2] = [
    (
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\BagMRU",
        "UsrClass",
    ),
    (r"Software\Microsoft\Windows\Shell\BagMRU", "NTUSER"),
];

const TYPE_NAMES: [(u8, &str); 10] = [
    (0x1F, "根/已知文件夹"),
    (0x2F, "卷（盘符）"),
    (0x30, "文件或目录"),
    (0x31, "目录"),
    (0x32, "文件"),
    (0x35, "目录（含视图）"),
    (0x41, "网络位置"),
    (0x42, "网络共享"),
    (0x61, "URI"),
    (0x71, "控制面板项"),
];

fn type_label(btype: u8) -> String {
    if let Some((_, name)) = TYPE_NAMES.iter().find(|(code, _)| *code == btype) {
        return name.to_string();
    }
    if btype == 0x74 {
        return "用户属性".to_string();
    }
    format!("条目 0x{btype:02X}")
}

fn ok_char(ch: char) -> bool {
    let code = ch as u32;
    (0x20..=0x7E).contains(&code)
        || (0x4E00..=0x9FFF).contains(&code)
        || (0x3000..=0x303F).contains(&code)
        || (0xFF01..=0xFF65).contains(&code)
        || (0x3040..=0x30FF).contains(&code)
}

/// Shell 条目里的长名是「2 字节字符数 + UTF-16 字符串（含结尾 \0）」。
/// 只在“计数正好等于实际长度、且以 \0 收尾、字符都在常见字面范围”时才采纳，
/// 否则宁可退回类型占位，也不把错位解出来的乱码当成文件夹名。
fn counted_utf16(blob: &[u8]) -> String {
    let mut best = String::new();
    let upper = blob.len().saturating_sub(4).max(13);
    let mut offset = 12usize;
    while offset < upper {
        if let Some(bytes) = blob.get(offset..offset + 2) {
            let count = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
            if (2..=260).contains(&count) {
                let end = offset + 2 + count * 2;
                if end <= blob.len() {
                    let units: Vec<u16> = blob[offset + 2..end]
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .collect();
                    if let Ok(text) = String::from_utf16(&units) {
                        if text.ends_with('\u{0}') && !text[..text.len() - 1].contains('\u{0}') {
                            let name = &text[..text.len() - 1];
                            let chars: Vec<char> = name.chars().collect();
                            if (2..=120).contains(&chars.len())
                                && chars.iter().all(|c| ok_char(*c))
                                && chars.len() > best.chars().count()
                            {
                                best = name.trim_matches(|c| c == ' ' || c == '.').to_string();
                            }
                        }
                    }
                }
            }
        }
        offset += 1;
    }
    best
}

/// 文件条目的短名：两种存法都要试——纯 ASCII 时是 ANSI，含中文时直接是 UTF-16
fn short_name(blob: &[u8]) -> String {
    let ascii_buf = blob.get(14..26).unwrap_or(&[]);
    let raw = match ascii_buf.iter().position(|b| *b == 0) {
        Some(pos) => &ascii_buf[..pos],
        None => ascii_buf,
    };
    let ascii_name = if !raw.is_empty() && raw.iter().all(|b| (32..127).contains(b)) {
        String::from_utf8_lossy(raw).trim().to_string()
    } else {
        String::new()
    };

    let mut utf16_name = String::new();
    let mut chars: Vec<char> = Vec::new();
    let limit = (blob.len().saturating_sub(1)).min(14 + 80);
    let mut offset = 14usize;
    while offset < limit {
        let Some(bytes) = blob.get(offset..offset + 2) else { break };
        let code = u16::from_le_bytes([bytes[0], bytes[1]]);
        if code == 0 {
            break;
        }
        match char::from_u32(code as u32) {
            Some(ch) if ok_char(ch) => chars.push(ch),
            _ => {
                chars.clear();
                break;
            }
        }
        offset += 2;
    }
    if chars.len() >= 2 {
        utf16_name = chars.iter().collect::<String>().trim().to_string();
    }

    if utf16_name.chars().count() > ascii_name.chars().count() {
        utf16_name
    } else {
        ascii_name
    }
}

fn guid_at(blob: &[u8], offset: usize) -> Option<String> {
    if blob.len() < offset + 16 {
        return None;
    }
    let d1 = u32::from_le_bytes([
        blob[offset],
        blob[offset + 1],
        blob[offset + 2],
        blob[offset + 3],
    ]);
    let d2 = u16::from_le_bytes([blob[offset + 4], blob[offset + 5]]);
    let d3 = u16::from_le_bytes([blob[offset + 6], blob[offset + 7]]);
    let rest = &blob[offset + 8..offset + 16];
    Some(format!(
        "{d1:08X}-{d2:04X}-{d3:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        rest[0], rest[1], rest[2], rest[3], rest[4], rest[5], rest[6], rest[7]
    ))
}

/// 返回（显示名, 类型说明）
fn item_name(blob: &[u8]) -> (String, String) {
    let btype = blob.get(2).copied().unwrap_or(0);
    let label = type_label(btype);

    if btype == 0x2F {
        // 卷：盘符以 ASCII 存在条目里
        let mut letter = String::new();
        for w in blob.windows(2) {
            if w[0].is_ascii_alphabetic() && w[1] == b':' {
                letter = format!("{}\\", (w[0] as char).to_ascii_uppercase());
                break;
            }
        }
        if !letter.is_empty() {
            return (letter, label);
        }
    }
    if btype == 0x1F || btype == 0x74 {
        if let Some(guid) = guid_at(blob, 4) {
            let resolved = shell_name(&guid)
                .map(|s| s.to_string())
                .or_else(|| resolve_known_folder(&guid));
            if let Some(resolved) = resolved {
                let trimmed = resolved.trim_end_matches('\\').to_string();
                let text = if trimmed.is_empty() { resolved } else { trimmed };
                return (text, label);
            }
        }
    }

    let mut name = counted_utf16(blob);
    if name.chars().count() < 2 {
        name = short_name(blob);
    }
    if name.is_empty() {
        (label.clone(), label)
    } else {
        (name, label)
    }
}

/// 读一个 BagMRU 节点：序号→条目数据，以及子键序号列表
fn node(path: &str) -> (Vec<(String, Vec<u8>)>, Vec<String>) {
    let root = hkcu();
    let Some(key) = registry::open(&root, path) else {
        return (Vec::new(), Vec::new());
    };
    let mut values = Vec::new();
    for (name, value) in registry::values(&key) {
        let Some(bytes) = value.as_bytes() else { continue };
        if bytes.len() >= 6 && name.chars().all(|c| c.is_ascii_digit()) {
            values.push((name, bytes.to_vec()));
        }
    }
    let subs = registry::subkeys(&key);
    (values, subs)
}

/// 盘符结尾自带反斜杠，拼路径时不要拼出 D:\\ 这种双斜杠
fn join(parts: &[String]) -> String {
    let mut out = String::new();
    for part in parts {
        if out.is_empty() {
            out = part.clone();
        } else if out.ends_with('\\') {
            out.push_str(part);
        } else {
            out.push('\\');
            out.push_str(part);
        }
    }
    out
}

fn take(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let mut events: Vec<Event> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (root_path, hive) in ROOTS {
        if registry::last_write_of(&hkcu(), root_path).is_none() {
            continue;
        }
        // 显式栈：每项是（注册表路径, 这一层所属文件夹的名字链, 深度）
        let mut stack: Vec<(String, Vec<String>, usize)> =
            vec![(root_path.to_string(), Vec::new(), 0)];
        let mut visited = 0;
        while !stack.is_empty() && events.len() < 400 && visited < 900 {
            let (path, chain, depth) = stack.pop().unwrap();
            visited += 1;
            let dt = registry::last_write_of(&hkcu(), &path);
            let (values, subs) = node(&path);
            let mut names: Vec<(String, String)> = Vec::new();
            for (index, blob) in &values {
                let (name, label) = item_name(blob);
                names.push((index.clone(), name.clone()));
                let mut parts = chain.clone();
                parts.push(name.clone());
                let full = join(&parts);
                let mark = full.to_lowercase();
                if name.is_empty() || !seen.insert(mark) {
                    continue;
                }
                if !plausible(dt) || !ctx.keep(dt) {
                    continue;
                }
                let mut ev = Event::new(dt, NAME, "文件夹浏览痕迹", take(&name, 80))
                    .target(take(&full, 260))
                    .detail(format!(
                        "{label} · 第 {} 层{}",
                        depth + 1,
                        if chain.is_empty() { " · 起始位置" } else { "" }
                    ))
                    .approx(true)
                    .field("层级", (depth + 1).to_string())
                    .field("条目类型", label)
                    .field("来源 hive", hive)
                    .field("注册表位置", path.clone());
                if !chain.is_empty() {
                    ev = ev.field("上级文件夹", join(&chain));
                }
                events.push(ev);
            }
            if depth >= 10 || events.len() >= 400 {
                continue;
            }
            for sub in subs {
                if !sub.chars().all(|c| c.is_ascii_digit()) {
                    continue;
                }
                let mut child = chain.clone();
                let found = names
                    .iter()
                    .find(|(index, _)| *index == sub)
                    .map(|(_, name)| name.clone())
                    .unwrap_or_else(|| format!("#{sub}"));
                child.push(found);
                stack.push((format!("{path}\\{sub}"), child, depth + 1));
            }
        }
    }
    events.sort_by(|a, b| match (a.time, b.time) {
        (Some(x), Some(y)) => y.cmp(&x),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    events.truncate(400);
    Ok(events)
}
