//! LastActivity（Rust 版）命令行入口。

mod alerts;
mod cfb;
mod collectors;
mod engine;
mod export;
mod glass;
mod glprobe;
mod gui;
mod i18n;
mod lnk;
mod model;
mod ps;
mod registry;
mod shellns;
mod theme;
mod util;

use anyhow::{Context, Result};
use clap::Parser;
use std::path::PathBuf;

pub const VERSION: &str = "1.1.8";
pub const AUTHOR: &str = "墨云";

#[derive(Parser, Debug)]
#[command(
    name = "LastActivityRS",
    about = "汇总本机多数据源的最近活动记录（程序执行、网页与下载、删除与安装、事件日志等）",
    version = VERSION
)]
struct Args {
    /// 只看最近 N 天（默认 0 = 全部）
    #[arg(long, default_value_t = 0)]
    days: i64,
    /// 只输出指定数据源，可重复
    #[arg(long = "source")]
    source: Vec<String>,
    /// 只输出指定行为类型，可重复
    #[arg(long = "kind")]
    kind: Vec<String>,
    /// 快捷视图：运行程序 / 打开文件 / 告警 / 驱动安装 / 系统维护，可重复
    #[arg(long = "view")]
    view: Vec<String>,
    /// 关键词过滤（空格分隔多个，全部命中才保留）
    #[arg(long)]
    grep: Option<String>,
    /// 导出 CSV
    #[arg(long)]
    csv: Option<PathBuf>,
    /// 导出 JSON
    #[arg(long)]
    json: Option<PathBuf>,
    /// 最多输出条数
    #[arg(long)]
    limit: Option<usize>,
    /// 不在终端打印表格
    #[arg(long = "no-stdout")]
    no_stdout: bool,
    /// 打印各数据源采集台账
    #[arg(long)]
    report: bool,
    /// 只输出告警（派生记录，severity 在高危/注意/提示 里）
    #[arg(long)]
    alerts: bool,
    /// 打开图形界面（不带任何参数运行时也会直接进界面）
    #[arg(long)]
    gui: bool,
    /// 列出全部数据源后退出
    #[arg(long = "list-sources")]
    list_sources: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();

    if args.list_sources {
        for c in collectors::all() {
            println!("{}{}", util::pad(c.name, 20), c.group);
        }
        return Ok(());
    }

    // 不带任何参数运行时直接进图形界面（双击 exe 的路径）；--gui 可强制
    let bare = !args.report
        && !args.alerts
        && !args.no_stdout
        && args.csv.is_none()
        && args.json.is_none()
        && args.limit.is_none()
        && args.grep.is_none()
        && args.source.is_empty()
        && args.kind.is_empty()
        && args.view.is_empty()
        && args.days == 0;
    if args.gui || bare {
        // 双击启动时甩掉控制台窗口，只留界面
        unsafe {
            windows_sys::Win32::System::Console::FreeConsole();
        }
        let result = engine::scan(args.days);
        return gui::run(result).map_err(|err| anyhow::anyhow!("界面启动失败：{err}"));
    }

    let result = engine::scan(args.days);
    let mut filtered: Vec<model::Event> = Vec::new();
    for ev in result.events.iter() {
        if !args.source.is_empty() {
            let needle = ev.source.to_lowercase();
            if !args
                .source
                .iter()
                .any(|s| needle.contains(&s.to_lowercase()))
            {
                continue;
            }
        }
        if !args.kind.is_empty() && !args.kind.iter().any(|k| k == &ev.kind) {
            continue;
        }
        if !args.view.is_empty() {
            let cat = ev.category().unwrap_or("");
            if !args.view.iter().any(|v| v == cat) {
                continue;
            }
        }
        if let Some(grep) = &args.grep {
            let fields = ev
                .fields
                .iter()
                .map(|(_, v)| v.clone())
                .collect::<Vec<_>>()
                .join(" ");
            let blob =
                format!("{}{}{}{}{}{}", ev.source, ev.kind, ev.name, ev.target, ev.detail, fields)
                    .to_lowercase();
            if !grep
                .split_whitespace()
                .all(|token| blob.contains(&token.to_lowercase()))
            {
                continue;
            }
        }
        filtered.push(ev.clone());
    }
    if args.alerts {
        filtered = result.alerts.clone();
    }

    if let Some(limit) = args.limit {
        filtered.truncate(limit);
    }

    if args.report {
        println!(
            "{}{}{}{}{}",
            util::pad("数据源", 20),
            util::pad("条数", 8),
            util::pad("耗时", 10),
            util::pad("分组", 18),
            "说明"
        );
        for r in &result.reports {
            println!(
                "{}{:>6}  {:>6.2}s  {}{}{}",
                util::pad(r.source, 20),
                r.count,
                r.seconds,
                util::pad(r.group, 18),
                if r.note.is_empty() { "" } else { "  " },
                r.note
            );
        }
        let approx = result.events.iter().filter(|e| e.approx).count();
        println!(
            "合计 {} 条，总耗时 {}s，其中 {} 条时间为近似值",
            result.total(),
            result.elapsed,
            approx
        );
        println!();
    }

    if let Some(path) = &args.csv {
        export::write_csv(path, &filtered).with_context(|| format!("写入 {} 失败", path.display()))?;
        println!("已写入 {}（{} 条）", path.display(), filtered.len());
    }

    if let Some(path) = &args.json {
        export::write_json(path, &filtered)
            .with_context(|| format!("写入 {} 失败", path.display()))?;
        println!("已写入 {}（{} 条）", path.display(), filtered.len());
    }

    if !args.no_stdout {
        for ev in &filtered {
            let row = ev.as_row();
            println!(
                "{}  [{}]  {}  {}  {}",
                row[0],
                row[1],
                row[2],
                row[3],
                truncate(&row[4], 70)
            );
        }
    }

    Ok(())
}

fn truncate(text: &str, limit: usize) -> String {
    if util::display_width(text) <= limit {
        return text.to_string();
    }
    let mut out = String::new();
    let mut width = 0;
    for ch in text.chars() {
        let w = util::display_width(&ch.to_string());
        if width + w > limit.saturating_sub(1) {
            break;
        }
        out.push(ch);
        width += w;
    }
    out.push('…');
    out
}
