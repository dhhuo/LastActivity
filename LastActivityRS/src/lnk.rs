//! Windows Shell Link（.lnk）最小解析器：目标路径、命令行、目标时间戳。
//!
//! 只实现取证最关心的字段：LocalBasePath / 网络路径 / 相对路径 / 描述 / 目标修改时间，
//! 不依赖 COM。ANSI 字段按系统代码页解码（中文路径才不会是乱码）。

use crate::util::{ft_to_local, plausible};
use chrono::NaiveDateTime;

pub const MAGIC: [u8; 4] = [0x4c, 0x00, 0x00, 0x00];

#[derive(Clone, Default)]
pub struct LnkInfo {
    pub target: String,
    pub args: String,
    pub workdir: String,
    pub description: String,
    pub target_written: Option<NaiveDateTime>,
    pub volume_serial: String,
    pub relative: String,
    pub raw_size: usize,
}

fn u16_at(data: &[u8], off: usize) -> Option<u16> {
    data.get(off..off + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn u32_at(data: &[u8], off: usize) -> Option<u32> {
    data.get(off..off + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn u64_at(data: &[u8], off: usize) -> Option<u64> {
    data.get(off..off + 8)
        .map(|b| u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
}

/// 系统代码页（ANSI）字节 -> 字符串
fn ansi(bytes: &[u8]) -> String {
    use windows_sys::Win32::Globalization::MultiByteToWideChar;
    if bytes.is_empty() {
        return String::new();
    }
    unsafe {
        let len = MultiByteToWideChar(
            0,
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            std::ptr::null_mut(),
            0,
        );
        if len <= 0 {
            return String::from_utf8_lossy(bytes).to_string();
        }
        let mut buf = vec![0u16; len as usize];
        let written = MultiByteToWideChar(
            0,
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            buf.as_mut_ptr(),
            len,
        );
        if written <= 0 {
            return String::from_utf8_lossy(bytes).to_string();
        }
        String::from_utf16_lossy(&buf[..written as usize])
    }
}

fn read_cstr(buf: &[u8], off: usize) -> String {
    if off == 0 || off >= buf.len() {
        return String::new();
    }
    match buf[off..].iter().position(|b| *b == 0) {
        Some(end) => ansi(&buf[off..off + end]),
        None => String::new(),
    }
}

fn utf16_at(buf: &[u8], off: usize, count_chars: usize) -> String {
    let bytes = buf
        .get(off..off + count_chars * 2)
        .unwrap_or(&[]);
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units).trim_end_matches('\u{0}').to_string()
}

fn parse_inner(data: &[u8], info: &mut LnkInfo) -> Option<()> {
    let flags = u32_at(data, 0x14)?;
    info.target_written = ft_to_local(u64_at(data, 0x1c)?);
    let mut pos = 0x4c;

    if flags & 0x1 != 0 {
        let idl_size = u16_at(data, pos)? as usize;
        pos += 2 + idl_size;
    }
    if flags & 0x2 != 0 && pos + 0x1c <= data.len() {
        let li_size = u32_at(data, pos)? as usize;
        let li_hdr = u32_at(data, pos + 4)? as usize;
        let li_flags = u32_at(data, pos + 8)?;
        let li = data.get(pos..pos + li_size).unwrap_or(&[]);
        let _hdr = li_hdr.max(0x1c);
        let vol_off = u32_at(li, 0x0c)? as usize;
        let lbp_off = u32_at(li, 0x10)? as usize;
        let cnrl_off = u32_at(li, 0x14)? as usize;
        let suffix_off = u32_at(li, 0x18)? as usize;
        if li_flags & 0x1 != 0 {
            let mut base = read_cstr(li, lbp_off);
            let suffix = if suffix_off != 0 { read_cstr(li, suffix_off) } else { String::new() };
            if !suffix.is_empty() && !base.ends_with(&suffix) {
                base = format!("{}\\{}", base.trim_end_matches('\\'), suffix);
            }
            info.target = base;
            if vol_off != 0 && vol_off + 16 <= li.len() {
                if let Some(serial) = u32_at(li, vol_off + 8) {
                    info.volume_serial = format!("{serial:08X}");
                }
            }
        } else if li_flags & 0x2 != 0 && cnrl_off != 0 {
            if cnrl_off + 0x14 <= li.len() {
                let net_name_off = u32_at(li, cnrl_off + 8).unwrap_or(0) as usize;
                let share = if net_name_off != 0 {
                    read_cstr(li, cnrl_off + net_name_off)
                } else {
                    String::new()
                };
                let suffix = if suffix_off != 0 { read_cstr(li, suffix_off) } else { String::new() };
                info.target = format!("{share}{suffix}");
            }
        }
        pos += li_size;
    }

    if pos < data.len() {
        if flags & 0x4 != 0 {
            pos += 4;
        }
        for (flag, slot) in [
            (0x8u32, 0usize),
            (0x10, 1),
            (0x20, 2),
            (0x40, 3),
        ] {
            if flags & flag == 0 {
                continue;
            }
            let Some(count) = u16_at(data, pos) else { break };
            let count = count as usize;
            if slot != 3 {
                let text = utf16_at(data, pos + 2, count);
                match slot {
                    0 => info.relative = text,
                    1 => info.workdir = text,
                    _ => info.args = text,
                }
            }
            pos += 2 + count * 2;
        }
    }

    if flags & 0x80 != 0 {
        let end = data.len().saturating_sub(4);
        while pos + 8 <= end {
            let block_size = u32_at(data, pos)? as usize;
            let sig = u32_at(data, pos + 4)?;
            if block_size < 8 || pos + block_size > data.len() {
                break;
            }
            if sig == 0xA000_0001 && block_size >= 0x314 {
                let env = data
                    .get(pos + 8..pos + 0x108)
                    .map(|blk| {
                        let units: Vec<u16> = blk
                            .chunks_exact(2)
                            .map(|c| u16::from_le_bytes([c[0], c[1]]))
                            .collect();
                        String::from_utf16_lossy(&units)
                            .split('\u{0}')
                            .next()
                            .unwrap_or("")
                            .to_string()
                    })
                    .unwrap_or_default();
                if !env.is_empty() && info.target.is_empty() {
                    info.target = env;
                }
            } else if sig == 0xA000_0003 {
                let count = u16_at(data, pos + 8).unwrap_or(0) as usize;
                info.description = utf16_at(data, pos + 10, count);
            }
            pos += block_size;
        }
    }
    Some(())
}

pub fn parse(data: &[u8]) -> Option<LnkInfo> {
    if data.len() < 0x4c || data.get(..4)? != MAGIC {
        return None;
    }
    let mut info = LnkInfo {
        raw_size: data.len(),
        ..Default::default()
    };
    let _ = parse_inner(data, &mut info);
    if info.target.is_empty() {
        info.target = info.relative.clone();
    }
    if !plausible(info.target_written) {
        info.target_written = None;
    }
    Some(info)
}

/// 从 CustomDestinations 这类拼接文件里切出所有 LNK 块
pub fn scan_lnks(data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut start = 0usize;
    loop {
        let Some(idx) = find(&data[start..], &MAGIC) else { break };
        let idx = start + idx;
        let next = find(&data[idx + 4..], &MAGIC).map(|n| idx + 4 + n);
        let end = next.unwrap_or(data.len());
        if end > idx {
            out.push(&data[idx..end]);
        }
        if end <= idx {
            break;
        }
        start = end;
    }
    out
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}
