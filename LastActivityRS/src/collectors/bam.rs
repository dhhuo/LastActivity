//! BAM/DAM：后台活动审核记录（需管理员权限，否则读不到）。
//!
//! 每个值名就是一个被启动过的可执行文件全路径，数据前 8 字节是 FILETIME。

use crate::collectors::Ctx;
use crate::model::{Event, GROUP_SYSTEM};
use crate::registry::{self, hklm};
use crate::util::{basename, ft_to_local, plausible};
use anyhow::Result;

pub const NAME: &str = "后台活动";
pub const GROUP: &str = GROUP_SYSTEM;

const BASE: &str = r"SYSTEM\CurrentControlSet\Services\bam\State\UserSettings";

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let root = hklm();
    let mut events = Vec::new();
    for sid in registry::subkeys_of(&root, BASE) {
        let key = format!("{BASE}\\{sid}");
        for (name, value) in registry::values_of(&root, &key) {
            let Some(bytes) = value.as_bytes() else { continue };
            if bytes.len() < 8 {
                continue;
            }
            let raw = u64::from_le_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ]);
            let dt = ft_to_local(raw);
            if !plausible(dt) || !ctx.keep(dt) {
                continue;
            }
            let exe = name;
            let tail: String = sid
                .chars()
                .rev()
                .take(4)
                .collect::<Vec<char>>()
                .into_iter()
                .rev()
                .collect();
            events.push(
                Event::new(dt, NAME, "后台进程启动", basename(&exe))
                    .target(exe.clone())
                    .detail(format!("BAM 记录 · SID {tail}"))
                    .field("账户 SID", sid.clone())
                    .field("完整路径", exe)
                    .field("注册表位置", "Services\\bam\\State\\UserSettings"),
            );
        }
    }
    events.truncate(ctx.max_items);
    Ok(events)
}
