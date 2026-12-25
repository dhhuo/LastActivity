//! 浏览器痕迹：访问过的网页、搜索词、下载文件（Chrome / Edge / Brave / Firefox 等）。
//!
//! Chromium 系的 History 是 SQLite：visits + urls + downloads + keyword_search_terms；
//! Firefox 的 places.sqlite 用 moz_historyvisits（PRTime，微秒）。
//! 数据库在使用中会被锁，所以统一复制到临时目录再只读查询。

use crate::collectors::Ctx;
use crate::model::{Event, GROUP_USER};
use crate::util::{basename, ft_to_local, unix_to_local};
use anyhow::Result;
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

pub const NAME: &str = "浏览器";
pub const GROUP: &str = GROUP_USER;

const CHROMIUM: [(&str, &str); 6] = [
    (r"Google\Chrome\User Data", "Chrome"),
    (r"Microsoft\Edge\User Data", "Edge"),
    (r"BraveSoftware\Brave-Browser\User Data", "Brave"),
    (r"Chromium\User Data", "Chromium"),
    (r"Vivaldi\User Data", "Vivaldi"),
    (r"Quark\User Data", "夸克"),
];

fn transition_text(code: i64) -> &'static str {
    match code {
        0 => "点击链接",
        1 => "地址栏输入",
        2 => "书签",
        3 => "自动跳转子框架",
        4 => "手动子框架",
        5 => "自动生成",
        6 => "首页/启动页",
        7 => "表单提交",
        8 => "刷新",
        9 => "搜索结果页",
        10 => "关键词生成",
        _ => "",
    }
}

static SEQ: AtomicUsize = AtomicUsize::new(0);

/// 复制到临时目录（连 -wal / -shm 一起），返回临时路径
fn copy_db(src: &Path) -> Option<PathBuf> {
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!(
        "la_rs_browser_{}_{}.db",
        std::process::id(),
        seq
    ));
    std::fs::copy(src, &tmp).ok()?;
    for suffix in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{suffix}", src.to_string_lossy()));
        if side.exists() {
            let _ = std::fs::copy(&side, PathBuf::from(format!("{}{suffix}", tmp.to_string_lossy())));
        }
    }
    Some(tmp)
}

fn cleanup(tmp: &Path) {
    let _ = std::fs::remove_file(tmp);
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", tmp.to_string_lossy()));
    }
}

fn open_ro(path: &Path) -> Option<Connection> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()
}

/// 从 URL 里取主机名（不追求完整 URL 规范，够界面展示即可）
fn host_of(url: &str) -> String {
    let rest = match url.split_once("://") {
        Some((_, rest)) => rest,
        None => {
            if let Some(stripped) = url.strip_prefix("//") {
                stripped
            } else {
                return String::new();
            }
        }
    };
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("");
    // 去掉端口，IPv6 里的冒号保留
    let host = if authority.starts_with('[') {
        authority.to_string()
    } else {
        authority.split(':').next().unwrap_or("").to_string()
    };
    host.to_lowercase()
}

fn domain_label(host: &str) -> String {
    let parts: Vec<&str> = host.split('.').filter(|p| !p.is_empty()).collect();
    if parts.len() >= 2 {
        parts[parts.len() - 2..].join(".")
    } else {
        host.to_string()
    }
}

fn chromium_profile(history: &Path, browser: &str, profile: &str, ctx: &Ctx) -> Vec<Event> {
    let mut events = Vec::new();
    let Some(tmp) = copy_db(history) else {
        return events;
    };
    if let Some(con) = open_ro(&tmp) {
        // 访问记录
        if let Ok(mut stmt) = con.prepare(
            "SELECT v.visit_time, v.visit_duration, v.transition, u.url, u.title, u.visit_count \
             FROM visits v JOIN urls u ON u.id = v.url \
             ORDER BY v.visit_time DESC LIMIT 320",
        ) {
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, Option<i64>>(0)?.unwrap_or(0),
                    row.get::<_, Option<i64>>(1)?.unwrap_or(0),
                    row.get::<_, Option<i64>>(2)?.unwrap_or(0),
                    row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                    row.get::<_, Option<i64>>(5)?.unwrap_or(0),
                ))
            });
            if let Ok(rows) = rows {
                for row in rows.flatten() {
                    let (visit_time, duration, transition, url, title, count) = row;
                    let dt = ft_to_local((visit_time * 10) as u64);
                    if dt.is_none() || !ctx.keep(dt) {
                        continue;
                    }
                    let host = host_of(&url);
                    let title = title.trim();
                    let raw_title = if title.is_empty() { url.clone() } else { title.to_string() };
                    let subject: String = raw_title.chars().take(90).collect();
                    let trans = transition_text(transition & 0xFF);
                    let mut ev = Event::new(dt, NAME, "网页访问", subject)
                        .target(url.clone())
                        .detail(if host.is_empty() { url.clone() } else { host.clone() })
                        .field("浏览器", browser)
                        .field("配置文件", profile)
                        .field(
                            "域名",
                            if domain_label(&host).is_empty() {
                                "—".to_string()
                            } else {
                                domain_label(&host)
                            },
                        );
                    if duration != 0 {
                        ev = ev.field("停留时长", format!("{} 秒", duration / 1_000_000));
                    }
                    if !trans.is_empty() {
                        ev = ev.field("打开方式", trans);
                    }
                    if count != 0 {
                        ev = ev.field("累计访问", format!("{count} 次"));
                    }
                    ev = ev.field("完整域名", if host.is_empty() { "—".to_string() } else { host });
                    events.push(ev);
                }
            }
        }

        // 搜索词（url_id 与 visits.url 不是同一列，查不到时间是历史行为，保持原样）
        if let Ok(mut stmt) = con
            .prepare("SELECT term, url_id FROM keyword_search_terms ORDER BY url_id DESC LIMIT 120")
        {
            let terms = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    row.get::<_, Option<i64>>(1)?.unwrap_or(0),
                ))
            });
            if let Ok(terms) = terms {
                for term in terms.flatten() {
                    let (term, url_id) = term;
                    let term = term.trim().to_string();
                    if term.is_empty() {
                        continue;
                    }
                    let visited: i64 = con
                        .query_row(
                            "SELECT MAX(visit_time) FROM visits WHERE url = ?1",
                            [url_id],
                            |row| row.get::<_, Option<i64>>(0),
                        )
                        .ok()
                        .flatten()
                        .unwrap_or(0);
                    let dt = ft_to_local((visited * 10) as u64);
                    if !ctx.keep(dt) {
                        continue;
                    }
                    events.push(
                        Event::new(dt, NAME, "搜索关键词", term.chars().take(60).collect::<String>())
                            .detail(format!("{browser} 搜索"))
                            .field("浏览器", browser)
                            .field("配置文件", profile),
                    );
                }
            }
        }

        // 下载记录
        if let Ok(mut stmt) = con.prepare(
            "SELECT target_path, tab_url, total_bytes, start_time, state FROM downloads \
             ORDER BY start_time DESC LIMIT 80",
        ) {
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    row.get::<_, Option<i64>>(2)?.unwrap_or(0),
                    row.get::<_, Option<i64>>(3)?.unwrap_or(0),
                    row.get::<_, Option<i64>>(4)?.unwrap_or(0),
                ))
            });
            if let Ok(rows) = rows {
                for row in rows.flatten() {
                    let (target_path, tab_url, bytes, start_time, state) = row;
                    let dt = ft_to_local((start_time * 10) as u64);
                    if dt.is_none() || !ctx.keep(dt) {
                        continue;
                    }
                    let path = target_path.clone();
                    let name = {
                        let n = basename(&path.replace('/', "\\"));
                        if n.is_empty() {
                            path.clone()
                        } else {
                            n
                        }
                    };
                    let size_text = if bytes != 0 {
                        format!("{:.1} MB", bytes as f64 / 1024.0 / 1024.0)
                    } else {
                        "—".to_string()
                    };
                    let site = domain_label(&host_of(&tab_url));
                    let site = if site.is_empty() { "未知站点".to_string() } else { site };
                    events.push(
                        Event::new(dt, NAME, "下载文件", name)
                            .target(path)
                            .detail(format!("来自 {site}"))
                            .field("浏览器", browser)
                            .field("配置文件", profile)
                            .field("来源页面", if tab_url.is_empty() { "—".to_string() } else { tab_url })
                            .field("文件大小", size_text)
                            .field("状态", if state == 1 { "已完成" } else { "未完成" }),
                    );
                }
            }
        }
    }
    cleanup(&tmp);
    events
}

fn chromium(ctx: &Ctx) -> Vec<Event> {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let mut events = Vec::new();
    for (rel, browser) in CHROMIUM {
        let user_data = Path::new(&local).join(rel);
        if !user_data.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&user_data) else {
            continue;
        };
        for entry in entries.flatten() {
            let history = entry.path().join("History");
            if !history.is_file() {
                continue;
            }
            let profile = entry.file_name().to_string_lossy().to_string();
            events.extend(chromium_profile(&history, browser, &profile, ctx));
        }
    }
    events
}

fn firefox(ctx: &Ctx) -> Vec<Event> {
    let roaming = std::env::var("APPDATA").unwrap_or_default();
    let base = Path::new(&roaming).join(r"Mozilla\Firefox\Profiles");
    let mut events = Vec::new();
    let Ok(entries) = std::fs::read_dir(&base) else {
        return events;
    };
    for entry in entries.flatten() {
        let places = entry.path().join("places.sqlite");
        if !places.is_file() {
            continue;
        }
        let profile = entry.file_name().to_string_lossy().to_string();
        let Some(tmp) = copy_db(&places) else {
            continue;
        };
        if let Some(con) = open_ro(&tmp) {
            if let Ok(mut stmt) = con.prepare(
                "SELECT v.visit_date, p.url, p.title, p.visit_count \
                 FROM moz_historyvisits v JOIN moz_places p ON p.id = v.place_id \
                 ORDER BY v.visit_date DESC LIMIT 320",
            ) {
                let rows = stmt.query_map([], |row| {
                    Ok((
                        row.get::<_, Option<i64>>(0)?.unwrap_or(0),
                        row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                        row.get::<_, Option<i64>>(3)?.unwrap_or(0),
                    ))
                });
                if let Ok(rows) = rows {
                    for row in rows.flatten() {
                        let (visit_date, url, title, count) = row;
                        let dt = unix_to_local(visit_date as f64 / 1_000_000.0);
                        if dt.is_none() || !ctx.keep(dt) {
                            continue;
                        }
                        let host = host_of(&url);
                        let title = title.trim();
                        let raw_title = if title.is_empty() { url.clone() } else { title.to_string() };
                        let subject: String = raw_title.chars().take(90).collect();
                        events.push(
                            Event::new(dt, NAME, "网页访问", subject)
                                .target(url.clone())
                                .detail(if host.is_empty() { url } else { host.clone() })
                                .field("浏览器", "Firefox")
                                .field("配置文件", profile.clone())
                                .field(
                                    "域名",
                                    if domain_label(&host).is_empty() {
                                        "—".to_string()
                                    } else {
                                        domain_label(&host)
                                    },
                                )
                                .field(
                                    "累计访问",
                                    format!("{} 次", if count == 0 { 1 } else { count }),
                                ),
                        );
                    }
                }
            }
        }
        cleanup(&tmp);
    }
    events
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let mut events = chromium(ctx);
    events.extend(firefox(ctx));
    events.sort_by(|a, b| match (a.time, b.time) {
        (Some(x), Some(y)) => y.cmp(&x),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    events.truncate(ctx.max_items);
    Ok(events)
}
