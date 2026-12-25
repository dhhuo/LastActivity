//! 采集器公共设施：时间窗口上下文、采集器注册表。

pub mod app_mru;
pub mod bam;
pub mod browser;
pub mod downloads;
pub mod drivers;
pub mod eventlog;
pub mod explorer_mru;
pub mod jumplist;
pub mod maintenance;
pub mod prefetch;
pub mod programs;
pub mod recentdocs;
pub mod recycle;
pub mod scripts;
pub mod shellbags;
pub mod tasks;
pub mod timeline;
pub mod usbstor;
pub mod userassist;

use crate::model::Event;
use anyhow::Result;
use chrono::{Duration, Local, NaiveDateTime};

/// 采集上下文：全局时间窗口等参数
pub struct Ctx {
    /// 0 = 不限，仅按数据源自身容量
    pub days: i64,
    /// 单数据源上限，防止界面被淹没
    pub max_items: usize,
}

impl Ctx {
    pub fn new(days: i64) -> Self {
        Self {
            days,
            max_items: 4000,
        }
    }

    pub fn since(&self) -> Option<NaiveDateTime> {
        if self.days <= 0 {
            None
        } else {
            Some(Local::now().naive_local() - Duration::days(self.days))
        }
    }

    pub fn keep(&self, dt: Option<NaiveDateTime>) -> bool {
        match (dt, self.since()) {
            (_, None) => true,
            (None, Some(_)) => true,
            (Some(d), Some(since)) => d >= since,
        }
    }
}

pub struct Collector {
    pub name: &'static str,
    pub group: &'static str,
    pub run: fn(&Ctx) -> Result<Vec<Event>>,
}

/// 已移植的采集器清单（按注册顺序执行；顺序决定侧栏树的排列）
pub fn all() -> Vec<Collector> {
    vec![
        Collector {
            name: userassist::NAME,
            group: userassist::GROUP,
            run: userassist::collect,
        },
        Collector {
            name: recentdocs::NAME,
            group: recentdocs::GROUP,
            run: recentdocs::collect,
        },
        Collector {
            name: app_mru::NAME,
            group: app_mru::GROUP,
            run: app_mru::collect,
        },
        Collector {
            name: explorer_mru::NAME,
            group: explorer_mru::GROUP,
            run: explorer_mru::collect,
        },
        Collector {
            name: jumplist::NAME,
            group: jumplist::GROUP,
            run: jumplist::collect,
        },
        Collector {
            name: browser::NAME,
            group: browser::GROUP,
            run: browser::collect,
        },
        Collector {
            name: downloads::NAME,
            group: downloads::GROUP,
            run: downloads::collect,
        },
        Collector {
            name: recycle::NAME,
            group: recycle::GROUP,
            run: recycle::collect,
        },
        Collector {
            name: shellbags::NAME,
            group: shellbags::GROUP,
            run: shellbags::collect,
        },
        Collector {
            name: eventlog::NAME,
            group: eventlog::GROUP,
            run: eventlog::collect,
        },
        Collector {
            name: timeline::NAME,
            group: timeline::GROUP,
            run: timeline::collect,
        },
        Collector {
            name: tasks::NAME,
            group: tasks::GROUP,
            run: tasks::collect,
        },
        Collector {
            name: programs::NAME,
            group: programs::GROUP,
            run: programs::collect,
        },
        Collector {
            name: drivers::NAME,
            group: drivers::GROUP,
            run: drivers::collect,
        },
        Collector {
            name: maintenance::NAME,
            group: maintenance::GROUP,
            run: maintenance::collect,
        },
        Collector {
            name: usbstor::NAME,
            group: usbstor::GROUP,
            run: usbstor::collect,
        },
        Collector {
            name: prefetch::NAME,
            group: prefetch::GROUP,
            run: prefetch::collect,
        },
        Collector {
            name: bam::NAME,
            group: bam::GROUP,
            run: bam::collect,
        },
        Collector {
            name: scripts::NAME,
            group: scripts::GROUP,
            run: scripts::collect,
        },
    ]
}
