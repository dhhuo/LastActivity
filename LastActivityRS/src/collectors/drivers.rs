//! 驱动安装痕迹：HKLM\SYSTEM\CurrentControlSet\Services 中的内核/文件系统驱动。
//!
//! 键的“最后写入时间”≈ 该驱动被安装或更新的时间（近似），
//! 比事件日志 7045 覆盖更久更全（7045 只在服务被创建时写一条，老驱动早滚出日志了）。

use crate::collectors::Ctx;
use crate::model::{Event, GROUP_DEVICE};
use crate::registry::{self, hklm};
use crate::util::plausible;
use anyhow::Result;

pub const NAME: &str = "驱动安装";
pub const GROUP: &str = GROUP_DEVICE;

const ROOT: &str = r"SYSTEM\CurrentControlSet\Services";
const MAX_EVENTS: usize = 300;

const KIND_BITS: [(u32, &str); 6] = [
    (0x0000_0001, "内核驱动"),
    (0x0000_0002, "文件系统驱动"),
    (0x0000_0004, "适配器"),
    (0x0000_0008, "识别器"),
    (0x0000_0010, "独立进程服务"),
    (0x0000_0020, "共享进程服务"),
];
const DRIVER_MASK: u32 = 0x0000_0003;

fn start_text(start: i64) -> String {
    match start {
        0 => "引导启动（Boot）".to_string(),
        1 => "系统启动（System）".to_string(),
        2 => "自动（Auto）".to_string(),
        3 => "按需（Demand）".to_string(),
        4 => "已禁用（Disabled）".to_string(),
        other => format!("启动方式 {other}"),
    }
}

fn type_text(value: u32) -> (String, bool) {
    let parts: Vec<&str> = KIND_BITS
        .iter()
        .filter(|(bit, _)| value & bit != 0)
        .map(|(_, text)| *text)
        .collect();
    let is_driver = value & DRIVER_MASK != 0;
    let text = if parts.is_empty() {
        format!("类型 {value}")
    } else {
        parts.join(" / ")
    };
    (text, is_driver)
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let root = hklm();
    let Some(services) = registry::open(&root, ROOT) else {
        return Ok(Vec::new());
    };
    let mut events = Vec::new();
    for (index, sub) in registry::subkeys(&services).into_iter().enumerate() {
        if index > 1200 {
            break;
        }
        let Some(key) = registry::open(&services, &sub) else {
            continue;
        };
        let type_value = registry::num(&key, "Type").unwrap_or(0x10);
        let (types, is_driver) = type_text(type_value as u32);
        if !is_driver {
            continue;
        }
        let start = registry::num(&key, "Start").unwrap_or(-1);
        let image = registry::text(&key, "ImagePath");
        let display = registry::text(&key, "DisplayName");
        let written = registry::last_write(&key);
        if !plausible(written) || !ctx.keep(written) {
            continue;
        }
        let start_kind = start_text(start);
        let path = registry::expand_env(&image);
        let label = if !display.is_empty() && !display.starts_with('@') {
            display.clone()
        } else {
            sub.clone()
        };
        let detail = [types.as_str(), start_kind.as_str(), &path[..path.len().min(110)]]
            .iter()
            .filter(|s| !s.is_empty())
            .copied()
            .collect::<Vec<&str>>()
            .join(" · ");
        let mut ev = Event::new(written, NAME, "驱动安装", label.chars().take(70).collect::<String>())
            .target(path.clone())
            .detail(detail)
            .approx(true)
            .field("服务名", sub.clone())
            .field("驱动类型", types)
            .field("启动方式", start_kind)
            .field("映像路径", path)
            .field("注册表位置", format!("HKLM\\{ROOT}\\{sub}"));
        if display.starts_with('@') {
            ev = ev.field("原始显示名", display.chars().take(120).collect::<String>());
        }
        events.push(ev);
    }
    events.sort_by(|a, b| match (a.time, b.time) {
        (Some(x), Some(y)) => y.cmp(&x),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    events.truncate(ctx.max_items.min(MAX_EVENTS));
    Ok(events)
}
