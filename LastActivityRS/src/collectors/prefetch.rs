//! Prefetch：Windows 为加速启动而留存的“程序执行”证据（需管理员权限）。
//!
//! .pf 文件头里带可执行文件名与最多 8 个最近运行时间；
//! Windows 10/11 把内容压成 MAM + XPRESS Huffman，这里自带解压（旧版裸 deflate 也兼容）。

use crate::collectors::Ctx;
use crate::model::{Event, GROUP_SYSTEM};
use crate::util::{ft_to_local, is_admin, plausible, systemtime_to_local};
use anyhow::Result;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

pub const NAME: &str = "Prefetch";
pub const GROUP: &str = GROUP_SYSTEM;
const PREFETCH_DIR: &str = r"C:\Windows\Prefetch";

// ---------------------------------------------------------------- XPRESS Huffman
/// XPRESS Huffman 用 16 位小端字、字内高位在前的读法
struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    count: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            buf: 0,
            count: 0,
        }
    }

    fn fill(&mut self) -> bool {
        if self.pos + 2 > self.data.len() || self.count > 16 {
            return false;
        }
        let word = u16::from_le_bytes([self.data[self.pos], self.data[self.pos + 1]]) as u32;
        self.buf |= word << self.count;
        self.pos += 2;
        self.count += 16;
        true
    }

    fn read(&mut self, nbits: u32) -> Option<u32> {
        while self.count < nbits {
            if !self.fill() {
                return None;
            }
        }
        let mask = if nbits >= 32 { u32::MAX } else { (1u32 << nbits) - 1 };
        let value = self.buf & mask;
        self.buf >>= nbits;
        self.count -= nbits;
        Some(value)
    }
}

/// 512 个符号的规范哈夫曼表：(码长, 码字) -> 符号
fn build_table(lengths: &[u8; 512]) -> HashMap<(u32, u32), u16> {
    let mut table = HashMap::new();
    let mut code: u32 = 0;
    for size in 1..=15u32 {
        for (sym, len) in lengths.iter().enumerate() {
            if *len as u32 == size {
                table.insert((size, code), sym as u16);
                code += 1;
            }
        }
        code <<= 1;
    }
    table
}

fn xpress_huffman(src: &[u8], out_size: usize) -> Option<Vec<u8>> {
    if src.len() < 256 {
        return None;
    }
    let mut lengths = [0u8; 512];
    for i in 0..256usize {
        lengths[i * 2] = src[i] >> 4;
        lengths[i * 2 + 1] = src[i] & 0x0F;
    }
    let table = build_table(&lengths);
    let mut out: Vec<u8> = Vec::with_capacity(out_size);
    let mut br = BitReader::new(&src[256..]);

    let mut next_symbol = |br: &mut BitReader| -> Option<u16> {
        let mut code: u32 = 0;
        for size in 1..=15u32 {
            let bit = br.read(1)?;
            code = (code << 1) | bit;
            if let Some(sym) = table.get(&(size, code)) {
                return Some(*sym);
            }
        }
        None
    };

    while out.len() < out_size {
        let Some(sym) = next_symbol(&mut br) else { break };
        if sym < 256 {
            out.push(sym as u8);
            continue;
        }
        let mut length = (sym & 0x0F) as u32;
        let mut offset_bits = ((sym >> 4) & 0x0F) as u32;
        if length == 15 {
            let extra = br.read(8)?;
            length += extra;
            if length == 270 {
                length = br.read(16)?;
                if length == 0 {
                    break;
                }
            }
        }
        if offset_bits == 15 {
            let extra = br.read(8)?;
            offset_bits += extra;
            if offset_bits == 270 {
                offset_bits = br.read(16)?;
                if offset_bits == 0 {
                    break;
                }
            }
        }
        let offset = (1u32 << offset_bits) + br.read(offset_bits)?;
        if offset == 0 || offset as usize > out.len() {
            break;
        }
        let start = out.len() - offset as usize;
        for k in 0..(length as usize + 3) {
            let byte = *out.get(start + k)?;
            out.push(byte);
        }
    }
    Some(out)
}

fn decompress(blob: &[u8]) -> Vec<u8> {
    if blob.get(..3) != Some(b"MAM".as_slice()) {
        return blob.to_vec(); // 未压缩的旧版 Prefetch
    }
    if blob.len() < 8 {
        return Vec::new();
    }
    let algo = blob[3];
    let size = u32::from_le_bytes([blob[4], blob[5], blob[6], blob[7]]) as usize;
    let body = &blob[8..];
    if algo == 4 || algo == 5 {
        return xpress_huffman(body, size).unwrap_or_default();
    }
    // 老格式：裸 deflate（zlib -15）
    let mut out = Vec::new();
    let mut decoder = flate2::read::DeflateDecoder::new(body);
    if decoder.read_to_end(&mut out).is_ok() {
        out
    } else {
        Vec::new()
    }
}

/// 在头部扫描连续的有效 FILETIME，作为最近运行时间
fn run_times(data: &[u8]) -> Vec<chrono::NaiveDateTime> {
    let mut times: Vec<chrono::NaiveDateTime> = Vec::new();
    let limit = data.len().min(0x200);
    for off in 0..limit {
        if off + 8 > data.len() {
            break;
        }
        let raw = u64::from_le_bytes([
            data[off],
            data[off + 1],
            data[off + 2],
            data[off + 3],
            data[off + 4],
            data[off + 5],
            data[off + 6],
            data[off + 7],
        ]);
        let dt = ft_to_local(raw);
        if plausible(dt) {
            let candidate = dt.unwrap();
            let accept = match times.last() {
                None => true,
                Some(last) => candidate > *last || times.len() < 8,
            };
            if accept && candidate.format("%Y").to_string() >= "2000".to_string() {
                times.push(candidate);
            }
        }
    }
    times.sort();
    times.dedup();
    times.reverse();
    times.truncate(8);
    times
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let dir = Path::new(PREFETCH_DIR);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(Vec::new());
    };
    let mut events = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.to_lowercase().ends_with(".pf") {
            continue;
        }
        let Ok(blob) = std::fs::read(&path) else {
            continue;
        };
        let data = decompress(&blob);

        let mut exe = String::new();
        if data.len() > 0x10 + 60 {
            let units: Vec<u16> = data[0x10..0x10 + 60]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            exe = String::from_utf16_lossy(&units)
                .split('\u{0}')
                .next()
                .unwrap_or("")
                .to_string();
        }
        if exe.is_empty() {
            exe = name.split('-').next().unwrap_or("").to_string();
        }

        let times = if data.is_empty() { Vec::new() } else { run_times(&data) };
        let mtime = std::fs::metadata(&path)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(systemtime_to_local);
        let picked: Vec<Option<chrono::NaiveDateTime>> = if times.is_empty() {
            vec![mtime]
        } else {
            times.iter().map(|t| Some(*t)).collect()
        };
        let count = if times.is_empty() { 1 } else { times.len() };

        for dt in picked {
            if !ctx.keep(dt) {
                continue;
            }
            events.push(
                Event::new(dt, NAME, "程序执行", exe.clone())
                    .target(path.to_string_lossy().to_string())
                    .detail(format!("Prefetch 记录 · 共 {count} 个运行时间点"))
                    .field("可执行文件", exe.clone())
                    .field("Prefetch 文件", name.clone())
                    .field("运行时间点数", count.to_string()),
            );
        }
    }
    let _ = is_admin();
    events.truncate(ctx.max_items);
    Ok(events)
}
