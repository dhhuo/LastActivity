//! 注册表读写封装：安全枚举、类型化取值、键最后写入时间。
//!
//! 统一按 64 位视图读取（KEY_WOW64_64KEY），否则 32 位进程会看不到一部分键。

use crate::util::ft_to_local;
use chrono::NaiveDateTime;
use std::borrow::Cow;
use winreg::enums::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, REG_BINARY, REG_DWORD,
    REG_EXPAND_SZ, REG_MULTI_SZ, REG_QWORD, REG_SZ,
};
use winreg::RegValue;

/// 对外暴露注册表句柄类型，采集器要靠它递归遍历
pub use winreg::RegKey;



pub fn hkcu() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}

pub fn hklm() -> RegKey {
    RegKey::predef(HKEY_LOCAL_MACHINE)
}

fn flags() -> u32 {
    KEY_READ | KEY_WOW64_64KEY
}

/// 打开子键（失败返回 None，不抛错——注册表里“没这个键”是常态）
pub fn open(root: &RegKey, path: &str) -> Option<RegKey> {
    root.open_subkey_with_flags(path, flags()).ok()
}

/// 枚举子键名
pub fn subkeys(key: &RegKey) -> Vec<String> {
    key.enum_keys().filter_map(|k| k.ok()).collect()
}

pub fn subkeys_of(root: &RegKey, path: &str) -> Vec<String> {
    open(root, path).map(|k| subkeys(&k)).unwrap_or_default()
}

/// 枚举值：名字 + 已解码的数据
pub fn values(key: &RegKey) -> Vec<(String, Value)> {
    key.enum_values()
        .filter_map(|v| v.ok())
        .map(|(name, raw)| (name, Value::decode(raw)))
        .collect()
}

pub fn values_of(root: &RegKey, path: &str) -> Vec<(String, Value)> {
    open(root, path).map(|k| values(&k)).unwrap_or_default()
}

/// 读取单个值
pub fn value(root: &RegKey, path: &str, name: &str) -> Option<Value> {
    let key = open(root, path)?;
    key.get_raw_value(name).ok().map(Value::decode)
}

/// 读取单个值为整数（DWORD / QWORD / 数字字符串都能读）
pub fn num(key: &RegKey, name: &str) -> Option<i64> {
    let raw = key.get_raw_value(name).ok()?;
    match raw.vtype {
        REG_DWORD => raw
            .bytes
            .get(..4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as i64),
        REG_QWORD => raw.bytes.get(..8).map(|b| {
            u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) as i64
        }),
        REG_SZ | REG_EXPAND_SZ => decode_utf16(&raw.bytes).trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// 读取单个值为文本（非字符串类型退回到通用解码）
pub fn text(key: &RegKey, name: &str) -> String {
    match key.get_raw_value(name) {
        Ok(raw) => Value::decode(raw).as_text(),
        Err(_) => String::new(),
    }
}

#[derive(Clone, Debug)]
pub enum Value {
    Str(String),
    Expand(String),
    Multi(Vec<String>),
    Dword(u32),
    Qword(u64),
    Binary(Vec<u8>),
    Other(u32, Vec<u8>),
}

impl Value {
    fn decode(raw: RegValue) -> Self {
        let bytes = raw.bytes;
        match raw.vtype {
            REG_SZ => Value::Str(decode_utf16(&bytes)),
            REG_EXPAND_SZ => Value::Expand(decode_utf16(&bytes)),
            REG_MULTI_SZ => Value::Multi(
                decode_utf16(&bytes)
                    .split('\u{0}')
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .collect(),
            ),
            REG_DWORD => Value::Dword(
                bytes
                    .get(..4)
                    .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                    .unwrap_or(0),
            ),
            REG_QWORD => Value::Qword(
                bytes
                    .get(..8)
                    .map(|b| u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
                    .unwrap_or(0),
            ),
            REG_BINARY => Value::Binary(bytes),
            _ => Value::Other(0, bytes),
        }
    }

    pub fn as_text(&self) -> String {
        match self {
            Value::Str(s) | Value::Expand(s) => s.clone(),
            Value::Multi(items) => items.join("; "),
            Value::Dword(n) => n.to_string(),
            Value::Qword(n) => n.to_string(),
            Value::Binary(b) => format!("<{} 字节>", b.len()),
            Value::Other(_, b) => format!("<{} 字节>", b.len()),
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Value::Binary(b) | Value::Other(_, b) => Some(b),
            _ => None,
        }
    }

    pub fn as_u32(&self) -> Option<u32> {
        match self {
            Value::Dword(n) => Some(*n),
            Value::Qword(n) => Some(*n as u32),
            _ => None,
        }
    }
}

fn decode_utf16(bytes: &[u8]) -> String {
    let mut units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    while matches!(units.last(), Some(0)) {
        units.pop();
    }
    String::from_utf16_lossy(&units)
}

/// 注册表键的最后写入时间（UTC FILETIME，内部换成本地时间）
pub fn last_write(key: &RegKey) -> Option<NaiveDateTime> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Registry::RegQueryInfoKeyW;

    let handle = key.raw_handle() as windows_sys::Win32::System::Registry::HKEY;
    let mut ft = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let rc = unsafe {
        RegQueryInfoKeyW(
            handle,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut ft,
        )
    };
    if rc != 0 {
        return None;
    }
    let value = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    ft_to_local(value)
}

pub fn last_write_of(root: &RegKey, path: &str) -> Option<NaiveDateTime> {
    open(root, path).and_then(|k| last_write(&k))
}

/// 展开 %VAR% 环境变量（注册表里的 InstallLocation 常带变量）
pub fn expand_env(text: &str) -> String {
    if !text.contains('%') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(value) => out.push_str(&value),
                    Err(_) => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn as_cow(value: &str) -> Cow<'_, str> {
    Cow::Borrowed(value)
}
