//! Windows 时间线（ActivitiesCache.db）：跨应用的活动流水。
//!
//! 不同 Windows 版本里 AppId / Payload 的类型并不一致（一个可能是整数 + JSON 文本，
//! 另一个可能是 JSON 文本 + base64 二进制），这里两种都兼容。

use crate::collectors::Ctx;
use crate::model::{Event, GROUP_USER};
use crate::util::{basename, unix_to_local};
use anyhow::Result;
use regex::Regex;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const NAME: &str = "时间线";
pub const GROUP: &str = GROUP_USER;

static APP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9_.\-!]{4,60}").unwrap());

fn activity_kind(value: i64) -> String {
    match value {
        1 => "卡片已固定".to_string(),
        2 => "打开".to_string(),
        3 => "关闭".to_string(),
        4 => "后台激活".to_string(),
        5 => "前台使用".to_string(),
        6 => "后台运行".to_string(),
        10 => "未知".to_string(),
        11 => "活动记录".to_string(),
        16 => "剪贴板".to_string(),
        17 => "应用通知".to_string(),
        18 => "?".to_string(),
        19 => "?".to_string(),
        other => format!("活动类型 {other}"),
    }
}

#[derive(Clone)]
enum Cell {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

fn cell(row: &rusqlite::Row<'_>, index: usize) -> Cell {
    match row.get_ref(index) {
        Ok(ValueRef::Null) | Err(_) => Cell::Null,
        Ok(ValueRef::Integer(v)) => Cell::Int(v),
        Ok(ValueRef::Real(v)) => Cell::Real(v),
        Ok(ValueRef::Text(bytes)) => Cell::Text(String::from_utf8_lossy(bytes).to_string()),
        Ok(ValueRef::Blob(bytes)) => Cell::Blob(bytes.to_vec()),
    }
}

fn from_json(text: &str) -> String {
    let Ok(data) = serde_json::from_str::<serde_json::Value>(text) else {
        return String::new();
    };
    if let Some(items) = data.as_array() {
        for item in items {
            if let Some(app) = item.get("application") {
                if !app.is_null() {
                    return json_scalar(app);
                }
            }
        }
    }
    if data.is_object() {
        for key in ["appDisplayName", "application", "displayText"] {
            if let Some(value) = data.get(key) {
                if !value.is_null() {
                    let text = json_scalar(value);
                    if !text.is_empty() {
                        return text;
                    }
                }
            }
        }
    }
    String::new()
}

fn json_scalar(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// base64 负载里夹着 UTF-16 的应用名，挑最像包名的一段
fn from_blob(blob: &[u8]) -> String {
    let mut best = String::new();
    let chunks = [decode_utf16_lossy(blob), decode_ascii_lossy(blob)];
    for chunk in chunks {
        for m in APP_RE.find_iter(&chunk) {
            let token = m.as_str();
            if token.contains('.')
                && token.chars().count() > best.chars().count()
                && !token.to_lowercase().ends_with(".exe")
            {
                best = token.to_string();
            }
        }
    }
    best
}

fn decode_utf16_lossy(blob: &[u8]) -> String {
    let units: Vec<u16> = blob
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

fn decode_ascii_lossy(blob: &[u8]) -> String {
    blob.iter()
        .map(|b| if *b < 128 { *b as char } else { '\u{fffd}' })
        .collect()
}

fn app_name(app_id: &Cell, payload: &Cell) -> String {
    for value in [app_id, payload] {
        if let Cell::Text(text) = value {
            if text.trim().starts_with('[') {
                let name = from_json(text);
                if !name.is_empty() {
                    return name;
                }
            }
        }
    }
    if let Cell::Blob(bytes) = payload {
        let name = from_blob(bytes);
        if !name.is_empty() {
            return name;
        }
    }
    if let Cell::Text(text) = app_id {
        if !text.chars().all(|c| c.is_ascii_digit()) {
            return text.chars().take(60).collect();
        }
    }
    String::new()
}

fn to_dt(value: &Cell) -> Option<chrono::NaiveDateTime> {
    match value {
        Cell::Int(v) => {
            let raw = *v as f64;
            let sec = if raw > 1e11 { raw / 1000.0 } else { raw };
            unix_to_local(sec)
        }
        Cell::Real(v) => {
            let sec = if *v > 1e11 { *v / 1000.0 } else { *v };
            unix_to_local(sec)
        }
        Cell::Text(text) => {
            let trimmed = text.trim();
            if trimmed.chars().all(|c| c.is_ascii_digit()) {
                trimmed.parse::<i64>().ok().and_then(|v| unix_to_local(v as f64))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn timeline_dbs() -> Vec<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let root = Path::new(&local).join("ConnectedDevicesPlatform");
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&root) else {
        return out;
    };
    for entry in entries.flatten() {
        let db = entry.path().join("ActivitiesCache.db");
        if db.is_file() {
            out.push(db);
        }
    }
    out
}

pub fn collect(ctx: &Ctx) -> Result<Vec<Event>> {
    let mut events = Vec::new();
    for db in timeline_dbs() {
        let tmp = std::env::temp_dir().join(format!(
            "la_rs_timeline_{}_{}.db",
            std::process::id(),
            basename(&db.to_string_lossy())
        ));
        if std::fs::copy(&db, &tmp).is_err() {
            continue;
        }
        let mut rows: Vec<(Cell, Cell, Cell, Cell, Cell)> = Vec::new();
        if let Ok(con) = Connection::open_with_flags(
            &tmp,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) {
            if let Ok(mut stmt) = con.prepare(
                "SELECT StartTime, EndTime, ActivityType, AppId, Payload FROM Activity \
                 ORDER BY StartTime DESC LIMIT ?1",
            ) {
                if let Ok(mapped) = stmt.query_map([ctx.max_items as i64], |row| {
                    Ok((cell(row, 0), cell(row, 1), cell(row, 2), cell(row, 3), cell(row, 4)))
                }) {
                    rows.extend(mapped.flatten());
                }
            }
        }
        let _ = std::fs::remove_file(&tmp);

        for (start, end, atype, app_id, payload) in rows {
            let dt = to_dt(&start);
            if dt.is_none() || !ctx.keep(dt) {
                continue;
            }
            let mut app = app_name(&app_id, &payload);
            if app == "microsoft.default.default" || app == "Microsoft.Default.Default" {
                app = "系统默认（无应用标识）".to_string();
            }
            let atype_num = match &atype {
                Cell::Int(v) => *v,
                Cell::Text(text) => text.trim().parse().unwrap_or(0),
                _ => 0,
            };
            let kind = activity_kind(atype_num);
            let parts: Vec<&str> = app.split('.').collect();
            let subject = if parts.len() >= 4 {
                parts[parts.len() - 2].to_string()
            } else {
                app.clone()
            };
            let app_text = if app.is_empty() { "未知".to_string() } else { app.clone() };
            let mut detail = format!("应用标识 {app_text} · ActivityType={atype_num}");
            let mut ev = Event::new(
                dt,
                NAME,
                kind,
                if subject.is_empty() { "未知应用".to_string() } else { subject },
            )
            .detail(detail.clone())
            .field("应用标识", app_text)
            .field("活动类型", atype_num.to_string());

            if !matches!(end, Cell::Null) {
                if let Some(end_dt) = to_dt(&end) {
                    detail.push_str(&format!(" · 结束 {}", end_dt.format("%H:%M:%S")));
                    ev = ev
                        .detail(detail.clone())
                        .field("结束时间", end_dt.format("%Y-%m-%d %H:%M:%S").to_string());
                    if let Some(start_dt) = dt {
                        let minutes = (end_dt - start_dt).num_seconds() / 60;
                        ev = ev.field("持续时长", format!("{minutes} 分钟"));
                    }
                }
            }
            ev = ev.field("数据库", basename(&db.to_string_lossy()));
            events.push(ev);
        }
    }
    events.truncate(ctx.max_items);
    Ok(events)
}
