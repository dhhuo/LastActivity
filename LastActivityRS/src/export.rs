//! 导出：CSV（含全部细化字段）与 JSON（含时间精度）。

use crate::model::Event;
use anyhow::Result;
use std::io::Write;
use std::path::Path;

pub fn write_csv(path: &Path, events: &[Event]) -> Result<()> {
    let mut extra: Vec<String> = Vec::new();
    for ev in events {
        for (key, _) in &ev.fields {
            if !extra.iter().any(|k| k == key) {
                extra.push(key.clone());
            }
        }
    }
    // 写 UTF-8 BOM：Excel 双击打开 CSV 时只认 BOM，否则中文全变乱码
    let mut file = std::fs::File::create(path)?;
    file.write_all(&[0xEF, 0xBB, 0xBF])?;
    let mut writer = csv::Writer::from_writer(file);
    let mut header: Vec<String> = [
        "时间",
        "时间精度",
        "分类",
        "分组",
        "来源",
        "类型",
        "主体",
        "路径 / 目标",
        "详情",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    header.extend(extra.iter().cloned());
    writer.write_record(&header)?;
    for ev in events {
        let row = ev.as_row();
        let mut record = vec![
            row[0].clone(),
            ev.precision_text(),
            ev.category().unwrap_or("").to_string(),
            ev.group.clone(),
            row[1].clone(),
            row[2].clone(),
            row[3].clone(),
            row[4].clone(),
            row[5].clone(),
        ];
        for key in &extra {
            record.push(
                ev.fields
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.clone())
                    .unwrap_or_default(),
            );
        }
        writer.write_record(&record)?;
    }
    writer.flush()?;
    Ok(())
}

pub fn write_json(path: &Path, events: &[Event]) -> Result<()> {
    let rows: Vec<serde_json::Value> = events.iter().map(|e| e.as_dict()).collect();
    std::fs::write(path, serde_json::to_string_pretty(&rows)?)?;
    Ok(())
}
