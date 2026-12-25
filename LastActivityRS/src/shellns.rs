//! Shell 命名空间：常见文件夹 GUID 的中文名，以及 knownfolder GUID -> 真实路径。
//!
//! ShellBags 与跳转列表里的 knownfolder:{GUID} 都靠这里翻译成人类可读的名字。

use windows_sys::core::GUID;

const SHELL_NAMESPACES: [(&str, &str); 12] = [
    ("20D04FE0-3AEA-1069-A2D8-08002B30309D", "此电脑"),
    ("645FF040-5081-101B-9F08-00AA002F954E", "回收站"),
    ("F02C1A0D-BE21-4350-88B0-7367FC96EF3C", "网络"),
    ("031E4825-7B94-4DC3-B131-E946B44C8DD5", "库"),
    ("59031A47-3F72-44A7-89C5-5595FE6B30EE", "用户文件夹"),
    ("21EC2020-3AEA-1069-A2DD-08002B30309D", "控制面板"),
    ("871C5380-42A0-1069-A2EA-08002B30309D", "Internet Explorer"),
    ("1AC14E77-02E7-4E5D-B744-2EB1AE5198B7", "系统目录"),
    ("6D809377-6AF0-444B-8957-A3773F02200E", "Program Files"),
    ("7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E", "Program Files (x86)"),
    ("905E63B6-C1BF-494E-B29C-65B732D3D21A", "Program Files"),
    ("DE974D24-D9C6-4D3E-BF91-F4455120B917", "Program Files (x86)"),
];

pub fn shell_name(guid_text: &str) -> Option<&'static str> {
    let key = guid_text
        .trim()
        .trim_matches(|c| c == '{' || c == '}')
        .to_uppercase();
    SHELL_NAMESPACES
        .iter()
        .find(|(guid, _)| *guid == key)
        .map(|(_, name)| *name)
}

fn parse_guid(text: &str) -> Option<GUID> {
    let cleaned = text.trim().trim_matches(|c| c == '{' || c == '}');
    let parts: Vec<&str> = cleaned.split('-').collect();
    if parts.len() != 5 {
        return None;
    }
    let data1 = u32::from_str_radix(parts[0], 16).ok()?;
    let data2 = u16::from_str_radix(parts[1], 16).ok()?;
    let data3 = u16::from_str_radix(parts[2], 16).ok()?;
    let mut data4 = [0u8; 8];
    let tail: Vec<char> = parts[3].chars().chain(parts[4].chars()).collect();
    if tail.len() != 16 {
        return None;
    }
    for i in 0..8 {
        let hi = tail[i * 2].to_digit(16)? as u8;
        let lo = tail[i * 2 + 1].to_digit(16)? as u8;
        data4[i] = (hi << 4) | lo;
    }
    Some(GUID {
        data1,
        data2,
        data3,
        data4,
    })
}

/// 用 SHGetKnownFolderPath 把 knownfolder GUID 解析成真实路径
pub fn resolve_known_folder(guid_text: &str) -> Option<String> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;

    let guid = parse_guid(guid_text)?;
    let mut buffer: *mut u16 = std::ptr::null_mut();
    let rc = unsafe { SHGetKnownFolderPath(&guid, 0, std::ptr::null_mut(), &mut buffer) };
    if rc != 0 || buffer.is_null() {
        return None;
    }
    let mut len = 0usize;
    unsafe {
        while *buffer.add(len) != 0 {
            len += 1;
            if len > 32_767 {
                break;
            }
        }
        let units = std::slice::from_raw_parts(buffer, len);
        let text = String::from_utf16_lossy(units);
        CoTaskMemFree(buffer as *mut core::ffi::c_void);
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    }
}
