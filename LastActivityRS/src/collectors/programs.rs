//! 已安装程序：注册表卸载项，能看出这台机器装过什么、什么时候装的、谁发布的。

use super::Ctx;
use crate::model::{Event, GROUP_DEVICE};
use crate::registry::{hkcu, hklm, last_write_of, open, subkeys, value, Value};
use crate::util::{clean, plausible};
use anyhow::Result;
use chrono::NaiveDateTime;

pub const NAME: &str = "已安装程序";
pub const GROUP: &str = GROUP_DEVICE;

const BASE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const BASE_WOW: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

/// InstallDate 是 YYYYMMDD 文本，只能精确到日期
fn install_date(raw: Option<&Value>) -> Option<NaiveDateTime> {
    let text = raw.map(|v| v.as_text()).unwrap_or_default();
    let text = text.trim();
    if text.len() != 8 || !text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    NaiveDateTime::parse_from_str(&format!("{text} 00:00:00"), "%Y%m%d %H:%M:%S").ok()
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let mut events = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    for (root, base, arch) in [
        (hklm(), BASE, "64 位"),
        (hklm(), BASE_WOW, "32 位"),
        (hkcu(), BASE, "当前用户"),
    ] {
        let Some(parent) = open(&root, base) else { continue };
        for sub in subkeys(&parent) {
            let path = format!("{base}\\{sub}");
            let display = value(&root, &path, "DisplayName")
                .map(|v| v.as_text())
                .unwrap_or_default();
            let display = display.trim().to_string();
            if display.is_empty() || seen.iter().any(|s| s == &display) {
                continue;
            }
            seen.push(display.clone());

            let raw_date = value(&root, &path, "InstallDate");
            let dt = install_date(raw_date.as_ref()).or_else(|| last_write_of(&root, &path));
            if !plausible(dt) || !ctx.keep(dt) {
                continue;
            }
            let has_date = install_date(raw_date.as_ref()).is_some();
            let version = value(&root, &path, "DisplayVersion")
                .map(|v| v.as_text())
                .unwrap_or_default();
            let publisher = value(&root, &path, "Publisher")
                .map(|v| v.as_text())
                .unwrap_or_default();
            let location = value(&root, &path, "InstallLocation")
                .map(|v| v.as_text())
                .unwrap_or_default();
            let size_mb = value(&root, &path, "EstimatedSize")
                .and_then(|v| v.as_u32())
                .map(|kb| format!("{:.1} MB", kb as f64 / 1024.0));

            let mut event = Event::new(
                dt,
                NAME,
                "已安装程序",
                clean(&display, 80),
            )
            .target(location.trim().to_string())
            .detail(format!(
                "{} · 版本 {}",
                if publisher.is_empty() { "未知发布者" } else { publisher.as_str() },
                if version.is_empty() { "未知" } else { version.as_str() }
            ))
            .group(GROUP)
            .approx(!has_date)
            .date_only(has_date)
            .field("体系", arch)
            .field("版本", version.trim().to_string())
            .field("发布者", publisher.trim().to_string());
            if let Some(size) = size_mb {
                event = event.field("占用空间", size);
            }
            events.push(event.field("注册表位置", sub));
        }
    }
    events.truncate(ctx.max_items);
    Ok(events)
}
