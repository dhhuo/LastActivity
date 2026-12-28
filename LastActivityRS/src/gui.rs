//! 图形界面（egui）：左侧数据源树、中间六列表格、底部时间轴与详情面板。
//!
//! 与 Python 版保持同一套交互：快捷视图横向聚合、来源/类型/时间范围筛选、
//! 关键词搜索、点行看详情、双语切换、导出 CSV/JSON。

use crate::engine;
use crate::export;
use crate::i18n::{self, t};
use crate::model::{Event, ScanResult, HIGH};
use crate::theme;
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
        // 跟随系统：优先读注册表 AppsUseLightTheme（egui 的 system_theme 首帧常为 None，
        // 以前会因此落到深色）；读不到才退回 egui 的判断。LASTACTIVITY_THEME 可强制钉死。
        let fallback_dark = !matches!(cc.egui_ctx.system_theme(), Some(egui::Theme::Light));
        let mode = match std::env::var("LASTACTIVITY_THEME").ok().as_deref() {
            Some("dark") => theme::Mode::Dark,
            Some("light") => theme::Mode::Light,
            _ => theme::Mode::Auto,
        };
        theme::apply_mode(mode, fallback_dark);
        theme::apply(&cc.egui_ctx);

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

    fn chip_count(&self, chip: Chip) -> usize {
        if chip == Chip::Alert {
            return self.alerts.len();
        }
        match chip.category() {
            None => self.events.len(),
            Some(cat) => self.events.iter().filter(|e| e.category() == Some(cat)).count(),
        }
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
        // 跟随当前视图：视图/告警切换后，左栏数字跟着变，
        // 避免出现"点了某个数据源却是 0 条"的困惑。
        let cat = self.chip.category();
        let mut out: Vec<(String, String, usize)> = Vec::new();
        for report in &self.reports {
            let count = if self.chip == Chip::Alert {
                self.alerts
                    .iter()
                    .filter(|e| e.source == report.source)
                    .count()
            } else if let Some(cat) = cat {
                self.events
                    .iter()
                    .filter(|e| e.source == report.source && e.category() == Some(cat))
                    .count()
            } else {
                report.count
            };
            out.push((
                report.source.to_string(),
                report.group.to_string(),
                count,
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
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // 全透明：让窗口后面的桌面（经系统模糊）透出来
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        crate::glass::enable(theme::is_dark());
        // 跟随系统模式下，系统改了深浅色会自动跟上（约 2 秒复查一次）
        if theme::mode() == theme::Mode::Auto {
            if theme::sync_system() {
                crate::glass::enable(theme::is_dark());
            }
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
        // eframe 会按系统主题重置 visuals，每帧重申一次自己的样式
        theme::apply(ctx);
        window_resize(ctx);
        theme::paint_backdrop(ctx);
        self.poll_scan();
        if self.dirty {
            self.rebuild();
        }

        // ------------------------------------------------ 顶部品牌栏
        egui::TopBottomPanel::top("header")
            .frame(
                egui::Frame::none().inner_margin(egui::Margin::symmetric(16.0, 10.0)),
            )
            .show(ctx, |ui| {
                // 无系统标题栏：整条顶部既是标题栏（可拖拽 / 双击最大化），也放窗口按钮
                let full = ui.max_rect();
                let drag_rect = egui::Rect::from_min_max(
                    full.left_top(),
                    egui::pos2(full.right() - 420.0, full.bottom()),
                );
                let drag = ui.interact(
                    drag_rect,
                    egui::Id::new("win-drag"),
                    egui::Sense::click_and_drag(),
                );
                if drag.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag.double_clicked() {
                    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
                }
                ui.horizontal_centered(|ui| {
                    let pal = theme::p();
                    // 先排右侧按钮组，占掉它需要的宽度，剩下的才给左边品牌区；
                    // 这样窗口窄的时候是标题让位，而不是两组东西叠在一起。
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            window_buttons(ui, ctx);
                            ui.add_space(4.0);
                            let lang = if i18n::is_english() { "中文" } else { "EN" };
                            if theme::ghost_button(ui, lang).clicked() {
                                i18n::toggle();
                                self.status.clear();
                            }
                            let theme_label = match theme::mode() {
                                theme::Mode::Auto => t("跟随系统", "System"),
                                theme::Mode::Dark => t("深色", "Dark"),
                                theme::Mode::Light => t("浅色", "Light"),
                            };
                            if theme::soft_button(ui, theme_label)
                                .on_hover_text(t(
                                    "主题：跟随系统 / 深色 / 浅色（点击循环）",
                                    "Theme: system / dark / light (click to cycle)",
                                ))
                                .clicked()
                            {
                                let next = match theme::mode() {
                                    theme::Mode::Auto => theme::Mode::Dark,
                                    theme::Mode::Dark => theme::Mode::Light,
                                    theme::Mode::Light => theme::Mode::Auto,
                                };
                                theme::apply_mode(next, theme::is_dark());
                                crate::glass::enable(theme::is_dark());
                                theme::apply(ctx);
                            }
                            if theme::primary_button(ui, t("重新扫描", "Rescan"))
                                .on_hover_text(t(
                                    "重新采集全部数据源",
                                    "Collect every source again",
                                ))
                                .clicked()
                            {
                                self.rescan(ctx);
                            }
                            if theme::ghost_button(ui, "CSV")
                                .on_hover_text(t("导出当前结果 CSV", "Export current rows as CSV"))
                                .clicked()
                            {
                                self.export("csv");
                            }
                            if theme::ghost_button(ui, "JSON")
                                .on_hover_text(t("导出当前结果 JSON", "Export current rows as JSON"))
                                .clicked()
                            {
                                self.export("json");
                            }
                            if self.scanning {
                                ui.spinner();
                                ui.label(
                                    egui::RichText::new(t("正在采集…", "Scanning…"))
                                        .size(11.5)
                                        .color(theme::p().amber),
                                );
                            }

                            // ---------------------------------- 左侧品牌区
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let (mark, _) = ui.allocate_exact_size(
                                        egui::vec2(34.0, 34.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(
                                        mark,
                                        egui::Rounding::same(11.0),
                                        pal.accent,
                                    );
                                    ui.painter().text(
                                        mark.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "LA",
                                        egui::FontId::proportional(14.0),
                                        egui::Color32::WHITE,
                                    );
                                    ui.add_space(6.0);

                                    let room = ui.available_width();
                                    let title_w = ui
                                        .fonts(|f| {
                                            f.layout_no_wrap(
                                                "LastActivity".to_owned(),
                                                egui::FontId::proportional(19.0),
                                                egui::Color32::WHITE,
                                            )
                                            .size()
                                            .x
                                        });
                                    if room > title_w + 74.0 {
                                        let sub_w = ui
                                            .fonts(|f| {
                                                f.layout_no_wrap(
                                                    t(
                                                        "本机活动汇总 · 多数据源取证",
                                                        "Local activity forensics · multi-source",
                                                    )
                                                    .to_string(),
                                                    egui::FontId::proportional(11.0),
                                                    egui::Color32::WHITE,
                                                )
                                                .size()
                                                .x
                                            });
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new("LastActivity")
                                                        .size(19.0)
                                                        .strong()
                                                        .color(pal.text),
                                                );
                                                theme::pill(
                                                    ui,
                                                    &format!("v{}", crate::VERSION),
                                                    pal.accent,
                                                );
                                            });
                                            // 副标题放不下就只留主标题，绝不压到按钮上
                                            if room > sub_w.max(title_w) + 24.0 && sub_w > 0.0 {
                                                ui.label(
                                                    egui::RichText::new(t(
                                                        "本机活动汇总 · 多数据源取证",
                                                        "Local activity forensics · multi-source",
                                                    ))
                                                    .size(11.0)
                                                    .color(pal.text_faint),
                                                );
                                            }
                                        });
                                    }
                                },
                            );
                        },
                    );
                });
            });

        // ------------------------------------------------ 搜索与下拉筛选
        egui::TopBottomPanel::top("toolbar")
            .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(10.0, 2.0)))
            .show(ctx, |ui| {
                theme::card(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    egui::Frame::none()
                        .fill(theme::p().field_fill)
                        .stroke(egui::Stroke::new(1.0, theme::p().field_stroke))
                        .rounding(egui::Rounding::same(theme::PILL))
                        .inner_margin(egui::Margin::symmetric(12.0, 5.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                theme::search_icon(ui, theme::p().text_faint);
                                let hint = t(
                                    "搜索 程序 / 路径 / 域名 / 事件",
                                    "Search program / path / domain / event",
                                );
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut self.query)
                                            .hint_text(hint)
                                            .desired_width(266.0)
                                            .frame(false),
                                    )
                                    .changed()
                                {
                                    self.dirty = true;
                                }
                                if !self.query.is_empty() && ui.small_button("✕").clicked() {
                                    self.query.clear();
                                    self.dirty = true;
                                }
                            });
                        });

                    ui.add_space(4.0);
                    ui.scope(|ui| {
                        ui.spacing_mut().button_padding = egui::vec2(11.0, 6.0);
                        // 下拉框改成胶囊描边，去掉默认灰底
                        let pal = theme::p();
                        let pill = egui::Rounding::same(theme::PILL);
                        let v = ui.visuals_mut();
                        v.widgets.inactive.bg_fill = pal.card;
                        v.widgets.inactive.weak_bg_fill = pal.card;
                        v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, pal.line);
                        v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, pal.text_dim);
                        v.widgets.inactive.rounding = pill;
                        v.widgets.hovered.bg_fill = pal.row_hover;
                        v.widgets.hovered.weak_bg_fill = pal.row_hover;
                        v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, pal.accent_soft);
                        v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, pal.text);
                        v.widgets.hovered.rounding = pill;
                        v.widgets.active.bg_fill = pal.row_hover;
                        v.widgets.active.weak_bg_fill = pal.row_hover;
                        v.widgets.active.bg_stroke = egui::Stroke::new(1.0, pal.accent);
                        v.widgets.active.fg_stroke = egui::Stroke::new(1.0, pal.text);
                        v.widgets.active.rounding = pill;
                        v.widgets.open.bg_fill = pal.row_hover;
                        v.widgets.open.weak_bg_fill = pal.row_hover;
                        v.widgets.open.bg_stroke = egui::Stroke::new(1.0, pal.accent_soft);
                        v.widgets.open.rounding = pill;
                        let range_text = TIME_RANGES
                            .iter()
                            .find(|(days, _, _)| *days == self.days)
                            .map(|(_, zh, en)| if i18n::is_english() { *en } else { *zh })
                            .unwrap_or("全部时间");
                        egui::ComboBox::from_id_salt("range")
                            .selected_text(egui::RichText::new(range_text).size(12.0))
                            .width(108.0)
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
                            .selected_text(egui::RichText::new(source_text).size(12.0))
                            .width(126.0)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        self.source_filter.is_empty(),
                                        t("全部来源", "All sources"),
                                    )
                                    .clicked()
                                {
                                    self.source_filter.clear();
                                    self.dirty = true;
                                }
                                let mut counts = self.counts_by_source();
                                counts.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
                                for (name, _group, count) in counts {
                                    let label =
                                        format!("{}（{}）", i18n::source_label(&name), count);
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
                            .selected_text(egui::RichText::new(kind_text).size(12.0))
                            .width(132.0)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        self.kind_filter.is_empty(),
                                        t("全部类型", "All kinds"),
                                    )
                                    .clicked()
                                {
                                    self.kind_filter.clear();
                                    self.dirty = true;
                                }
                                for (kind, count) in self.counts_by_kind() {
                                    let label =
                                        format!("{}（{}）", i18n::kind_label(&kind), count);
                                    if ui.selectable_label(self.kind_filter == kind, label).clicked()
                                    {
                                        self.kind_filter = kind.clone();
                                        self.dirty = true;
                                    }
                                }
                            });
                    });

                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if let Some(day) = self.day_filter.clone() {
                                if theme::pill(ui, &format!("✕  {day}"), theme::p().amber)
                                    .on_hover_text(t(
                                        "取消这一天的时间筛选",
                                        "Clear the day filter",
                                    ))
                                    .clicked()
                                {
                                    self.day_filter = None;
                                    self.dirty = true;
                                }
                            }
                            let counted = theme::hint_if_fits(
                                ui,
                                &format!("{} {}", self.visible.len(), t("条命中", "matches")),
                            );
                            if !counted {
                                // 实在放不下就只留数字，不溢出到窗口外
                                theme::hint_if_fits(ui, &self.visible.len().to_string());
                            }
                        },
                    );
                });
                });
            });

        // ------------------------------------------------ 快捷视图
        egui::TopBottomPanel::top("views")
            .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(10.0, 0.0)))
            .show(ctx, |ui| {
                theme::card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for chip in [
                        Chip::All,
                        Chip::Run,
                        Chip::Open,
                        Chip::Alert,
                        Chip::Driver,
                        Chip::Maint,
                    ] {
                        if theme::chip(ui, self.chip == chip, chip.label(), Some(self.chip_count(chip)))
                            .clicked()
                        {
                            self.chip = chip;
                            self.selected = None;
                            self.dirty = true;
                        }
                    }
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            theme::hint_if_fits(
                                ui,
                                t(
                                    "快捷键：↑ ↓ 逐条查看 · 点列头可拖拽调宽",
                                    "↑ ↓ to walk rows · drag a header edge to resize",
                                ),
                            );
                        },
                    );
                });
                });
            });

        // ------------------------------------------------ 底部状态栏
        egui::TopBottomPanel::bottom("status")
            .exact_height(28.0)
            .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(20.0, 4.0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let approx = self.events.iter().filter(|e| e.approx).count();
                    let high = self.alerts.iter().filter(|a| a.kind == HIGH).count();
                    let stats = [
                        (
                            format!("{} / {}", self.visible.len(), self.total()),
                            theme::p().accent,
                        ),
                        (
                            format!("{} {}", self.reports.len(), t("个数据源", "sources")),
                            theme::p().text_dim,
                        ),
                        (format!("{:.2}s", self.elapsed), theme::p().text_dim),
                        (
                            format!("{} {}（{}）", t("告警", "alerts"), self.alerts.len(), high),
                            if high > 0 { theme::p().red } else { theme::p().amber },
                        ),
                        (
                            format!("{} {}", approx, t("条近似时间", "approx")),
                            theme::p().text_faint,
                        ),
                    ];
                    for (i, (text, color)) in stats.iter().enumerate() {
                        if i > 0 {
                            ui.label(
                                egui::RichText::new("·")
                                    .size(11.0)
                                    .color(theme::p().text_faint),
                            );
                        }
                        ui.label(egui::RichText::new(text).size(11.0).monospace().color(*color));
                    }
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if !self.status.is_empty() {
                                ui.label(
                                    egui::RichText::new(&self.status)
                                        .size(11.0)
                                        .color(theme::p().green),
                                );
                            }
                            if self.scanning {
                                ui.label(
                                    egui::RichText::new(t("采集中…", "Collecting…"))
                                        .size(11.0)
                                        .color(theme::p().amber),
                                );
                            }
                        },
                    );
                });
            });

        // ------------------------------------------------ 时间轴（整宽）
        egui::TopBottomPanel::bottom("timeline")
            .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(10.0, 2.0)))
            .show(ctx, |ui| {
                theme::card(ui, |ui| {
                let hist = self.day_histogram();
                ui.horizontal(|ui| {
                    theme::card_title(ui, t("时间轴", "Timeline"));
                    if let (Some(first), Some(last)) = (hist.first(), hist.last()) {
                        theme::hint(ui, &format!("{}  →  {}", first.0, last.0));
                    }
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            theme::hint(
                                ui,
                                t("点柱子按天筛选", "Click a bar to filter that day"),
                            );
                        },
                    );
                });
                if hist.is_empty() {
                    theme::hint(ui, t("没有带时间的记录", "No records with a timestamp"));
                    return;
                }
                let max = hist.iter().map(|(_, c)| *c).max().unwrap_or(1).max(1);
                let full = ui.available_width();
                let n = hist.len() as f32;
                let slot = (full / n).clamp(4.0, 30.0);
                let bar_w = (slot - 2.0).clamp(3.0, 26.0);
                let width = (n * slot).max(full);
                egui::ScrollArea::horizontal()
                    .id_salt("timeline-scroll")
                    .show(ui, |ui| {
                        let (rect, response) =
                            ui.allocate_exact_size(egui::vec2(width, 62.0), egui::Sense::click());
                        let painter = ui.painter_at(rect);
                        painter.hline(
                            rect.x_range(),
                            rect.bottom() - 0.5,
                            egui::Stroke::new(1.0, theme::p().line),
                        );
                        let hover_x = response.hover_pos().map(|p| p.x);
                        for (i, (day, count)) in hist.iter().enumerate() {
                            let h = (56.0 * ((*count as f32) / (max as f32)).sqrt()).max(2.5);
                            let x = rect.left() + i as f32 * slot;
                            let bar = egui::Rect::from_min_max(
                                egui::pos2(x, rect.bottom() - h),
                                egui::pos2(x + bar_w, rect.bottom()),
                            );
                            let active = self.day_filter.as_deref() == Some(day.as_str());
                            let hovered = hover_x
                                .map(|hx| hx >= bar.left() - 1.0 && hx <= bar.right() + 1.0)
                                .unwrap_or(false);
                            let color = if active {
                                theme::p().amber
                            } else if hovered {
                                theme::p().accent
                            } else {
                                let pal = theme::p();
                                egui::Color32::from_rgba_unmultiplied(
                                    pal.accent.r(),
                                    pal.accent.g(),
                                    pal.accent.b(),
                                    120,
                                )
                            };
                            painter.rect_filled(bar, egui::Rounding::same(2.0), color);
                            if active || hovered {
                                // 顶部再压一道亮边，像玻璃上的高光
                                painter.rect_filled(
                                    egui::Rect::from_min_size(
                                        bar.min,
                                        egui::vec2(bar.width(), 2.0),
                                    ),
                                    egui::Rounding::same(1.0),
                                    egui::Color32::from_rgba_unmultiplied(255, 255, 255, 110),
                                );
                            }
                        }
                        if let Some(pos) = response.hover_pos() {
                            let i = ((pos.x - rect.left()) / slot).floor() as isize;
                            if i >= 0 && (i as usize) < hist.len() {
                                response.clone().on_hover_text(format!(
                                    "{} · {} {}",
                                    hist[i as usize].0,
                                    hist[i as usize].1,
                                    t("条记录", "records")
                                ));
                            }
                        }
                        if response.clicked() {
                            if let Some(pos) = response.interact_pointer_pos() {
                                let i = ((pos.x - rect.left()) / slot).floor() as isize;
                                if i >= 0 && (i as usize) < hist.len() {
                                    let day = hist[i as usize].0.clone();
                                    self.day_filter =
                                        if self.day_filter.as_deref() == Some(&day) {
                                            None
                                        } else {
                                            Some(day)
                                        };
                                    self.selected = None;
                                    self.dirty = true;
                                }
                            }
                        }
                    });
                });
            });

        // ------------------------------------------------ 左侧数据源
        egui::SidePanel::left("tree")
            .resizable(true)
            .default_width(236.0)
            .min_width(196.0)
            .max_width(330.0)
            .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(4.0, 0.0)))
            .show(ctx, |ui| {
                theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    theme::card_title(ui, t("类别筛选", "Categories"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        theme::hint(ui, t("全选", "All"));
                    });
                });
                ui.add_space(6.0);
                let mut changed = false;
                if theme::nav_row(
                    ui,
                    self.source_filter.is_empty() && self.chip != Chip::Alert,
                    t("全部记录", "All records"),
                    self.total(),
                    0.0,
                    theme::p().accent,
                    false,
                )
                .clicked()
                {
                    self.source_filter.clear();
                    self.chip = Chip::All;
                    changed = true;
                }
                if theme::nav_row(
                    ui,
                    self.chip == Chip::Alert,
                    t("告警", "Alerts"),
                    self.alerts.len(),
                    0.0,
                    theme::p().red,
                    false,
                )
                .clicked()
                {
                    self.chip = Chip::Alert;
                    // 进告警视图时清掉来源筛选，否则会很可能是空列表
                    self.source_filter.clear();
                    changed = true;
                }
                ui.add_space(8.0);
                ui.painter().hline(
                    ui.available_rect_before_wrap().x_range(),
                    ui.cursor().top(),
                    egui::Stroke::new(1.0, theme::p().line_soft),
                );
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let counts = self.counts_by_source();
                        for group in ["用户行为", "系统事件", "设备与系统"] {
                            let items: Vec<&(String, String, usize)> =
                                counts.iter().filter(|(_, g, _)| g == group).collect();
                            if items.is_empty() {
                                continue;
                            }
                            let total: usize = items.iter().map(|(_, _, c)| *c).sum();
                            let header = format!("{}  {}", i18n::group_label(group), total);
                            egui::CollapsingHeader::new(
                                egui::RichText::new(header).size(11.5).color(theme::group_color(group)),
                            )
                            .default_open(true)
                            .show(ui, |ui| {
                                for (i, (name, g, count)) in items.into_iter().enumerate() {
                                    if theme::nav_row(
                                        ui,
                                        self.source_filter == *name,
                                        i18n::source_label(name).as_str(),
                                        *count,
                                        2.0,
                                        theme::source_color(name),
                                        i % 2 == 1,
                                    )
                                    .clicked()
                                    {
                                        self.source_filter = name.clone();
                                        // 点数据源 = 看这个源的全部记录，所以把视图胶囊切回「全部」，
                                        // 否则「运行程序」∩「浏览器」这类交集很容易是空的
                                        self.chip = Chip::All;
                                        changed = true;
                                    }
                                }
                            });
                        }
                        ui.add_space(14.0);
                    });
                if changed {
                    self.selected = None;
                    self.dirty = true;
                }
                });
            });

        // ------------------------------------------------ 右侧详情
        egui::SidePanel::right("detail")
            .resizable(true)
            .default_width(352.0)
            .min_width(288.0)
            .max_width(460.0)
            .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(4.0, 0.0)))
            .show(ctx, |ui| {
                theme::card(ui, |ui| {
                let mut copy_buf: Option<String> = None;
                ui.horizontal(|ui| {
                    theme::card_title(ui, t("记录详情", "Detail"));
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if self.current_event().is_some()
                                && theme::ghost_button(ui, t("复制", "Copy"))
                                    .on_hover_text(t(
                                        "复制本条全部字段",
                                        "Copy every field of this record",
                                    ))
                                    .clicked()
                            {
                                if let Some(ev) = self.current_event() {
                                    let mut buf = String::new();
                                    for (k, v) in ev.detail_pairs() {
                                        buf.push_str(&format!(
                                            "{}: {}\n",
                                            i18n::field_label(&k),
                                            v
                                        ));
                                    }
                                    copy_buf = Some(buf);
                                }
                            }
                        },
                    );
                });
                ui.add_space(6.0);

                match self.current_event() {
                    None => {
                        theme::inner_panel(ui, |ui| {
                            theme::hint(
                                ui,
                                t(
                                    "选中一条记录，这里显示它的全部字段与判定依据。",
                                    "Select a record to see every field and its evidence here.",
                                ),
                            );
                        });
                    }
                    Some(ev) => {
                        let source = i18n::source_label(ev.source).to_string();
                        let kind = i18n::kind_label(&ev.kind).to_string();
                        let color = theme::kind_color(&ev.kind);
                        let pairs = ev.detail_pairs();
                        let time_text = ev.time_text();
                        let precision = i18n::precision_label(&ev.precision_text()).to_string();
                        let name = ev.name.clone();
                        let target = ev.target.clone();
                        let summary = ev.detail.clone();

                        theme::inner_panel(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                theme::pill_outline(ui, &source, theme::source_color(ev.source));
                                theme::pill_outline(ui, &kind, color);
                            });
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new(&time_text)
                                    .size(24.0)
                                    .monospace()
                                    .strong()
                                    .color(theme::p().text),
                            );
                            ui.label(
                                egui::RichText::new(&precision)
                                    .size(10.5)
                                    .color(theme::p().amber.gamma_multiply(0.9)),
                            );
                        });
                        ui.add_space(8.0);
                        let wrap_w = (ui.available_width() - 6.0).max(180.0);
                        egui::ScrollArea::vertical()
                            .id_salt("detail-scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_max_width(wrap_w);
                                theme::inner_panel(ui, |ui| {
                                    theme::field(ui, &i18n::field_label("主体"), &name, false);
                                    theme::field(
                                        ui,
                                        &i18n::field_label("路径 / 目标"),
                                        if target.is_empty() { "—" } else { &target },
                                        true,
                                    );
                                    theme::field(
                                        ui,
                                        &i18n::field_label("摘要"),
                                        if summary.is_empty() { "—" } else { &summary },
                                        false,
                                    );
                                    for (key, value) in pairs {
                                        // 时间、主体、路径、摘要在上面已经用大字号展示过
                                        if matches!(
                                            key.as_str(),
                                            "时间" | "时间精度" | "主体" | "路径 / 目标" | "摘要"
                                        ) {
                                            continue;
                                        }
                                        theme::field(ui, &i18n::field_label(&key), &value, false);
                                    }
                                });
                            });
                    }
                }

                if let Some(buf) = copy_buf {
                    ui.ctx().copy_text(buf);
                }
                });
            });

        // ------------------------------------------------ 主表格
        egui::CentralPanel::default()
            .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(4.0, 0.0)))
            .show(ctx, |ui| {
                theme::card(ui, |ui| {
                let header = [
                    t("时间", "Time"),
                    t("来源", "Source"),
                    t("类型", "Kind"),
                    t("主体", "Subject"),
                    t("路径 / 目标", "Path / target"),
                ];
                let rows = self.visible.len();
                if rows == 0 {
                    // 把"到底是哪个条件把结果筛没了"直接写出来，并给一键清除
                    let mut conds: Vec<String> = Vec::new();
                    if self.chip != Chip::All {
                        conds.push(format!(
                            "{}「{}」",
                            t("视图", "View"),
                            self.chip.label()
                        ));
                    }
                    if !self.source_filter.is_empty() {
                        conds.push(format!(
                            "{}「{}」",
                            t("来源", "Source"),
                            i18n::source_label(&self.source_filter)
                        ));
                    }
                    if !self.kind_filter.is_empty() {
                        conds.push(format!(
                            "{}「{}」",
                            t("类型", "Kind"),
                            i18n::kind_label(&self.kind_filter)
                        ));
                    }
                    if !self.query.is_empty() {
                        conds.push(format!("{}「{}」", t("搜索", "Search"), self.query));
                    }
                    if self.days > 0 {
                        conds.push(format!("{} {}d", t("时间", "Range"), self.days));
                    }
                    if let Some(day) = &self.day_filter {
                        conds.push(format!("{} {}", t("日期", "Day"), day));
                    }
                    let why = conds.join(" · ");
                    let mut cleared = false;
                    ui.vertical_centered(|ui| {
                        ui.add_space(56.0);
                        ui.label(
                            egui::RichText::new(t("当前条件下没有记录", "No records match"))
                                .size(14.0)
                                .color(theme::p().text_dim),
                        );
                        if !why.is_empty() {
                            theme::hint(
                                ui,
                                &format!("{}：{}", t("生效中的条件", "Active filters"), why),
                            );
                        }
                        theme::hint(
                            ui,
                            t(
                                "试试切回「全部」视图、清空搜索词或调整时间范围",
                                "Try switching back to All, clearing the search, or widening the range",
                            ),
                        );
                        ui.add_space(10.0);
                        if theme::primary_button(ui, t("清除全部筛选", "Clear filters")).clicked() {
                            cleared = true;
                        }
                    });
                    if cleared {
                        self.chip = Chip::All;
                        self.source_filter.clear();
                        self.kind_filter.clear();
                        self.query.clear();
                        self.day_filter = None;
                        self.days = 0;
                        self.selected = None;
                        self.dirty = true;
                        self.rebuild();
                    }
                    return;
                }
                let mut clicked: Option<usize> = None;
                // 键盘也能选：搜索框没有焦点时，↑/↓ 逐条移动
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
                // 表格默认会画列分隔线，这里压到几乎看不见，靠留白分列
                ui.visuals_mut().widgets.noninteractive.bg_stroke =
                    egui::Stroke::new(1.0, egui::Color32::TRANSPARENT);
                // 行分隔线用外层画笔，逐行补一条极浅的线
                let mut builder = TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::initial(146.0).at_least(124.0))
                    .column(Column::initial(74.0).at_least(62.0))
                    .column(Column::initial(96.0).at_least(78.0))
                    .column(Column::initial(190.0).at_least(110.0))
                    .column(Column::remainder().at_least(200.0));
                if let Some(row) = scroll_to {
                    builder = builder.scroll_to_row(row, Some(egui::Align::Center));
                }
                builder
                    .header(theme::HEAD_H, |mut head| {
                        for title in header {
                            head.col(|ui| {
                                let rect = ui.max_rect().expand2(egui::vec2(8.0, 3.0));
                                ui.painter().rect_filled(rect, 0.0, theme::p().head_bg);
                                ui.painter().hline(
                                    rect.x_range(),
                                    rect.bottom() - 0.5,
                                    egui::Stroke::new(1.0, theme::p().line_soft),
                                );
                                ui.label(
                                    egui::RichText::new(title)
                                        .size(11.0)
                                        .color(theme::p().text_faint),
                                );
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(theme::ROW_H, rows, |mut row| {
                            let idx = row.index();
                            row.set_selected(self.selected == Some(idx));
                            let Some(pos) = self.visible.get(idx) else {
                                return;
                            };
                            let pool = if self.chip == Chip::Alert {
                                &self.alerts
                            } else {
                                &self.events
                            };
                            let Some(ev) = pool.get(*pos) else {
                                return;
                            };
                            let selected = self.selected == Some(idx);
                            let texts = [
                                ev.time_text(),
                                i18n::source_label(ev.source).to_string(),
                                i18n::kind_label(&ev.kind).to_string(),
                                ev.name.clone(),
                                ev.target.clone(),
                            ];
                            let kind_color = theme::kind_color(&ev.kind);
                            let src_color = theme::source_color(ev.source);
                            for (i, text) in texts.into_iter().enumerate() {
                                row.col(|ui| {
                                    let resp = match i {
                                        0 => ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(text)
                                                    .size(11.5)
                                                    .monospace()
                                                    .color(if selected {
                                                        theme::p().accent
                                                    } else {
                                                        theme::p().text_dim
                                                    }),
                                            )
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                        ),
                                        1 => ui
                                            .horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 6.0;
                                                let (dot, _) = ui.allocate_exact_size(
                                                    egui::vec2(7.0, 7.0),
                                                    egui::Sense::hover(),
                                                );
                                                ui.painter().circle_filled(
                                                    dot.center(),
                                                    3.4,
                                                    src_color,
                                                );
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(text)
                                                            .size(11.5)
                                                            .color(src_color),
                                                    )
                                                    .truncate()
                                                    .sense(egui::Sense::click()),
                                                )
                                            })
                                            .inner,
                                        2 => theme::pill(ui, &text, kind_color),
                                        3 => ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(text)
                                                    .size(12.0)
                                                    .color(theme::p().text),
                                            )
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                        ),
                                        _ => ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(text)
                                                    .size(11.0)
                                                    .monospace()
                                                    .color(theme::p().text_faint),
                                            )
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                        ),
                                    };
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
            });
    }
}

/// 自绘窗口按钮：最小化 / 最大化 / 关闭。图标手绘，避免内置字体缺字形。
fn window_buttons(ui: &mut egui::Ui, ctx: &egui::Context) {
    let pal = theme::p();
    // 从右到左排：关闭 → 最大化 → 最小化
    for kind in [2u8, 1u8, 0u8] {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 24.0), egui::Sense::click());
        let hovered = resp.hovered();
        let is_close = kind == 2;
        let bg = if hovered {
            if is_close {
                pal.red
            } else {
                pal.surface3
            }
        } else {
            egui::Color32::TRANSPARENT
        };
        let painter = ui.painter();
        painter.rect_filled(rect, egui::Rounding::same(8.0), bg);
        let c = rect.center();
        let color = if hovered && is_close {
            egui::Color32::WHITE
        } else {
            pal.text_dim
        };
        let stroke = egui::Stroke::new(1.4, color);
        match kind {
            0 => {
                painter.hline((c.x - 5.0)..=(c.x + 5.0), c.y, stroke);
            }
            1 => {
                painter.rect_stroke(
                    egui::Rect::from_center_size(c, egui::vec2(9.5, 9.5)),
                    egui::Rounding::same(2.0),
                    stroke,
                );
            }
            _ => {
                painter.line_segment(
                    [
                        egui::pos2(c.x - 4.5, c.y - 4.5),
                        egui::pos2(c.x + 4.5, c.y + 4.5),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        egui::pos2(c.x + 4.5, c.y - 4.5),
                        egui::pos2(c.x - 4.5, c.y + 4.5),
                    ],
                    stroke,
                );
            }
        }
        if resp.clicked() {
            match kind {
                0 => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                1 => {
                    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
                }
                _ => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            }
        }
    }
}

/// 没有系统边框，自己判定窗口四边 / 四角，让拖拽能改大小。
fn window_resize(ctx: &egui::Context) {
    use egui::{CursorIcon, ViewportCommand};
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let rect = ctx.screen_rect();
    let Some(pos) = ctx.pointer_hover_pos() else {
        return;
    };
    if !rect.contains(pos) {
        return;
    }
    let m = 5.0;
    let left = pos.x < rect.left() + m;
    let right = pos.x > rect.right() - m;
    let top = pos.y < rect.top() + m;
    let bottom = pos.y > rect.bottom() - m;
    if !(left || right || top || bottom) {
        return;
    }
    let (dir, icon) = match (left, right, top, bottom) {
        (true, _, true, _) => (egui::viewport::ResizeDirection::NorthWest, CursorIcon::ResizeNwSe),
        (_, true, true, _) => (egui::viewport::ResizeDirection::NorthEast, CursorIcon::ResizeNeSw),
        (true, _, _, true) => (egui::viewport::ResizeDirection::SouthWest, CursorIcon::ResizeNeSw),
        (_, true, _, true) => (egui::viewport::ResizeDirection::SouthEast, CursorIcon::ResizeNwSe),
        (true, _, _, _) => (egui::viewport::ResizeDirection::West, CursorIcon::ResizeHorizontal),
        (_, true, _, _) => (egui::viewport::ResizeDirection::East, CursorIcon::ResizeHorizontal),
        (_, _, true, _) => (egui::viewport::ResizeDirection::North, CursorIcon::ResizeVertical),
        _ => (egui::viewport::ResizeDirection::South, CursorIcon::ResizeVertical),
    };
    ctx.set_cursor_icon(icon);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

/// 把启动信息写到 %LOCALAPPDATA%\LastActivityRS\startup.log，方便在
/// 虚拟机/没有控制台的机器上排查“双击没反应”。
pub fn startup_log(msg: &str) {
    let Ok(base) = std::env::var("LOCALAPPDATA") else {
        return;
    };
    let dir = std::path::Path::new(&base).join("LastActivityRS");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("startup.log"))
    {
        use std::io::Write;
        let _ = writeln!(
            f,
            "[{}] {}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            msg
        );
    }
}

/// 选渲染后端：正常显卡用 glow(OpenGL)；虚拟机/远程桌面里只有
/// OpenGL 1.1 软件实现时改成 wgpu(DX12/WARP)，否则界面根本起不来。
fn renderer_plan() -> Vec<eframe::Renderer> {
    if let Ok(forced) = std::env::var("LASTACTIVITY_RENDERER") {
        let f = forced.trim().to_ascii_lowercase();
        if f == "wgpu" {
            startup_log("渲染后端：wgpu（环境变量指定）");
            return vec![eframe::Renderer::Wgpu];
        }
        if f == "glow" {
            startup_log("渲染后端：glow（环境变量指定）");
            return vec![eframe::Renderer::Glow];
        }
    }
    match crate::glprobe::major_version() {
        Some(v) if v >= 2 => {
            startup_log(&format!("探测到 OpenGL {v}.x，使用 glow"));
            vec![eframe::Renderer::Glow, eframe::Renderer::Wgpu]
        }
        Some(v) => {
            startup_log(&format!("只探测到 OpenGL {v}.x（软件实现），改用 wgpu"));
            vec![eframe::Renderer::Wgpu]
        }
        None => {
            startup_log("没能创建 OpenGL 上下文，先试 glow 再退到 wgpu");
            vec![eframe::Renderer::Glow, eframe::Renderer::Wgpu]
        }
    }
}

/// 所有后端都失败时弹个框，避免“双击没反应、什么提示都没有”。
fn fatal_dialog(msg: &str) {
    use std::os::windows::ffi::OsStrExt;
    let wide = |s: &str| -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    };
    let text = wide(msg);
    let title = wide("LastActivity 启动失败");
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            windows_sys::Win32::UI::WindowsAndMessaging::MB_OK
                | windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
        );
    }
}

/// 虚拟机 / 远程桌面里只有 OpenGL 1.1 软件实现（微软 GDI Generic），glow 起不来、
/// wgpu 又拿不到可呈现的适配器。这时如果 exe 旁边带了 `mesa\opengl32.dll`
/// （Mesa llvmpipe，纯软件 OpenGL），就把自己复制进 mesa 目录再拉起：
/// 进程启动时加载器会优先用同目录的 opengl32.dll，于是拿到软件 OpenGL 4.x，
/// glow 能正常出界面。成功则返回 true，调用方随即退出本进程。
fn relaunch_with_mesa() -> bool {
    if std::env::var_os("LASTACTIVITY_MESA_CHILD").is_some() {
        return false; // 已经是 Mesa 子进程，别递归
    }
    if matches!(crate::glprobe::major_version(), Some(v) if v >= 2) {
        return false; // 本机有硬件 OpenGL，用不上
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(dir) = exe.parent() else {
        return false;
    };
    let mesa = dir.join("mesa");
    if !mesa.join("opengl32.dll").is_file() {
        return false;
    }
    let Some(name) = exe.file_name() else {
        return false;
    };
    let child = mesa.join(name);
    let need_copy = match (std::fs::metadata(&child), std::fs::metadata(&exe)) {
        (Ok(c), Ok(e)) => c.len() != e.len(),
        _ => true,
    };
    if need_copy && std::fs::copy(&exe, &child).is_err() {
        startup_log("复制自身到 mesa 目录失败，无法启用软件渲染");
        return false;
    }
    startup_log("只有软件 OpenGL，改用随包的 Mesa(llvmpipe) 软件渲染重启");
    std::process::Command::new(&child)
        .arg("--gui")
        .env("LASTACTIVITY_MESA_CHILD", "1")
        .spawn()
        .is_ok()
}

pub fn run(initial: ScanResult) -> eframe::Result<()> {
    if std::env::var("LASTACTIVITY_RENDERER").is_err() && relaunch_with_mesa() {
        return Ok(());
    }
    let plan = renderer_plan();
    let mut pending = Some(initial);
    let mut last_err: Option<eframe::Error> = None;
    let mut failures: Vec<String> = Vec::new();
    for renderer in plan {
        let scan = match pending.take() {
            Some(s) => s,
            None => crate::engine::scan(0),
        };
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1360.0, 860.0])
                .with_min_inner_size([900.0, 600.0])
                .with_transparent(true)
                .with_decorations(false)
                .with_title("LastActivity"),
            renderer,
            ..Default::default()
        };
        startup_log(&format!("启动界面：renderer={renderer:?}"));
        match eframe::run_native(
            "LastActivity",
            options,
            Box::new(move |cc| Ok(Box::new(App::new(cc, scan)))),
        ) {
            Ok(()) => return Ok(()),
            Err(err) => {
                startup_log(&format!("renderer={renderer:?} 启动失败：{err}"));
                failures.push(format!("{renderer:?}: {err}"));
                last_err = Some(err);
            }
        }
    }
    let err = last_err.expect("至少尝试过一个渲染后端");
    fatal_dialog(&format!(
        "界面没能启动，已依次尝试：\n\n{}\n\n详细记录：%LOCALAPPDATA%\\LastActivityRS\\startup.log",
        failures.join("\n\n")
    ));
    Err(err)
}
