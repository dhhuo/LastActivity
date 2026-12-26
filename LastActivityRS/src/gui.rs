//! 图形界面（egui）：左侧数据源树、中间六列表格、底部时间轴与详情面板。
//!
//! 与 Python 版保持同一套交互：快捷视图横向聚合、来源/类型/时间范围筛选、
//! 关键词搜索、点行看详情、双语切换、导出 CSV/JSON。

use crate::engine;
use crate::export;
use crate::i18n::{self, t};
use crate::model::{Event, ScanResult, HIGH};
use chrono::{Duration, Local, NaiveDateTime};
use eframe::egui;
use egui_extras::{Column, TableBuilder};
use std::path::PathBuf;

const TIME_RANGES: [(i64, &str, &str); 5] = [
    (0, "全部时间", "All time"),
    (1, "最近 24 小时", "Last 24 hours"),
    (7, "最近 7 天", "Last 7 days"),
    (30, "最近 30 天", "Last 30 days"),
    (90, "最近 90 天", "Last 90 days"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Chip {
    All,
    Run,
    Open,
    Alert,
    Driver,
    Maint,
}

impl Chip {
    fn label(self) -> &'static str {
        match self {
            Chip::All => t("全部", "All"),
            Chip::Run => t("运行程序", "Programs"),
            Chip::Open => t("打开文件", "Files"),
            Chip::Alert => t("告警", "Alerts"),
            Chip::Driver => t("驱动安装", "Drivers"),
            Chip::Maint => t("系统维护", "Maintenance"),
        }
    }

    fn category(self) -> Option<&'static str> {
        match self {
            Chip::All | Chip::Alert => None,
            Chip::Run => Some(crate::model::CATEGORY_RUN),
            Chip::Open => Some(crate::model::CATEGORY_OPEN),
            Chip::Driver => Some(crate::model::CATEGORY_DRIVER),
            Chip::Maint => Some(crate::model::CATEGORY_MAINT),
        }
    }
}

pub struct App {
    events: Vec<Event>,
    alerts: Vec<Event>,
    reports: Vec<crate::model::SourceReport>,
    elapsed: f64,
    days: i64,
    chip: Chip,
    source_filter: String,
    kind_filter: String,
    query: String,
    day_filter: Option<String>,
    visible: Vec<usize>,
    selected: Option<usize>,
    dirty: bool,
    status: String,
    scanning: bool,
    scan_count: usize,
    pending: Option<std::sync::mpsc::Receiver<ScanResult>>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, initial: ScanResult) -> Self {
        install_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let mut style = (*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        cc.egui_ctx.set_style(style);

        let mut app = Self {
            events: initial.events,
            alerts: initial.alerts,
            reports: initial.reports,
            elapsed: initial.elapsed,
            days: 0,
            chip: Chip::All,
            source_filter: String::new(),
            kind_filter: String::new(),
            query: String::new(),
            day_filter: None,
            visible: Vec::new(),
            selected: None,
            dirty: true,
            status: String::new(),
            scanning: false,
            scan_count: 0,
            pending: None,
        };
        app.rebuild();
        app
    }

    fn total(&self) -> usize {
        self.events.len() + self.alerts.len()
    }

    fn current_event(&self) -> Option<&Event> {
        let idx = *self.selected.as_ref()?;
        let pos = *self.visible.get(idx)?;
        if self.chip == Chip::Alert {
            self.alerts.get(pos)
        } else {
            self.events.get(pos)
        }
    }

    fn rebuild(&mut self) {
        self.dirty = false;
        let since: Option<NaiveDateTime> = if self.days > 0 {
            Some(Local::now().naive_local() - Duration::days(self.days))
        } else {
            None
        };
        let query_tokens: Vec<String> = self
            .query
            .split_whitespace()
            .map(|s| s.to_lowercase())
            .collect();
        let category = self.chip.category();
        let pool: &Vec<Event> = if self.chip == Chip::Alert {
            &self.alerts
        } else {
            &self.events
        };
        let mut out = Vec::new();
        for (idx, ev) in pool.iter().enumerate() {
            if let Some(cat) = category {
                if ev.category() != Some(cat) {
                    continue;
                }
            }
            if !self.source_filter.is_empty() && ev.source != self.source_filter {
                continue;
            }
            if !self.kind_filter.is_empty() && ev.kind != self.kind_filter {
                continue;
            }
            if let Some(since) = since {
                match ev.time {
                    Some(when) if when >= since => {}
                    Some(_) => continue,
                    None => continue,
                }
            }
            if let Some(day) = &self.day_filter {
                match ev.time {
                    Some(when) if &when.format("%Y-%m-%d").to_string() == day => {}
                    _ => continue,
                }
            }
            if !query_tokens.is_empty() {
                let mut blob = format!("{} {} {} {}", ev.source, ev.kind, ev.name, ev.target);
                blob.push(' ');
                blob.push_str(&ev.detail);
                for (_, value) in &ev.fields {
                    blob.push(' ');
                    blob.push_str(value);
                }
                let blob = blob.to_lowercase();
                if !query_tokens.iter().all(|token| blob.contains(token)) {
                    continue;
                }
            }
            out.push(idx);
        }
        self.visible = out;
        match self.selected {
            Some(sel) if sel < self.visible.len() => {}
            _ => {
                // 默认选中第一条：进界面就有东西可看，详情面板不会是一片空白
                self.selected = if self.visible.is_empty() { None } else { Some(0) };
            }
        }
    }

    fn rescan(&mut self, ctx: &egui::Context) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        self.scan_count += 1;
        let ctx = ctx.clone();
        let days = self.days;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = engine::scan(days);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.pending = Some(rx);
    }

    fn poll_scan(&mut self) {
        let Some(rx) = &self.pending else { return };
        if let Ok(result) = rx.try_recv() {
            self.events = result.events;
            self.alerts = result.alerts;
            self.reports = result.reports;
            self.elapsed = result.elapsed;
            self.selected = None;
            self.dirty = true;
            self.scanning = false;
            self.pending = None;
        }
    }

    fn export(&mut self, kind: &str) {
        let target = output_dir().join(format!(
            "LastActivity_{}.{}",
            Local::now().format("%Y%m%d_%H%M%S"),
            kind
        ));
        let rows: Vec<Event> = self
            .visible
            .iter()
            .filter_map(|idx| {
                let pool = if self.chip == Chip::Alert {
                    &self.alerts
                } else {
                    &self.events
                };
                pool.get(*idx).cloned()
            })
            .collect();
        let result = if kind == "csv" {
            export::write_csv(&target, &rows)
        } else {
            export::write_json(&target, &rows)
        };
        self.status = match result {
            Ok(_) => format!(
                "{}{}（{}）",
                t("已导出 ", "Exported "),
                target.display(),
                rows.len()
            ),
            Err(err) => format!("{}：{err}", t("导出失败", "Export failed")),
        };
    }

    fn counts_by_source(&self) -> Vec<(String, String, usize)> {
        let mut out: Vec<(String, String, usize)> = Vec::new();
        for report in &self.reports {
            out.push((
                report.source.to_string(),
                report.group.to_string(),
                report.count,
            ));
        }
        out
    }

    fn counts_by_kind(&self) -> Vec<(String, usize)> {
        let mut out: Vec<(String, usize)> = Vec::new();
        for ev in &self.events {
            match out.iter_mut().find(|(kind, _)| *kind == ev.kind) {
                Some((_, count)) => *count += 1,
                None => out.push((ev.kind.clone(), 1)),
            }
        }
        out.sort_by(|a, b| b.1.cmp(&a.1));
        out
    }

    fn day_histogram(&self) -> Vec<(String, usize)> {
        let pool: &Vec<Event> = if self.chip == Chip::Alert {
            &self.alerts
        } else {
            &self.events
        };
        let mut out: Vec<(String, usize)> = Vec::new();
        for ev in pool {
            if let Some(when) = ev.time {
                if !self.source_filter.is_empty() && ev.source != self.source_filter {
                    continue;
                }
                if let Some(cat) = self.chip.category() {
                    if ev.category() != Some(cat) {
                        continue;
                    }
                }
                let day = when.format("%Y-%m-%d").to_string();
                match out.iter_mut().find(|(d, _)| *d == day) {
                    Some((_, count)) => *count += 1,
                    None => out.push((day, 1)),
                }
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }
}

fn output_dir() -> PathBuf {
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let desktop = PathBuf::from(&home).join("Desktop");
    if desktop.is_dir() {
        desktop
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    }
}

/// 界面要有中文，必须自己塞一份系统字体（egui 内置字体没有汉字）
fn install_fonts(ctx: &egui::Context) {
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyhbd.ttc",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
        r"C:\Windows\Fonts\Deng.ttf",
    ];
    let mut fonts = egui::FontDefinitions::default();
    for path in candidates {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        fonts
            .font_data
            .insert("cjk".to_owned(), egui::FontData::from_owned(bytes));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, "cjk".to_owned());
        }
        break;
    }
    ctx.set_fonts(fonts);
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_scan();
        if self.dirty {
            self.rebuild();
        }

        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading("LastActivity");
                ui.label(
                    egui::RichText::new(format!("v{}", crate::VERSION))
                        .weak()
                        .small(),
                );
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(t(
                        "本机活动汇总 · 多数据源取证",
                        "Local activity forensics · multi-source",
                    ))
                    .weak(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let lang = if i18n::is_english() { "中文" } else { "EN" };
                    if ui.button(lang).clicked() {
                        i18n::toggle();
                        self.status.clear();
                    }
                    if ui
                        .button(t("重新扫描", "Rescan"))
                        .on_hover_text(t("重新采集全部数据源", "Collect every source again"))
                        .clicked()
                    {
                        self.rescan(ctx);
                    }
                    if ui.button("CSV").on_hover_text(t("导出 CSV", "Export CSV")).clicked() {
                        self.export("csv");
                    }
                    if ui.button("JSON").on_hover_text(t("导出 JSON", "Export JSON")).clicked() {
                        self.export("json");
                    }
                    if self.scanning {
                        ui.spinner();
                        ui.label(t("正在采集…", "Scanning…"));
                    }
                });
            });
            ui.add_space(4.0);
        });

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                for chip in [
                    Chip::All,
                    Chip::Run,
                    Chip::Open,
                    Chip::Alert,
                    Chip::Driver,
                    Chip::Maint,
                ] {
                    if ui
                        .selectable_label(self.chip == chip, chip.label())
                        .clicked()
                    {
                        self.chip = chip;
                        self.selected = None;
                        self.dirty = true;
                    }
                }
                ui.separator();
                let range_text = TIME_RANGES
                    .iter()
                    .find(|(days, _, _)| *days == self.days)
                    .map(|(_, zh, en)| if i18n::is_english() { *en } else { *zh })
                    .unwrap_or("全部时间");
                egui::ComboBox::from_id_salt("range")
                    .selected_text(range_text)
                    .width(110.0)
                    .show_ui(ui, |ui| {
                        for (days, zh, en) in TIME_RANGES {
                            let text = if i18n::is_english() { en } else { zh };
                            if ui.selectable_label(self.days == days, text).clicked() {
                                self.days = days;
                                self.dirty = true;
                            }
                        }
                    });

                let source_text = if self.source_filter.is_empty() {
                    t("全部来源", "All sources").to_string()
                } else {
                    i18n::source_label(&self.source_filter)
                };
                egui::ComboBox::from_id_salt("source")
                    .selected_text(source_text)
                    .width(130.0)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(self.source_filter.is_empty(), t("全部来源", "All sources")).clicked() {
                            self.source_filter.clear();
                            self.dirty = true;
                        }
                        let mut counts = self.counts_by_source();
                        counts.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
                        for (name, _group, count) in counts {
                            let label = format!("{}（{}）", i18n::source_label(&name), count);
                            if ui
                                .selectable_label(self.source_filter == name, label)
                                .clicked()
                            {
                                self.source_filter = name.clone();
                                self.dirty = true;
                            }
                        }
                    });

                let kind_text = if self.kind_filter.is_empty() {
                    t("全部类型", "All kinds").to_string()
                } else {
                    i18n::kind_label(&self.kind_filter)
                };
                egui::ComboBox::from_id_salt("kind")
                    .selected_text(kind_text)
                    .width(140.0)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(self.kind_filter.is_empty(), t("全部类型", "All kinds"))
                            .clicked()
                        {
                            self.kind_filter.clear();
                            self.dirty = true;
                        }
                        for (kind, count) in self.counts_by_kind() {
                            let label = format!("{}（{}）", i18n::kind_label(&kind), count);
                            if ui.selectable_label(self.kind_filter == kind, label).clicked() {
                                self.kind_filter = kind.clone();
                                self.dirty = true;
                            }
                        }
                    });

                ui.separator();
                let hint = t("搜索：程序 / 路径 / 域名 / 事件", "Search: program / path / domain / event");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.query)
                            .hint_text(hint)
                            .desired_width(240.0),
                    )
                    .changed()
                {
                    self.dirty = true;
                }
                if !self.query.is_empty() && ui.button("✕").clicked() {
                    self.query.clear();
                    self.dirty = true;
                }
                if self.day_filter.is_some() {
                    let day = self.day_filter.clone().unwrap_or_default();
                    if ui
                        .button(format!("{} {}", t("仅看", "Only"), day))
                        .on_hover_text(t("点击取消日期筛选", "Click to clear the day filter"))
                        .clicked()
                    {
                        self.day_filter = None;
                        self.dirty = true;
                    }
                }
            });
            ui.add_space(2.0);
        });

        egui::SidePanel::left("tree")
            .resizable(true)
            .default_width(236.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(t("数据源", "Data sources")).strong());
                let mut changed = false;
                if ui
                    .selectable_label(
                        self.source_filter.is_empty(),
                        format!("{}（{}）", t("全部记录", "All records"), self.total()),
                    )
                    .clicked()
                {
                    self.source_filter.clear();
                    changed = true;
                }
                if ui
                    .selectable_label(
                        self.chip == Chip::Alert,
                        format!("{}（{}）", t("告警", "Alerts"), self.alerts.len()),
                    )
                    .clicked()
                {
                    self.chip = Chip::Alert;
                    changed = true;
                }
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let counts = self.counts_by_source();
                    for group in ["用户行为", "系统事件", "设备与系统"] {
                        let items: Vec<&(String, String, usize)> =
                            counts.iter().filter(|(_, g, _)| g == group).collect();
                        if items.is_empty() {
                            continue;
                        }
                        let total: usize = items.iter().map(|(_, _, c)| *c).sum();
                        egui::CollapsingHeader::new(format!(
                            "{}（{}）",
                            i18n::group_label(group),
                            total
                        ))
                        .default_open(true)
                        .show(ui, |ui| {
                            for (name, _g, count) in items {
                                let label =
                                    format!("{}  {}", i18n::source_label(name), count);
                                if ui
                                    .selectable_label(self.source_filter == *name, label)
                                    .clicked()
                                {
                                    self.source_filter = name.clone();
                                    if self.chip == Chip::Alert {
                                        self.chip = Chip::All;
                                    }
                                    changed = true;
                                }
                            }
                        });
                    }
                });
                if changed {
                    self.selected = None;
                    self.dirty = true;
                }
            });

        // 详情放在右侧常驻显示：以前塞在底部，窗口一矮就被压成一条提示线，看起来像"没有详情"
        egui::SidePanel::right("detail")
            .resizable(true)
            .default_width(340.0)
            .min_width(260.0)
            .max_width(430.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                match self.current_event() {
                    None => {
                        ui.label(egui::RichText::new(t("详情", "Detail")).strong());
                        ui.add_space(4.0);
                        ui.weak(t(
                            "选中一条记录，这里显示它的全部字段与判定依据",
                            "Select a record to see every field and its evidence here",
                        ));
                    }
                    Some(ev) => {
                        let pairs = ev.detail_pairs();
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(t("详情", "Detail")).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .small_button(t("复制", "Copy"))
                                    .on_hover_text(t("复制本条全部字段", "Copy all fields of this record"))
                                    .clicked()
                                {
                                    let mut buf = String::new();
                                    for (k, v) in &pairs {
                                        buf.push_str(&format!("{}: {}\n", i18n::field_label(k), v));
                                    }
                                    ui.ctx().copy_text(buf);
                                }
                            });
                        });
                        ui.label(
                            egui::RichText::new(format!(
                                "{} · {}",
                                i18n::source_label(ev.source),
                                i18n::kind_label(&ev.kind)
                            ))
                            .strong(),
                        );
                        ui.label(
                            egui::RichText::new(format!(
                                "{} · {}",
                                i18n::precision_label(&ev.precision_text()),
                                ev.time_text()
                            ))
                            .weak()
                            .small(),
                        );
                        ui.separator();
                        let wrap_w = (ui.available_width() - 8.0).max(180.0);
                        egui::ScrollArea::vertical()
                            .id_salt("detail-scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_max_width(wrap_w);
                                for (key, value) in pairs {
                                    ui.label(
                                        egui::RichText::new(i18n::field_label(&key))
                                            .weak()
                                            .small(),
                                    );
                                    // 长路径必须换行，否则会把整个侧栏撑宽、把表格挤成三列
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(value).small().monospace(),
                                        )
                                        .wrap(),
                                    );
                                    ui.add_space(4.0);
                                }
                            });
                    }
                }
            });

        egui::TopBottomPanel::bottom("status").exact_height(24.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                let approx = self.events.iter().filter(|e| e.approx).count();
                let high = self.alerts.iter().filter(|a| a.kind == HIGH).count();
                let text = if i18n::is_english() {
                    format!(
                        "{} of {} shown · {} sources · {:.2}s · {} alerts ({} high) · {} approximate",
                        self.visible.len(),
                        self.total(),
                        self.reports.len(),
                        self.elapsed,
                        self.alerts.len(),
                        high,
                        approx
                    )
                } else {
                    format!(
                        "显示 {} / 共 {} 条 · {} 个数据源 · 耗时 {:.2}s · 告警 {}（高危 {}）· 近似时间 {} 条",
                        self.visible.len(),
                        self.total(),
                        self.reports.len(),
                        self.elapsed,
                        self.alerts.len(),
                        high,
                        approx
                    )
                };
                ui.label(egui::RichText::new(text).small().weak());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !self.status.is_empty() {
                        ui.label(egui::RichText::new(&self.status).small().weak());
                    }
                    if self.scanning {
                        ui.label(egui::RichText::new(t("采集中…", "Collecting…")).small().weak());
                    }
                });
            });
        });

        egui::TopBottomPanel::bottom("timeline")
            .resizable(false)
            .exact_height(112.0)
            .show(ctx, |ui| {
                let hist = self.day_histogram();
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(t("时间轴", "Timeline")).strong().small());
                    if let (Some(first), Some(last)) = (hist.first(), hist.last()) {
                        ui.weak(format!("{} → {}", first.0, last.0));
                    }
                    ui.weak(t("点柱子筛选那一天", "Click a bar to filter that day"));
                });
                if hist.is_empty() {
                    ui.weak(t("没有带时间的记录", "No records with a timestamp"));
                    return;
                }
                let max = hist.iter().map(|(_, c)| *c).max().unwrap_or(1).max(1);
                let bar_w = 14.0;
                let width = (hist.len() as f32 * (bar_w + 2.0)).max(ui.available_width());
                egui::ScrollArea::horizontal()
                    .id_salt("timeline-scroll")
                    .show(ui, |ui| {
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(width, 74.0),
                            egui::Sense::click(),
                        );
                        let painter = ui.painter_at(rect);
                        let mut hit: Option<String> = None;
                        for (i, (day, count)) in hist.iter().enumerate() {
                            let h = (68.0 * ((*count as f32) / (max as f32)).sqrt()).max(3.0);
                            let x = rect.left() + i as f32 * (bar_w + 2.0);
                            let bar = egui::Rect::from_min_max(
                                egui::pos2(x, rect.bottom() - h),
                                egui::pos2(x + bar_w, rect.bottom()),
                            );
                            let active = self.day_filter.as_deref() == Some(day.as_str());
                            let color = if active {
                                egui::Color32::from_rgb(240, 170, 70)
                            } else {
                                egui::Color32::from_rgb(90, 130, 190)
                            };
                            painter.rect_filled(bar, 2.0, color);
                            if let Some(pos) = response.hover_pos() {
                                if bar.expand2(egui::vec2(1.0, 0.0)).contains(pos) {
                                    hit = Some(format!("{day} · {count}"));
                                }
                            }
                        }
                        if let Some(pos) = response.hover_pos() {
                            let i = ((pos.x - rect.left()) / (bar_w + 2.0)).floor() as isize;
                            if i >= 0 && (i as usize) < hist.len() {
                                response.clone().on_hover_text(format!(
                                    "{} · {} {}",
                                    hist[i as usize].0,
                                    hist[i as usize].1,
                                    t("条", "records")
                                ));
                            }
                        }
                        if response.clicked() {
                            if let Some(pos) = response.interact_pointer_pos() {
                                let i = ((pos.x - rect.left()) / (bar_w + 2.0)).floor() as isize;
                                if i >= 0 && (i as usize) < hist.len() {
                                    let day = hist[i as usize].0.clone();
                                    self.day_filter = if self.day_filter.as_deref() == Some(&day) {
                                        None
                                    } else {
                                        Some(day)
                                    };
                                    self.selected = None;
                                    self.dirty = true;
                                }
                            }
                        }
                        let _ = hit;
                    });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            let header = [
                t("时间", "Time"),
                t("来源", "Source"),
                t("类型", "Kind"),
                t("主体", "Subject"),
                t("路径 / 目标", "Path / target"),
            ];
            let rows = self.visible.len();
            let mut clicked: Option<usize> = None;
            // 键盘也能选：搜索框没有焦点时，↑/↓ 逐条移动，避免只能靠鼠标
            let mut scroll_to: Option<usize> = None;
            if ctx.memory(|m| m.focused().is_none()) && rows > 0 {
                let step = if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                    1i64
                } else if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                    -1
                } else {
                    0
                };
                if step != 0 {
                    let cur = match self.selected {
                        Some(i) => i as i64,
                        None => -1 - step,
                    };
                    let next = (cur + step).clamp(0, rows as i64 - 1) as usize;
                    self.selected = Some(next);
                    scroll_to = Some(next);
                }
            }
            let mut builder = TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .column(Column::initial(140.0).at_least(120.0))
                .column(Column::initial(72.0).at_least(60.0))
                .column(Column::initial(92.0).at_least(72.0))
                .column(Column::initial(190.0).at_least(110.0))
                .column(Column::remainder().at_least(200.0));
            if let Some(row) = scroll_to {
                builder = builder.scroll_to_row(row, Some(egui::Align::Center));
            }
            builder
                .header(22.0, |mut head| {
                    for title in header {
                        head.col(|ui| {
                            ui.label(egui::RichText::new(title).strong());
                        });
                    }
                })
                .body(|body| {
                    body.rows(22.0, rows, |mut row| {
                        let idx = row.index();
                        row.set_selected(self.selected == Some(idx));
                        let Some(pos) = self.visible.get(idx) else { return };
                        let pool = if self.chip == Chip::Alert {
                            &self.alerts
                        } else {
                            &self.events
                        };
                        let Some(ev) = pool.get(*pos) else { return };
                        let cells = [
                            ev.time_text(),
                            i18n::source_label(ev.source),
                            i18n::kind_label(&ev.kind),
                            ev.name.clone(),
                            ev.target.clone(),
                        ];
                        for (i, text) in cells.into_iter().enumerate() {
                            row.col(|ui| {
                                let rich = if i == 2 {
                                    let color = match ev.kind.as_str() {
                                        HIGH => egui::Color32::from_rgb(230, 110, 110),
                                        "注意" => egui::Color32::from_rgb(230, 190, 100),
                                        "提示" => egui::Color32::from_rgb(120, 180, 220),
                                        _ => ui.visuals().text_color(),
                                    };
                                    egui::RichText::new(text).color(color)
                                } else {
                                    egui::RichText::new(text)
                                };
                                let resp = ui.add(
                                    egui::Label::new(rich)
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                );
                                // 每个单元格自己吃点击：之前只靠整行 response，点在文字上没反应
                                if resp.clicked() {
                                    clicked = Some(idx);
                                }
                            });
                        }
                        if row.response().clicked() {
                            clicked = Some(idx);
                        }
                    });
                });
            if let Some(idx) = clicked {
                self.selected = Some(idx);
            }
        });


    }
}

pub fn run(initial: ScanResult) -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([1000.0, 640.0])
            .with_title("LastActivity"),
        ..Default::default()
    };
    eframe::run_native(
        "LastActivity",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, initial)))),
    )
}
