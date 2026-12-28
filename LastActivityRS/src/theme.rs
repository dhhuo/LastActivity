//! 界面主题：浅色（白玻璃）/ 深色（黑玻璃）两套调色板 + 一组卡片式组件。
//!
//! 设计取向参考"卡片流"的现代桌面工具：留白多、大圆角、极浅描边、软阴影、
//! 紫色强调色、类别用彩色圆点标记。深色模式把底换成纯黑，结构与浅色一致。
//!
//! 真正的背景虚化由 `glass.rs` 向系统申请；这里负责渐变、卡片、圆角与光影。

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use eframe::egui::{self, Color32, Frame, Margin, Response, RichText, Rounding, Stroke, Ui};

pub const RADIUS: f32 = 16.0; // 卡片圆角
pub const RADIUS_SM: f32 = 10.0; // 小控件圆角
pub const PILL: f32 = 999.0; // 胶囊
pub const ROW_H: f32 = 28.0;
pub const HEAD_H: f32 = 30.0;

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// 白色玻璃层：预乘写法，rgb 与 alpha 同值即为纯白半透明。
const fn white_glass(a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(a, a, a, a)
}

/// 黑色玻璃层。
const fn black_glass(a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(0, 0, 0, a)
}

pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub surface2: Color32,
    pub surface3: Color32,
    pub line: Color32,
    pub line_soft: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub amber: Color32,
    pub red: Color32,
    pub green: Color32,
    pub cyan: Color32,
    /// 卡片与玻璃层
    pub card: Color32,
    pub card_stroke: Color32,
    pub bar: Color32,
    pub row_hover: Color32,
    pub row_select: Color32,
    pub head_bg: Color32,
    pub ghost_fill: Color32,
    pub ghost_stroke: Color32,
    pub field_fill: Color32,
    pub field_stroke: Color32,
    pub shadow: Color32,
    pub hairline: Color32,
    /// 表格行 / 导航行之间的极浅分隔线
    pub row_line: Color32,
    /// 斑马纹（隔行浅底），不用分隔线也能分清每一项
    pub zebra: Color32,
}

pub static LIGHT: Palette = Palette {
    bg: rgb(0xEF, 0xF0, 0xF7),
    surface: rgb(0xFF, 0xFF, 0xFF),
    surface2: rgb(0xF5, 0xF5, 0xF9),
    surface3: rgb(0xEC, 0xEC, 0xF3),
    line: rgb(0xE8, 0xE8, 0xF1),
    line_soft: rgb(0xF0, 0xF0, 0xF7),
    text: rgb(0x1B, 0x1B, 0x2B),
    text_dim: rgb(0x6B, 0x6B, 0x82),
    text_faint: rgb(0x9C, 0x9C, 0xB2),
    accent: rgb(0x6C, 0x5C, 0xE7),
    accent_soft: rgb(0xEE, 0xEB, 0xFF),
    amber: rgb(0xE0, 0x8B, 0x18),
    red: rgb(0xE0, 0x48, 0x4A),
    green: rgb(0x18, 0xA0, 0x5A),
    cyan: rgb(0x10, 0x9A, 0xB0),
    card: Color32::from_rgba_premultiplied(255, 255, 255, 252),
    card_stroke: Color32::from_rgba_premultiplied(0xD6, 0xD6, 0xE6, 255),
    bar: Color32::from_rgba_premultiplied(244, 244, 250, 216),
    row_hover: Color32::from_rgba_premultiplied(0x0A, 0x0A, 0x10, 12),
    row_select: Color32::from_rgba_premultiplied(0xE8, 0xE4, 0xFF, 235),
    head_bg: Color32::from_rgba_premultiplied(0xF4, 0xF4, 0xFA, 235),
    ghost_fill: Color32::from_rgba_premultiplied(0xFF, 0xFF, 0xFF, 240),
    ghost_stroke: Color32::from_rgba_premultiplied(0xDA, 0xDA, 0xE8, 255),
    field_fill: Color32::from_rgba_premultiplied(0xF6, 0xF6, 0xFB, 255),
    field_stroke: Color32::from_rgba_premultiplied(0xD9, 0xD9, 0xE4, 255),
    shadow: Color32::from_rgba_premultiplied(30, 31, 55, 74),
    hairline: Color32::from_rgba_premultiplied(0xE8, 0xE8, 0xF1, 255),
    row_line: Color32::from_rgba_premultiplied(0xE0, 0xE0, 0xEC, 255),
    zebra: Color32::from_rgba_premultiplied(0xE9, 0xE9, 0xF4, 255),
};

pub static DARK: Palette = Palette {
    bg: rgb(0x08, 0x08, 0x0A),
    surface: rgb(0x10, 0x10, 0x14),
    surface2: rgb(0x17, 0x17, 0x1C),
    surface3: rgb(0x20, 0x20, 0x27),
    line: rgb(0x27, 0x27, 0x30),
    line_soft: rgb(0x1C, 0x1C, 0x22),
    text: rgb(0xED, 0xED, 0xF2),
    text_dim: rgb(0x9A, 0x9A, 0xAC),
    text_faint: rgb(0x6C, 0x6C, 0x7E),
    accent: rgb(0x8B, 0x7C, 0xFF),
    accent_soft: rgb(0x26, 0x21, 0x42),
    amber: rgb(0xF0, 0xA6, 0x3C),
    red: rgb(0xE5, 0x64, 0x5D),
    green: rgb(0x46, 0xB2, 0x7A),
    cyan: rgb(0x4F, 0xB6, 0xC8),
    card: Color32::from_rgba_premultiplied(20, 20, 25, 242),
    card_stroke: white_glass(30),
    bar: Color32::from_rgba_premultiplied(16, 16, 20, 210),
    row_hover: white_glass(12),
    row_select: Color32::from_rgba_premultiplied(0x2A, 0x24, 0x52, 235),
    head_bg: Color32::from_rgba_premultiplied(26, 26, 32, 230),
    ghost_fill: white_glass(20),
    ghost_stroke: white_glass(52),
    field_fill: black_glass(70),
    field_stroke: white_glass(24),
    shadow: Color32::from_rgba_premultiplied(0, 0, 0, 170),
    hairline: white_glass(16),
    row_line: white_glass(34),
    zebra: Color32::from_rgba_premultiplied(44, 44, 54, 255),
};

static IS_DARK: AtomicBool = AtomicBool::new(false);

/// 主题模式：跟随系统 / 深色 / 浅色（与 Python 版一致的三态）
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Auto = 0,
    Dark = 1,
    Light = 2,
}

static MODE: AtomicU8 = AtomicU8::new(Mode::Auto as u8);

pub fn is_dark() -> bool {
    IS_DARK.load(Ordering::Relaxed)
}

pub fn set_dark(dark: bool) {
    IS_DARK.store(dark, Ordering::Relaxed);
}

pub fn mode() -> Mode {
    match MODE.load(Ordering::Relaxed) {
        1 => Mode::Dark,
        2 => Mode::Light,
        _ => Mode::Auto,
    }
}

/// 读系统「应用模式」：AppsUseLightTheme = 0 为深色；读不到返回 None（交给调用方兜底）
pub fn system_dark() -> Option<bool> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
    let hkcu = winreg::RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            KEY_READ,
        )
        .ok()?;
    let light: u32 = key.get_value("AppsUseLightTheme").ok()?;
    Some(light == 0)
}

/// 设模式并立即解算：auto 按系统值，读不到用 fallback_dark
pub fn apply_mode(m: Mode, fallback_dark: bool) {
    MODE.store(m as u8, Ordering::Relaxed);
    let dark = match m {
        Mode::Dark => true,
        Mode::Light => false,
        Mode::Auto => system_dark().unwrap_or(fallback_dark),
    };
    set_dark(dark);
}

/// auto 模式下系统值变了就同步过来，返回是否发生切换
pub fn sync_system() -> bool {
    if mode() != Mode::Auto {
        return false;
    }
    match system_dark() {
        Some(dark) if dark != is_dark() => {
            set_dark(dark);
            true
        }
        _ => false,
    }
}

/// 当前调色板。所有组件都从这里取色，切换主题即时生效。
pub fn p() -> &'static Palette {
    if is_dark() {
        &DARK
    } else {
        &LIGHT
    }
}

/// 统一安装视觉样式：透明面板、胶囊控件、紧凑间距。
pub fn apply(ctx: &egui::Context) {
    let pal = p();
    let mut visuals = if is_dark() {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.window_fill = pal.card;
    visuals.extreme_bg_color = pal.field_fill;
    visuals.faint_bg_color = pal.zebra;
    visuals.window_stroke = Stroke::new(1.0, pal.card_stroke);
    visuals.selection.bg_fill = pal.row_select;
    visuals.selection.stroke = Stroke::new(1.0, pal.accent);
    visuals.hyperlink_color = pal.accent;
    visuals.widgets.noninteractive.bg_fill = Color32::TRANSPARENT;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, pal.line_soft);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, pal.text);
    visuals.widgets.inactive.bg_fill = pal.ghost_fill;
    visuals.widgets.inactive.weak_bg_fill = pal.ghost_fill;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, pal.ghost_stroke);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, pal.text_dim);
    visuals.widgets.hovered.bg_fill = pal.surface3;
    visuals.widgets.hovered.weak_bg_fill = pal.surface3;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, pal.accent.gamma_multiply(0.5));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, pal.text);
    visuals.widgets.active.bg_fill = pal.accent_soft;
    visuals.widgets.active.weak_bg_fill = pal.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, pal.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, pal.accent);
    visuals.widgets.open.bg_fill = pal.card;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, pal.line);
    visuals.override_text_color = Some(pal.text);
    for w in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        w.rounding = Rounding::same(RADIUS_SM);
    }
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.menu_margin = Margin::same(8.0);
    style.spacing.scroll.bar_width = 7.0;
    style.spacing.scroll.floating = true;
    style.spacing.interact_size.y = 26.0;
    ctx.set_style(style);
}

// ------------------------------------------------------------------ 背景

/// 整窗背景：柔和的竖向渐变 + 两团极淡的光。卡片浮在它上面。
pub fn paint_backdrop(ctx: &egui::Context) {
    let painter = ctx.layer_painter(egui::LayerId::background());
    let rect = ctx.screen_rect();
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let pal = p();

    let (top, bottom) = if is_dark() {
        // 深色：纯黑打底，只留极少量壁纸透光
        (
            Color32::from_rgba_premultiplied(9, 9, 10, 252),
            Color32::from_rgba_premultiplied(2, 2, 3, 254),
        )
    } else {
        // 浅色：白色打底
        (
            Color32::from_rgba_premultiplied(0xFF, 0xFF, 0xFF, 246),
            Color32::from_rgba_premultiplied(0xF2, 0xF3, 0xFA, 250),
        )
    };

    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));

    let glow_alpha = if is_dark() { 12 } else { 26 };
    glow(
        &painter,
        egui::pos2(
            rect.left() + rect.width() * 0.12,
            rect.top() + rect.height() * 0.02,
        ),
        rect.width() * 0.44,
        pal.accent,
        glow_alpha,
    );
    glow(
        &painter,
        egui::pos2(
            rect.right() - rect.width() * 0.02,
            rect.bottom() + rect.height() * 0.06,
        ),
        rect.width() * 0.36,
        pal.cyan,
        glow_alpha / 2,
    );
}

/// 一层很淡的径向光斑：圆心一个顶点、外圈全透明，一次三角形扇画完，不会有叠色。
fn glow(painter: &egui::Painter, center: egui::Pos2, radius: f32, color: Color32, alpha: u8) {
    let segments = 40u32;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(
        center,
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha),
    );
    for i in 0..=segments {
        let a = i as f32 / segments as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(
            center + egui::vec2(a.cos(), a.sin()) * radius,
            Color32::TRANSPARENT,
        );
    }
    for i in 1..=segments {
        mesh.add_triangle(0, i, i + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

// ------------------------------------------------------------------ 容器

/// 卡片容器：大圆角、极浅描边、软阴影。留白通过 outer_margin 制造。
pub fn card_frame(fill: Color32) -> Frame {
    let pal = p();
    Frame::none()
        .fill(fill)
        .stroke(Stroke::new(1.0, pal.card_stroke))
        .rounding(Rounding::same(RADIUS))
        .inner_margin(Margin::symmetric(16.0, 13.0))
        .outer_margin(Margin::symmetric(6.0, 6.0))
        .shadow(egui::epaint::Shadow {
            offset: egui::vec2(0.0, 12.0),
            blur: 30.0,
            spread: 0.0,
            color: pal.shadow,
        })
}

/// 页面级卡片（左栏、右栏、中间列表、时间轴）。
pub fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    card_frame(p().card).show(ui, add);
}

/// 卡片内的次级小块（白底再压一层灰）。
pub fn inner_panel(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let pal = p();
    Frame::none()
        .fill(pal.surface2)
        .stroke(Stroke::new(1.0, pal.line_soft))
        .rounding(Rounding::same(RADIUS_SM))
        .inner_margin(Margin::same(10.0))
        .show(ui, add);
}

// ------------------------------------------------------------------ 组件

/// 卡片标题：13.5 半粗，左侧留一颗小圆点。
pub fn card_title(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(13.5)
            .strong()
            .color(p().text),
    );
}

/// 分组小标题。
pub fn section_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(11.5).color(p().text_faint));
}

/// 小号说明文字。
pub fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(11.5).color(p().text_dim));
}

/// 剩余宽度够才画的提示文字。
/// 窄窗口（小屏 + 高 DPI 缩放）下右对齐的说明会压到左边胶囊上，
/// 所以先量宽度，放不下就整条不画，宁可少一句提示也不叠字。
pub fn hint_if_fits(ui: &mut Ui, text: &str) -> bool {
    let font = egui::FontId::proportional(11.5);
    let need = ui.fonts(|f| {
        f.layout_no_wrap(text.to_owned(), font, Color32::WHITE)
            .size()
            .x
    });
    if ui.available_width() < need + 10.0 {
        return false;
    }
    hint(ui, text);
    true
}

/// 彩色圆点：类别标记。
pub fn dot(ui: &mut Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), size * 0.5, color);
}

/// 计数胶囊：浅灰底灰字。
pub fn count_pill(ui: &mut Ui, count: usize) -> Response {
    let pal = p();
    Frame::none()
        .fill(pal.surface2)
        .rounding(Rounding::same(PILL))
        .inner_margin(Margin::symmetric(7.0, 2.0))
        .show(ui, |ui| {
            ui.label(
                RichText::new(count.to_string())
                    .size(10.5)
                    .color(pal.text_dim),
            );
        })
        .response
}

/// 彩色胶囊：类型、状态这类短标签。
pub fn pill(ui: &mut Ui, text: &str, color: Color32) -> Response {
    Frame::none()
        .fill(Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            if is_dark() { 46 } else { 26 },
        ))
        .rounding(Rounding::same(PILL))
        .inner_margin(Margin::symmetric(8.0, 2.5))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).color(color));
        })
        .response
}

/// 带描边的强调胶囊，用在详情头部。
pub fn pill_outline(ui: &mut Ui, text: &str, color: Color32) -> Response {
    Frame::none()
        .fill(Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            if is_dark() { 40 } else { 22 },
        ))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.35)))
        .rounding(Rounding::same(PILL))
        .inner_margin(Margin::symmetric(9.0, 3.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).color(color).strong());
        })
        .response
}

/// 左侧导航行：彩色圆点 + 名称 + 计数，选中时紫底。
pub fn nav_row(
    ui: &mut Ui,
    selected: bool,
    label: &str,
    count: usize,
    indent: f32,
    color: Color32,
    alt: bool,
) -> Response {
    let pal = p();
    let full = egui::vec2(ui.available_width(), 26.0);
    let (rect, response) = ui.allocate_exact_size(full, egui::Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, Rounding::same(RADIUS_SM), pal.row_select);
    } else if hovered {
        painter.rect_filled(rect, Rounding::same(RADIUS_SM), pal.row_hover);
    } else if alt {
        // 隔行浅底：不画线也能一眼看出每一项
        painter.rect_filled(rect, Rounding::same(RADIUS_SM), pal.zebra);
    }
    let dot_x = rect.left() + 10.0 + indent;
    painter.circle_filled(egui::pos2(dot_x, rect.center().y), 3.0, color);
    let text_color = if selected { pal.accent } else { pal.text_dim };
    painter.text(
        egui::pos2(dot_x + 10.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        text_color,
    );
    painter.text(
        egui::pos2(rect.right() - 8.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        count.to_string(),
        egui::FontId::proportional(10.5),
        if selected { pal.accent } else { pal.text_faint },
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 视图切换胶囊（全部 / 运行程序 / 打开文件 …）。
pub fn chip(ui: &mut Ui, selected: bool, label: &str, count: Option<usize>) -> Response {
    let pal = p();
    let text = match count {
        Some(n) => format!("{label}  {n}"),
        None => label.to_string(),
    };
    let (fill, stroke, fg) = if selected {
        (
            pal.accent_soft,
            Stroke::new(1.0, pal.accent.gamma_multiply(0.35)),
            pal.accent,
        )
    } else {
        (
            Color32::TRANSPARENT,
            Stroke::new(1.0, Color32::TRANSPARENT),
            pal.text_dim,
        )
    };
    let response = Frame::none()
        .fill(fill)
        .stroke(stroke)
        .rounding(Rounding::same(PILL))
        .inner_margin(Margin::symmetric(12.0, 5.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.0).color(fg));
        })
        .response
        .interact(egui::Sense::click());
    if !selected && response.hovered() {
        ui.painter()
            .rect_filled(response.rect, Rounding::same(PILL), pal.row_hover);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 字段块：小字字段名 + 值（自动换行）。
pub fn field(ui: &mut Ui, label: &str, value: &str, mono: bool) {
    let pal = p();
    ui.label(RichText::new(label).size(10.5).color(pal.text_faint));
    let mut text = RichText::new(value).size(12.0).color(pal.text);
    if mono {
        text = text.monospace();
    }
    ui.add(egui::Label::new(text).wrap());
    ui.add_space(4.0);
}

/// 放大镜图标：egui 内置字体没有 ⌕ 这类符号，直接画出来。
pub fn search_icon(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(13.0, 13.0), egui::Sense::hover());
    let painter = ui.painter();
    let c = egui::pos2(rect.left() + 5.2, rect.top() + 5.2);
    painter.circle_stroke(c, 4.2, Stroke::new(1.4, color));
    painter.line_segment(
        [
            egui::pos2(c.x + 3.0, c.y + 3.0),
            egui::pos2(rect.right() - 0.6, rect.bottom() - 0.6),
        ],
        Stroke::new(1.6, color),
    );
}

/// 次要按钮：白底胶囊 + 浅描边。
pub fn ghost_button(ui: &mut Ui, label: &str) -> Response {
    let pal = p();
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0).color(pal.text_dim))
            .fill(pal.ghost_fill)
            .stroke(Stroke::new(1.0, pal.ghost_stroke))
            .rounding(Rounding::same(PILL)),
    )
}

/// 需要一眼看见的次要按钮（主题切换）：柔紫底 + 紫描边，深色下也不会糊进黑背景。
pub fn soft_button(ui: &mut Ui, label: &str) -> Response {
    let pal = p();
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0).color(pal.text).strong())
            .fill(pal.accent_soft)
            .stroke(Stroke::new(1.0, pal.accent.gamma_multiply(0.72)))
            .rounding(Rounding::same(PILL)),
    )
}

/// 主操作按钮：紫色实底胶囊。
pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    let pal = p();
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0).color(Color32::WHITE).strong())
            .fill(pal.accent)
            .stroke(Stroke::new(1.0, pal.accent))
            .rounding(Rounding::same(PILL)),
    )
}

/// 详情里的类型标签用色：高危红、注意琥珀、提示青、其余中性。
/// 每个数据源一个固定色：左栏圆点、表格“来源”列、详情标签统一用它。
pub fn source_color(name: &str) -> Color32 {
    match name {
        "UserAssist" => rgb(0x6C, 0x5C, 0xE7),
        "最近文档" => rgb(0x3B, 0x82, 0xF6),
        "应用最近文件" => rgb(0x0E, 0xA5, 0xE9),
        "资源管理器" => rgb(0x06, 0xB6, 0xD4),
        "跳转列表" => rgb(0x8B, 0x5C, 0xF6),
        "浏览器" => rgb(0x25, 0x63, 0xEB),
        "下载目录" => rgb(0x10, 0xB9, 0x81),
        "回收站" => rgb(0xEF, 0x44, 0x44),
        "文件夹痕迹" => rgb(0xA8, 0x55, 0xF7),
        "时间线" => rgb(0x64, 0x74, 0x8B),
        "脚本历史" => rgb(0xD9, 0x46, 0xEF),
        "事件日志" => rgb(0xF5, 0x9E, 0x0B),
        "计划任务" => rgb(0xCA, 0x8A, 0x04),
        "Prefetch" => rgb(0x22, 0xC5, 0x5E),
        "后台活动" => rgb(0x0D, 0x94, 0x88),
        "已安装程序" => rgb(0x84, 0xCC, 0x16),
        "驱动安装" => rgb(0xF9, 0x73, 0x16),
        "系统维护" => rgb(0xB4, 0x53, 0x09),
        "外接设备" => rgb(0xEC, 0x48, 0x99),
        _ => p().text_dim,
    }
}

fn has(text: &str, keys: &[&str]) -> bool {
    keys.iter().any(|k| text.contains(k))
}

/// 行为类型的配色：按语义分色，中英都认。
pub fn kind_color(kind: &str) -> Color32 {
    let pal = p();
    if has(kind, &["高危", "High"]) {
        return pal.red;
    }
    if has(kind, &["注意", "Warning"]) {
        return pal.amber;
    }
    if has(kind, &["提示", "Info"]) {
        return pal.cyan;
    }
    if has(
        kind,
        &[
            "删除", "清空", "崩溃", "威胁", "失败", "被关闭", "deleted", "cleared", "crash",
            "threat", "fail", "disabled",
        ],
    ) {
        return pal.red;
    }
    if has(kind, &["驱动", "设备", "接入", "driver", "device", "usb"]) {
        return rgb(0xF9, 0x73, 0x16);
    }
    if has(kind, &["网页", "浏览", "网址", "web", "brows", "url"]) {
        return rgb(0x3B, 0x82, 0xF6);
    }
    if has(kind, &["下载", "download"]) {
        return rgb(0x10, 0xB9, 0x81);
    }
    if has(
        kind,
        &["安装", "更新", "服务", "install", "update", "service"],
    ) {
        return rgb(0x22, 0xA5, 0x5E);
    }
    if has(
        kind,
        &["执行", "进程", "运行", "启动", "run", "exec", "process", "start"],
    ) {
        return pal.accent;
    }
    if has(
        kind,
        &["登录", "注销", "会话", "账户", "logon", "logoff", "session", "account"],
    ) {
        return pal.cyan;
    }
    if has(kind, &["开关机", "电源", "时间", "power", "time"]) {
        return pal.amber;
    }
    if has(kind, &["任务", "task"]) {
        return rgb(0xCA, 0x8A, 0x04);
    }
    pal.text_dim
}

/// 数据源分组配色（对应左栏的彩色圆点）。
pub fn group_color(group: &str) -> Color32 {
    let pal = p();
    match group {
        "用户行为" => pal.accent,
        "系统事件" => pal.cyan,
        "设备与系统" => pal.amber,
        _ => pal.text_faint,
    }
}
