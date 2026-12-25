//! USB 与其他外接设备：插过哪些 U 盘 / 移动硬盘 / 外设。
//!
//! 依据是 Enum 下每个设备实例键的最后写入时间（≈ 最近一次被系统枚举的时刻）。

use crate::collectors::Ctx;
use crate::model::{Event, GROUP_DEVICE};
use crate::registry::{self, hklm, Value};
use crate::util::plausible;
use anyhow::Result;
use std::collections::HashSet;

pub const NAME: &str = "外接设备";
pub const GROUP: &str = GROUP_DEVICE;

const BASES: [(&str, &str); 3] = [
    (r"SYSTEM\CurrentControlSet\Enum\USBSTOR", "USB 存储"),
    (r"SYSTEM\CurrentControlSet\Enum\USB", "USB 设备"),
    (r"SYSTEM\CurrentControlSet\Enum\SCSI", "SCSI/虚拟磁盘"),
];

fn friendly(root: &winreg::RegKey, path: &str) -> String {
    for field in ["FriendlyName", "DeviceDesc", "Mfg"] {
        let Some(value) = registry::value(root, path, field) else {
            continue;
        };
        let (Value::Str(raw) | Value::Expand(raw)) = value else {
            continue;
        };
        if raw.trim().is_empty() {
            continue;
        }
        let text = raw.rsplit(';').next().unwrap_or("").trim().to_string();
        if text.starts_with('@') {
            continue;
        }
        return text.chars().take(90).collect();
    }
    String::new()
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let root = hklm();
    let mut events = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (base, label) in BASES {
        for device in registry::subkeys_of(&root, base) {
            let device_path = format!("{base}\\{device}");
            for instance in registry::subkeys_of(&root, &device_path) {
                let key = format!("{device_path}\\{instance}");
                let dt = registry::last_write_of(&root, &key);
                if !plausible(dt) || !ctx.keep(dt) {
                    continue;
                }
                let name = {
                    let f = friendly(&root, &key);
                    if f.is_empty() {
                        device.clone()
                    } else {
                        f
                    }
                };
                let sig = format!("{label}|{name}|{instance}");
                if !seen.insert(sig) {
                    continue;
                }
                let mut ev = Event::new(dt, NAME, "设备接入记录", name.chars().take(80).collect::<String>())
                    .target(key)
                    .detail(format!("{label} · 最近一次出现"))
                    .approx(true)
                    .field("类别", label)
                    .field("实例 ID", instance.clone());
                if instance.contains('&') {
                    let serial = instance.rsplit('&').next().unwrap_or("");
                    ev = ev.field("序列号", serial);
                }
                events.push(ev);
            }
        }
    }
    events.truncate(ctx.max_items);
    Ok(events)
}
