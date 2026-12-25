//! 极简复合文档（Compound File Binary / OLE2）读取器，用于解析 JumpList。
//!
//! 只做只读解析：FAT / MiniFAT 两条链、目录树、流读取，
//! 足够把 AutomaticDestinations 里的 DestList 与各个 LNK 流取出来。

#[derive(Clone, Debug)]
pub struct DirEntry {
    pub name: String,
    /// 1 = storage，2 = stream，5 = root
    pub typ: u8,
    pub start: u32,
    pub size: u64,
    pub left: u32,
    pub right: u32,
    pub child: u32,
}

const MAGIC: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
const MAXREGSECT: u32 = 0xffff_fffa;

fn u16_at(data: &[u8], off: usize) -> Option<u16> {
    data.get(off..off + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn u32_at(data: &[u8], off: usize) -> Option<u32> {
    data.get(off..off + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn u64_at(data: &[u8], off: usize) -> Option<u64> {
    data.get(off..off + 8).map(|b| {
        u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
    })
}

fn u32_list(data: &[u8]) -> Vec<u32> {
    data.chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

pub struct CompoundFile {
    data: Vec<u8>,
    sector_size: usize,
    mini_size: usize,
    mini_cutoff: u32,
    fat: Vec<u32>,
    minifat: Vec<u32>,
    entries: Vec<DirEntry>,
    mini_stream: Vec<u8>,
    root: Option<usize>,
}

impl CompoundFile {
    pub fn new(data: Vec<u8>) -> Option<Self> {
        if data.len() < 512 || data.get(..8)? != MAGIC.as_slice() {
            return None;
        }
        let sector_size = 1usize << u16_at(&data, 30)?;
        let mini_size = 1usize << u16_at(&data, 32)?;
        let n_fat = u32_at(&data, 44)? as usize;
        let dir_start = u32_at(&data, 48)?;
        let mini_cutoff = u32_at(&data, 56)?;
        let mini_fat_start = u32_at(&data, 60)?;
        let n_mini_fat = u32_at(&data, 64)? as usize;
        let difat_start = u32_at(&data, 68)?;
        let n_difat = u32_at(&data, 72)? as usize;

        let mut file = Self {
            data,
            sector_size,
            mini_size,
            mini_cutoff,
            fat: Vec::new(),
            minifat: Vec::new(),
            entries: Vec::new(),
            mini_stream: Vec::new(),
            root: None,
        };

        let mut difat: Vec<u32> = u32_list(file.data.get(76..76 + 109 * 4).unwrap_or(&[]));
        let mut sect = difat_start;
        let mut guard = 0;
        while sect < MAXREGSECT && guard < n_difat + 8 {
            let Some(buf) = file.sector(sect) else { break };
            if buf.is_empty() {
                break;
            }
            let vals = u32_list(&buf);
            if vals.is_empty() {
                break;
            }
            difat.extend(&vals[..vals.len() - 1]);
            sect = vals[vals.len() - 1];
            guard += 1;
        }

        let per = sector_size / 4;
        for fs in difat {
            if fs >= MAXREGSECT || file.fat.len() >= n_fat * per {
                continue;
            }
            if let Some(buf) = file.sector(fs) {
                file.fat.extend(u32_list(&buf));
            }
        }

        let mut sect = mini_fat_start;
        let mut guard = 0;
        while sect < MAXREGSECT && guard <= n_mini_fat + 8 {
            let Some(buf) = file.sector(sect) else { break };
            if buf.is_empty() {
                break;
            }
            file.minifat.extend(u32_list(&buf));
            sect = *file.fat.get(sect as usize).unwrap_or(&0xffff_fffe);
            guard += 1;
        }

        file.entries = file.read_dir(dir_start);
        if let Some(root) = file.entries.first().cloned() {
            file.mini_stream = file.read_chain(root.start, Some(root.size), false);
            file.root = Some(0);
        }
        Some(file)
    }

    fn sector(&self, index: u32) -> Option<Vec<u8>> {
        let off = (index as usize + 1) * self.sector_size;
        self.data.get(off..off + self.sector_size).map(|s| s.to_vec())
    }

    fn read_chain(&self, start: u32, size: Option<u64>, mini: bool) -> Vec<u8> {
        let fat = if mini { &self.minifat } else { &self.fat };
        let unit = if mini { self.mini_size } else { self.sector_size };
        let mut chunks: Vec<u8> = Vec::new();
        let mut sect = start;
        let mut guard = 0;
        while sect < MAXREGSECT && guard < fat.len() + 16 {
            if mini {
                let off = sect as usize * unit;
                if let Some(chunk) = self.mini_stream.get(off..off + unit) {
                    chunks.extend_from_slice(chunk);
                } else if let Some(chunk) = self.mini_stream.get(off..) {
                    chunks.extend_from_slice(chunk);
                }
            } else if let Some(chunk) = self.sector(sect) {
                chunks.extend_from_slice(&chunk);
            }
            match fat.get(sect as usize) {
                Some(next) => sect = *next,
                None => break,
            }
            guard += 1;
        }
        match size {
            Some(limit) => {
                let limit = limit as usize;
                if chunks.len() > limit {
                    chunks.truncate(limit);
                }
                chunks
            }
            None => chunks,
        }
    }

    fn read_dir(&self, start: u32) -> Vec<DirEntry> {
        let raw = self.read_chain(start, None, false);
        let mut entries = Vec::new();
        let mut off = 0;
        while off + 128 <= raw.len() {
            let name_len = u16_at(&raw, off + 64).unwrap_or(0) as usize;
            let typ = *raw.get(off + 66).unwrap_or(&0);
            if !matches!(typ, 1 | 2 | 5) {
                entries.push(DirEntry {
                    name: String::new(),
                    typ,
                    start: 0,
                    size: 0,
                    left: 0,
                    right: 0,
                    child: 0,
                });
                off += 128;
                continue;
            }
            let name_bytes = raw
                .get(off..off + name_len.saturating_sub(2))
                .unwrap_or(&[]);
            let units: Vec<u16> = name_bytes
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let name = String::from_utf16_lossy(&units);
            let start_sec = u32_at(&raw, off + 116).unwrap_or(0);
            let size = u64_at(&raw, off + 120).unwrap_or(0);
            let left = u32_at(&raw, off + 68).unwrap_or(0);
            let right = u32_at(&raw, off + 72).unwrap_or(0);
            let child = u32_at(&raw, off + 76).unwrap_or(0);
            entries.push(DirEntry {
                name,
                typ,
                start: start_sec,
                size,
                left,
                right,
                child,
            });
            off += 128;
        }
        entries
    }

    fn read_stream(&self, entry: &DirEntry) -> Vec<u8> {
        let mini = entry.size < self.mini_cutoff as u64;
        self.read_chain(entry.start, Some(entry.size), mini)
    }

    /// 返回全部流：{名称: 数据}，仅根级与一级子存储内的流
    pub fn streams(&self) -> Vec<(String, Vec<u8>)> {
        let mut out: Vec<(String, Vec<u8>)> = Vec::new();
        let mut visited: Vec<usize> = Vec::new();
        if let Some(root) = self.root {
            // 目录树的入口是根条目的 child，索引 0 本身是根，不参与遍历
            let child = self.entries.get(root).map(|e| e.child).unwrap_or(0);
            self.walk(child, "", 0, &mut out, &mut visited);
        }
        out
    }

    fn walk(
        &self,
        idx: u32,
        prefix: &str,
        depth: usize,
        out: &mut Vec<(String, Vec<u8>)>,
        visited: &mut Vec<usize>,
    ) {
        let i = idx as usize;
        if idx == 0 || i >= self.entries.len() || visited.contains(&i) || depth > 3 {
            return;
        }
        visited.push(i);
        let entry = self.entries[i].clone();
        if entry.typ == 2 {
            let data = self.read_stream(&entry);
            out.push((format!("{prefix}{}", entry.name), data));
        }
        self.walk(entry.left, prefix, depth + 1, out, visited);
        self.walk(entry.right, prefix, depth + 1, out, visited);
        let child_prefix = if entry.typ == 1 {
            format!("{prefix}{}/", entry.name)
        } else {
            prefix.to_string()
        };
        self.walk(entry.child, &child_prefix, depth + 1, out, visited);
    }
}
