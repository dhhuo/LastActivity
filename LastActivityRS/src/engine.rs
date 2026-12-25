//! 采集调度：逐个跑采集器，记录耗时与台账，最后归并排序。

use crate::alerts;
use crate::collectors::{self, Ctx};
use crate::model::{ScanResult, SourceReport};
use crate::util::is_admin;
use std::time::Instant;

fn empty_note(name: &str) -> String {
    match name {
        "Prefetch" | "后台活动" if !is_admin() => "需要管理员权限，已跳过".to_string(),
        "应用最近文件" => crate::collectors::recentdocs::empty_reason().unwrap_or_else(|| {
            "各应用的最近文件列表都是空的（本机没装会写 MRU 的 Office/WPS 类程序，或已被清理）".to_string()
        }),
        "最近文档" => crate::collectors::recentdocs::empty_reason()
            .unwrap_or_else(|| "记录为空（可能已被清理或未使用过）".to_string()),
        "浏览器" => "未发现浏览器历史数据库".to_string(),
        "回收站" => "回收站为空".to_string(),
        _ => "本机无可用记录".to_string(),
    }
}

pub fn scan(days: i64) -> ScanResult {
    let started = Instant::now();
    let ctx = Ctx::new(days);
    let mut result = ScanResult::default();

    for collector in collectors::all() {
        let t0 = Instant::now();
        let mut report = SourceReport::new(collector.name, collector.group);
        match (collector.run)(&ctx) {
            Ok(mut events) => {
                report.count = events.len();
                if events.is_empty() {
                    report.note = empty_note(collector.name);
                    report.ok = false;
                }
                result.events.append(&mut events);
            }
            Err(err) => {
                report.note = format!("采集失败：{err}");
                report.ok = false;
            }
        }
        report.seconds = t0.elapsed().as_secs_f64();
        result.reports.push(report);
    }

    // 最新在前；没有时间的记录沉底
    result.events.sort_by(|a, b| match (a.time, b.time) {
        (Some(x), Some(y)) => y.cmp(&x),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    result.alerts = alerts::build(&result.events);
    result.elapsed = (started.elapsed().as_secs_f64() * 100.0).round() / 100.0;
    result
}
