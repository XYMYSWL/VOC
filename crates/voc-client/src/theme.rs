//! VOC 的界面主题（第 110 项）：8 套主题的颜色和形状、字体、字号、间距，以及几个通用小组件。
//! 颜色和形状在 `theme/palettes.rs`；画界面时只用这里的函数取颜色，换主题马上生效。

use voc_i18n::tr;
use crate::voice::PeerQuality;
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Margin, Rect, RichText, Sense, Stroke, TextStyle, Vec2};

mod palettes;
mod widgets;
pub use widgets::*;
pub use palettes::{Ava, Card, Palette, Shape, Speak, Theme, DEFAULT, THEMES};

const fn c(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

// ---------------------------------------------------------------- 现在用哪套

static SKIN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(DEFAULT);
static LIGHT_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// 窗口背景是云母（第 59 项）：大块底色改半透明，透出系统背景
static TRANSLUCENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn glass_tint(c: Color32) -> Color32 {
    if TRANSLUCENT.load(std::sync::atomic::Ordering::Relaxed) {
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), if is_light() { 200 } else { 190 })
    } else {
        c
    }
}

/// 现在用的是不是浅色
pub fn is_light() -> bool {
    LIGHT_ON.load(std::sync::atomic::Ordering::Relaxed)
}

/// 现在这套主题
pub fn theme() -> &'static palettes::Theme {
    &THEMES[(SKIN.load(std::sync::atomic::Ordering::Relaxed) as usize).min(THEMES.len() - 1)]
}
pub fn shape() -> &'static Shape {
    &theme().shape
}
pub fn p() -> &'static Palette {
    let t = theme();
    if is_light() {
        t.light
    } else {
        t.dark
    }
}

/// 旧版本的 4 套配色（0 石墨 / 1 暖石 / 2 深海 / 3 靛蓝）→ 最接近的新主题；以前的默认（深海）和没选过的都用黑白
pub fn from_old_palette(old: u8) -> u8 {
    match old {
        1 => 5, // 暖石 → 录音棚
        3 => 3, // 靛蓝 → 钴蓝
        _ => DEFAULT,
    }
}

macro_rules! colors {
    ($($name:ident => $field:ident),* $(,)?) => {
        $(
            #[allow(non_snake_case)]
            pub fn $name() -> Color32 {
                p().$field
            }
        )*
    };
}

colors! {
    PANEL => panel, RAISED => raised, HOVER => hover, SEG_ON => seg_on, BORDER => line,
    TEXT => text, TEXT_DIM => dim, TEXT_FAINT => faint,
    ACCENT => accent, ON => on, ACCENT_TEXT => accent_text, ACCENT_SOFT => soft,
    SPEAK => speak, SPEAK_SOFT => speak_soft, PLATE => plate,
    GREEN => ok, YELLOW => warn_text, YELLOW_SOFT => warn_soft, WARN => warn,
    RED => bad_text, RED_SOFT => bad_soft, BAD => bad, BAD_FILL => bad_fill,
    SIDE_TEXT => side_text, SIDE_DIM => side_dim, SIDE_FAINT => side_faint, SIDE_SEL => side_sel, SIDE_SEL_TEXT => side_sel_text,
    SIDE_LINE => side_line, RAIL_ON => rail_on, RAIL_ON_TEXT => rail_on_text,
}

// 大块底色：云母窗口时半透明
#[allow(non_snake_case)]
pub fn PAGE() -> Color32 {
    glass_tint(p().page)
}
#[allow(non_snake_case)]
pub fn SIDE() -> Color32 {
    glass_tint(p().side)
}
#[allow(non_snake_case)]
pub fn BG() -> Color32 {
    glass_tint(p().bg)
}

pub fn mix(a: Color32, b: Color32, k: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// 投影颜色
fn shadow_color(k: f32) -> Color32 {
    let a = if is_light() { 0.16 } else { 0.42 };
    Color32::from_black_alpha((a * k * 255.0).round().min(255.0) as u8)
}

/// 外观：0 跟随系统，1 浅色，2 深色；skin = 哪套主题（THEMES 的下标）。每帧调一次，变了才重设样式（第 59 / 110 项）。translucent = 云母窗口
pub fn sync(ctx: &egui::Context, mode: u8, skin: u8, translucent: bool) {
    TRANSLUCENT.store(translucent, std::sync::atomic::Ordering::Relaxed);
    let skin = skin.min(THEMES.len() as u8 - 1);
    let changed = SKIN.swap(skin, std::sync::atomic::Ordering::Relaxed) != skin;
    let light = match mode {
        1 => true,
        2 => false,
        _ => ctx.system_theme().is_some_and(|t| t == egui::Theme::Light),
    };
    static APPLIED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    let want = if light { 1 } else { 2 };
    if APPLIED.swap(want, std::sync::atomic::Ordering::Relaxed) != want || changed {
        LIGHT_ON.store(light, std::sync::atomic::Ordering::Relaxed);
        apply(ctx);
        // 系统标题栏也跟着换颜色（Windows 11 上还会换成主题色，见 glass::caption）
        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if light { egui::SystemTheme::Light } else { egui::SystemTheme::Dark }));
    }
}

// ---------------------------------------------------------------- 字体和字号（第 110-C-3 项：只用 24 / 18 / 16 / 14 / 13）

pub const H1: f32 = 24.0;
pub const H2: f32 = 18.0;
pub const H3: f32 = 16.0;
pub const BODY: f32 = 14.0;
pub const SMALL: f32 = 13.0;

/// 粗体（微软雅黑 Bold / Segoe UI Semibold，见 main.rs setup_fonts）
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}
/// 数字（延迟、人数、时间）：航站主题用 Bahnschrift，别的和正文一样
pub fn num(size: f32) -> FontId {
    if shape().num {
        FontId::new(size, FontFamily::Name("num".into()))
    } else {
        FontId::proportional(size)
    }
}

/// RichText 的真粗体（egui 的 strong() 只换颜色）
pub trait BoldText {
    fn b(self) -> RichText;
}
impl BoldText for RichText {
    fn b(self) -> RichText {
        self.family(FontFamily::Name("bold".into()))
    }
}

pub fn r_card() -> CornerRadius {
    CornerRadius::same(shape().r_card)
}
pub fn r_btn() -> CornerRadius {
    CornerRadius::same(shape().r_btn)
}
pub fn r_ctl() -> CornerRadius {
    CornerRadius::same(shape().r_ctl)
}

/// 应用全局样式
pub fn apply(ctx: &egui::Context) {
    ctx.set_visuals(visuals());
    ctx.all_styles_mut(|s| {
        s.visuals = visuals();
        s.text_styles = [
            (TextStyle::Heading, bold(H2)),
            (TextStyle::Body, FontId::new(BODY, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(BODY, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(SMALL, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(SMALL, FontFamily::Monospace)),
        ]
        .into();
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.interact_size.y = 32.0;
        s.spacing.window_margin = Margin::same(18);
        s.spacing.menu_margin = Margin::same(8);
        s.spacing.slider_width = 200.0;
        s.spacing.combo_width = 220.0;
        s.spacing.icon_width = 18.0;
    });
}

fn visuals() -> egui::Visuals {
    let mut v = if is_light() { egui::Visuals::light() } else { egui::Visuals::dark() };
    let sh = shape();
    v.override_text_color = Some(TEXT());
    v.panel_fill = BG();
    v.window_fill = PANEL();
    v.extreme_bg_color = RAISED();
    v.text_edit_bg_color = Some(RAISED());
    v.faint_bg_color = RAISED();
    v.code_bg_color = RAISED();
    v.hyperlink_color = ACCENT_TEXT();
    v.window_corner_radius = CornerRadius::same(sh.r_card + 2);
    v.menu_corner_radius = CornerRadius::same(sh.r_card);
    v.window_stroke = Stroke::new(1.0, BORDER());
    v.window_shadow = egui::epaint::Shadow { offset: [0, 14], blur: 44, spread: 0, color: shadow_color(1.3) };
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 8], blur: 26, spread: 0, color: shadow_color(1.1) };
    v.selection.bg_fill = p().sel;
    v.slider_trailing_fill = true; // 滑条左侧用强调色填充，更容易看清（见 slider）
    v.selection.stroke = Stroke::new(1.0, TEXT());

    let r = r_ctl();
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = PANEL();
    w.noninteractive.weak_bg_fill = PANEL();
    w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER());
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_DIM());
    w.noninteractive.corner_radius = r;

    w.inactive.bg_fill = RAISED();
    w.inactive.weak_bg_fill = RAISED();
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, TEXT());
    w.inactive.corner_radius = r;

    w.hovered.bg_fill = HOVER();
    w.hovered.weak_bg_fill = HOVER();
    w.hovered.bg_stroke = Stroke::NONE;
    w.hovered.fg_stroke = Stroke::new(1.0, TEXT());
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = HOVER();
    w.active.weak_bg_fill = HOVER();
    w.active.bg_stroke = Stroke::new(1.5, ACCENT_TEXT());
    w.active.fg_stroke = Stroke::new(1.0, TEXT());
    w.active.corner_radius = r;
    w.active.expansion = 0.0;

    w.open.bg_fill = HOVER();
    w.open.weak_bg_fill = HOVER();
    w.open.corner_radius = r;
    v
}

// ---------------------------------------------------------------- 小组件

/// 音量滑块按人耳感觉走（第 80 项）：滑块正中 = 100%，右端 = 200%（+6 dB），左半段按平方往下（25% 处约 −12 dB）。
/// 线性滑块的毛病：0～50% 那一小段声音变化很大，100～200% 那一大段听起来差不多
pub fn gain_to_pos(g: f32) -> f32 {
    if g <= 1.0 {
        0.5 * g.max(0.0).sqrt()
    } else {
        0.5 + 0.5 * g.log2().min(1.0)
    }
}

pub fn pos_to_gain(p: f32) -> f32 {
    let p = p.clamp(0.0, 1.0);
    if p <= 0.5 {
        (2.0 * p) * (2.0 * p)
    } else {
        2f32.powf(2.0 * p - 1.0)
    }
}

/// 先量好整块的大小再占位（第 73 项）：一行放不下时整个换到下一行，不会被挤成一个字一行
pub fn pill(ui: &mut egui::Ui, text: impl Into<String>, fg: Color32, bg: Color32) -> egui::Response {
    let galley = egui::WidgetText::from(RichText::new(text.into()).size(SMALL).color(fg)).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    let pad = egui::vec2(8.0, 2.0);
    let size = galley.size() + pad * 2.0 + egui::vec2(2.0, 2.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect(
            rect,
            r_ctl(),
            bg,
            Stroke::NONE,
            egui::StrokeKind::Inside,
        );
        p.galley(rect.min + pad + egui::vec2(1.0, 1.0), galley, fg);
    }
    resp
}

/// 说明小字
pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(SMALL).color(TEXT_DIM())).wrap());
}

/// 弹出面板、小窗口里的分区标题
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).b().size(SMALL).color(TEXT_DIM()));
    ui.add_space(2.0);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Normal,
    /// 开着（例如正在画标注）：强调色
    On,
}

/// 底部按钮的状态
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Btn {
    Normal,
    /// 开着（共享中、伴奏中、聊天开着）
    On,
    /// 「关」的状态（闭麦、静音）：红色
    Danger,
    /// 离开：红底白图标
    Leave,
    /// 没进频道时用不了
    Off,
}

/// 只显示图标、不显示文字（设置 → 外观 → 底部按钮，第 99-2 项）
static CONSOLE_ICONS_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn set_console_icons_only(on: bool) {
    CONSOLE_ICONS_ONLY.store(on, std::sync::atomic::Ordering::Relaxed);
}
pub fn console_icons_only() -> bool {
    CONSOLE_ICONS_ONLY.load(std::sync::atomic::Ordering::Relaxed)
}

/// 底部按钮：图标在上、字在下，大小由调用的地方定死（字变长变短时位置不能动，第 110-D-23 项）
pub fn bar_button(ui: &mut egui::Ui, rect: Rect, icon: crate::icons::Icon, label: &str, state: Btn, icons_only: bool) -> egui::Response {
    use crate::icons::{self, Slot, Tint};
    let resp = ui.interact(rect, ui.scope_id().with(("bar", rect.min.x as i32, rect.min.y as i32)), if state == Btn::Off { Sense::hover() } else { Sense::click() });
    let hover = resp.hovered() && state != Btn::Off;
    let groove = shape().card == Card::Groove;
    let (bg, fg) = match state {
        Btn::Leave => (if hover { mix(BAD_FILL(), Color32::BLACK, 0.14) } else { BAD_FILL() }, Color32::WHITE),
        Btn::Danger => (if hover { mix(RED_SOFT(), RED(), 0.12) } else { RED_SOFT() }, RED()),
        Btn::On => (if hover { mix(ACCENT_SOFT(), ACCENT_TEXT(), 0.08) } else { ACCENT_SOFT() }, ACCENT_TEXT()),
        Btn::Normal => (if hover { RAISED() } else if groove { mix(PANEL(), RAISED(), 0.6) } else { Color32::TRANSPARENT }, if hover { TEXT() } else { TEXT_DIM() }),
        Btn::Off => (Color32::TRANSPARENT, TEXT_DIM().gamma_multiply(0.45)),
    };
    let p = ui.painter();
    p.rect_filled(rect, r_btn(), bg);
    if groove && !matches!(state, Btn::Leave | Btn::Off) {
        p.rect_stroke(rect, r_btn(), Stroke::new(1.0, BORDER()), egui::StrokeKind::Inside);
    }
    let tile = icons::style() == icons::Style::Tile;
    let gc = if icons_only { rect.center() } else { egui::pos2(rect.center().x, rect.center().y - 9.0) };
    let glyph = Rect::from_center_size(gc, Vec2::splat(if tile { 24.0 } else { 20.0 }));
    let tint = match state {
        Btn::Normal => Tint::Auto(fg),
        Btn::On => Tint::On,
        _ => Tint::Fixed(fg),
    };
    icons::paint_with(p, glyph, icon, tint, if tile && state == Btn::Leave { Slot::Inline } else { Slot::Button });
    if !icons_only {
        let g = truncated(p, label, if matches!(state, Btn::Leave | Btn::Danger) { bold(SMALL) } else { regular(SMALL) }, fg, rect.width() - 6.0);
        p.galley(egui::pos2(rect.center().x - g.size().x / 2.0, rect.center().y + 4.0), g, fg);
    }
    focus_ring(ui, &resp, rect, r_btn());
    if icons_only {
        resp.on_hover_text(label)
    } else {
        resp
    }
}

/// 小方块图标按钮（标签页上的关闭、搜索的上下条……代替「✕ ▲ ▼」文字）
pub fn mini_icon_button(ui: &mut egui::Ui, icon: crate::icons::Icon, tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    let hover = resp.hovered();
    let p = ui.painter();
    if hover {
        p.rect_filled(rect, CornerRadius::same(shape().r_ctl.min(8)), HOVER());
    }
    crate::icons::paint(p, rect.shrink(4.0), icon, if hover { TEXT() } else { TEXT_FAINT() });
    resp.on_hover_text(tooltip)
}

/// 设置页目录的一项：图标 + 名字，画在左栏的底色上
pub fn nav_item(ui: &mut egui::Ui, icon: crate::icons::Icon, text: &str, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::click());
    side_row_bg(ui, rect, selected, resp.hovered());
    let p = ui.painter();
    let fg = if selected { SIDE_SEL_TEXT() } else { SIDE_DIM() };
    crate::icons::paint_nav(p, Rect::from_center_size(egui::pos2(rect.left() + 20.0, rect.center().y), Vec2::splat(20.0)), icon, fg);
    let g = truncated(p, text, if selected { bold(BODY) } else { regular(BODY) }, fg, rect.width() - 48.0);
    p.galley(egui::pos2(rect.left() + 40.0, rect.center().y - g.size().y / 2.0), g, fg);
    focus_ring(ui, &resp, rect, r_ctl());
    resp
}

/// 左栏里一行的底（选中 / 鼠标放上去）
pub fn side_row_bg(ui: &egui::Ui, rect: Rect, selected: bool, hover: bool) {
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, r_ctl(), SIDE_SEL());
        if shape().lamp {
            let l = Rect::from_min_max(egui::pos2(rect.left() - 4.0, rect.top() + 10.0), egui::pos2(rect.left(), rect.bottom() - 10.0));
            p.rect_filled(l, CornerRadius::same(2), ACCENT());
        }
    } else if hover {
        p.rect_filled(rect, r_ctl(), mix(SIDE(), SIDE_SEL(), 0.45));
    }
}

/// 一段会换行的提示，前面一个图标（警告、注意）
pub fn warn_text(ui: &mut egui::Ui, text: &str, color: Color32) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        crate::icons::show(ui, crate::icons::Icon::Warn, 16.0, color);
        ui.add(egui::Label::new(RichText::new(text).size(SMALL).color(color)).wrap());
    });
}

/// 紧凑：侧栏成员行、卡片矮一些（设置 → 外观 → 界面密度，第 99-2 项）
static COMPACT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn set_compact(on: bool) {
    COMPACT.store(on, std::sync::atomic::Ordering::Relaxed);
}
pub fn compact() -> bool {
    COMPACT.load(std::sync::atomic::Ordering::Relaxed)
}

/// VOC 的图标（方案 A「声纹 V」，第 99-5 项）：深色圆角底板 + 七根沿 V 排开的渐变竖线
pub fn paint_logo(p: &egui::Painter, rect: egui::Rect) {
    let s = rect.width().min(rect.height()) / 120.0;
    let o = rect.center() - Vec2::splat(60.0 * s);
    let at = |x: f32, y: f32| o + Vec2::new(x * s, y * s);
    p.rect_filled(egui::Rect::from_min_size(o, Vec2::splat(120.0 * s)), CornerRadius::same((28.0 * s).round() as u8), c(0x161B28));
    let lens = [40.0f32, 30.0, 36.0, 28.0, 36.0, 30.0, 40.0];
    let (c0, c1, c2) = (c(0x3BE0C8), c(0x6F7BFF), c(0xC06BFF));
    let grad = |x: f32, y: f32| {
        // 左上 → 右下的渐变（和设计稿一样）
        let t = (((x - 20.0) + (y - 14.0)) / 170.0).clamp(0.0, 1.0);
        let (a, b, u) = if t < 0.55 { (c0, c1, t / 0.55) } else { (c1, c2, (t - 0.55) / 0.45) };
        let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * u).round() as u8;
        Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
    };
    for (i, l) in lens.iter().enumerate() {
        let cy = 43.0 + (3.0 - (i as f32 - 3.0).abs()) * 13.5;
        let x = 21.5 + i as f32 * 12.6;
        let r = egui::Rect::from_min_max(at(x, cy - l / 2.0), at(x + 7.4, cy + l / 2.0));
        // 竖线：上下两端颜色不同（顶点着色），两头画圆
        let (top, bot) = (grad(x, cy - l / 2.0), grad(x, cy + l / 2.0));
        let w = r.width() / 2.0;
        let body = egui::Rect::from_min_max(r.min + Vec2::new(0.0, w), r.max - Vec2::new(0.0, w));
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(body.left_top(), top);
        mesh.colored_vertex(body.right_top(), top);
        mesh.colored_vertex(body.left_bottom(), bot);
        mesh.colored_vertex(body.right_bottom(), bot);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(2, 1, 3);
        p.add(egui::Shape::mesh(mesh));
        p.circle_filled(body.center_top(), w, top);
        p.circle_filled(body.center_bottom(), w, bot);
    }
}

/// 名字颜色（第 98-79 项）：12 种，深色 / 浅色主题下都看得清（浅色主题用深一档）
pub fn chosen_name_color(i: u8) -> Color32 {
    const DARK: [Color32; 12] = [
        c(0xF2777A), c(0xF99157), c(0xFFCC66), c(0x99CC99), c(0x66CCCC), c(0x6699CC),
        c(0xCC99CC), c(0xE8A0BF), c(0xB5BD68), c(0x81A2BE), c(0xDE935F), c(0xA3BE8C),
    ];
    const LIGHT: [Color32; 12] = [
        c(0xC0392B), c(0xC25A16), c(0x9A7400), c(0x2E7D32), c(0x00838F), c(0x1F5FA8),
        c(0x7B3F9E), c(0xB0306A), c(0x6B7A00), c(0x3E5F82), c(0xA0522D), c(0x4F7A3A),
    ];
    let i = i as usize % 12;
    if is_light() {
        LIGHT[i]
    } else {
        DARK[i]
    }
}

/// 标注用的颜色：总用深色主题那一组（画在视频画面上，和界面主题无关）
pub fn chosen_name_color_dark(i: u8) -> Color32 {
    const DARK: [Color32; 12] = [
        c(0xF2777A), c(0xF99157), c(0xFFCC66), c(0x99CC99), c(0x66CCCC), c(0x6699CC),
        c(0xCC99CC), c(0xE8A0BF), c(0xB5BD68), c(0x81A2BE), c(0xDE935F), c(0xA3BE8C),
    ];
    DARK[i as usize % 12]
}

/// 和某个人之间语音走哪条线（名片、悬停提示里用）
pub struct LinkInfo {
    pub icon: crate::icons::Icon,
    pub text: String,
    pub color: Color32,
    pub tip: String,
}

/// 已打通直连。`voice_direct`：语音是否正在直连（否则是超出预算走中转）
pub fn quality_info(q: &PeerQuality, voice_direct: bool, video_direct: bool) -> LinkInfo {
    use crate::icons::Icon;
    let detail = tr!("延迟 {0} ms · 丢包 {1}% · 抖动 {2} ms", "0" => q.rtt_ms, "1" => q.loss_pct, "2" => q.jitter_ms);
    if q.unstable {
        LinkInfo {
            icon: Icon::Warn,
            text: tr!("直连不稳，走服务器，{0} ms", "0" => q.rtt_ms),
            color: YELLOW(),
            tip: tr!("P2P 直连不稳定（{detail}），已自动改走服务器中转；连续稳定后会自动切回直连", "detail" => detail),
        }
    } else if voice_direct {
        let tip = if video_direct { tr("P2P 直连：语音和你共享的画面都不经过服务器") } else { tr("P2P 直连：语音不经过服务器") };
        LinkInfo { icon: Icon::Direct, text: tr!("直连，{0} ms，丢包 {1}%", "0" => q.rtt_ms, "1" => q.loss_pct), color: latency_color(q.rtt_ms), tip: format!("{tip}\n{detail}") }
    } else {
        LinkInfo {
            icon: Icon::Server,
            text: tr!("走服务器，{0} ms", "0" => q.rtt_ms),
            color: TEXT_DIM(),
            tip: tr!("已打通 P2P，但超出你设置的上行带宽预算，你的语音经服务器中转给他\n{detail}", "detail" => detail),
        }
    }
}

/// 按往返延迟选颜色：正常不上色，慢了才变黄、变红
fn latency_color(ms: u32) -> Color32 {
    if ms < 120 {
        TEXT_DIM()
    } else if ms < 250 {
        YELLOW()
    } else {
        RED()
    }
}

/// 延迟、丢包 → 几格信号（1～3），和要不要变黄
pub fn signal_level(rtt_ms: u32, loss_pct: f32, unstable: bool) -> u8 {
    if unstable || rtt_ms >= 250 || loss_pct >= 8.0 {
        1
    } else if rtt_ms >= 120 || loss_pct >= 3.0 {
        2
    } else {
        3
    }
}

/// 观看端这一秒收画面的情况（掉帧原因用）
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewRates {
    /// 收到的完整帧 / 显示的帧（每秒）
    pub rx_fps: u32,
    pub shown_fps: u32,
    /// 原始丢包（冗余和补发之前，%）
    pub loss_pct: f32,
    /// 每秒：等不到放弃的帧、靠冗余救回的片、补发收回的片
    pub gaps: u32,
    pub fec: u32,
    pub rtx: u32,
}

/// 掉帧时最主要的原因（第 53-1 项）。帧数比共享者选的低不到 4 帧不算掉帧；info = None：共享者是旧版本，只能看本机这边
pub fn drop_reason(info: Option<&voc_proto::udp::ShareInfo>, r: &ViewRates) -> Option<String> {
    const SLACK: u32 = 4;
    let low = |a: u32, b: u32| a + SLACK <= b;
    if let Some(i) = info {
        let (target, source, cap, sent) = (i.target_fps as u32, i.source_fps as u32, i.capture_fps as u32, i.sent_fps as u32);
        if !low(r.shown_fps, target) {
            return None;
        }
        if source > 0 && low(source, target) {
            return Some(tr!("共享者的屏幕 / 游戏本身只有 {source} 帧（选了 {target} 帧）", "source" => source, "target" => target));
        }
        if low(cap, source.max(1).min(target)) {
            return Some(tr!("共享者那边采集只有 {cap} 帧（电脑或显卡太忙）", "cap" => cap));
        }
        if low(sent, cap) {
            let static_skip = i.static_skipped as u32;
            let rate_skip = i.rate_skipped as u32;
            return Some(if static_skip >= rate_skip && static_skip > 0 {
                tr!("画面变化小，共享者每秒少发 {static_skip} 帧（正常，省流量；一动起来就恢复）", "static_skip" => static_skip)
            } else if rate_skip > 0 || i.congested {
                tr!("共享者上行带宽不够，在降码率 / 跳帧（码率降到 {0}%，每秒跳过 {rate_skip} 帧）", "0" => i.rate_pct, "rate_skip" => rate_skip)
            } else {
                tr!("共享者编码跟不上：只编出 {sent} 帧（每帧 {0} ms）", "sent" => sent, "0" => i.encode_ms)
            });
        }
        if low(r.rx_fps, sent) {
            return Some(network_reason(r, sent));
        }
    } else if r.gaps > 0 || r.loss_pct >= 2.0 {
        return Some(network_reason(r, r.rx_fps + r.gaps));
    }
    if low(r.shown_fps, r.rx_fps) {
        return Some(tr!("本机解码 / 显示跟不上：收到 {0} 帧，只显示了 {1} 帧", "0" => r.rx_fps, "1" => r.shown_fps));
    }
    None
}

fn network_reason(r: &ViewRates, sent: u32) -> String {
    if r.gaps > 0 {
        tr!("网络丢包 {0}%：每秒有 {1} 帧没等到、放弃了（共享者发了 {sent} 帧）", "0" => format!("{:.0}", r.loss_pct), "1" => r.gaps, "sent" => sent)
    } else {
        tr!("网络丢包 {0}% / 抖动：共享者发了 {sent} 帧，收到 {1} 帧", "0" => format!("{:.0}", r.loss_pct), "sent" => sent, "1" => r.rx_fps)
    }
}

/// 画面线路的说明（第 53-6 项）：为什么画面直连 / 经服务器，语音为什么不一样。
/// route = 我在观看窗口选的画面线路（0 自动 / 1 P2P / 2 服务器）
pub fn video_route_explain(video_direct: Option<bool>, q: Option<&PeerQuality>, route: u8, sharer_p2p_only: bool) -> String {
    let mut t = String::new();
    match q {
        Some(q) => {
            t.push_str(&tr!("和他直连：延迟 {0} ms · 丢包 {1}% · 抖动 {2} ms", "0" => q.rtt_ms, "1" => q.loss_pct, "2" => q.jitter_ms));
            if q.unstable {
                t.push_str(tr("\n这条直连被判成「不稳」（丢包 ≥ 15%、延迟 > 350 ms 或抖动 > 80 ms 之一），语音已改走服务器 / 中转，稳定 10 秒后自动切回。"));
            }
        }
        None => t.push_str(tr("和他还没打通直连。")),
    }
    t.push('\n');
    match video_direct {
        Some(true) => {
            let why = if route == 1 {
                tr("你选了画面「P2P」：打通了就直连，不看稳不稳")
            } else if sharer_p2p_only {
                tr("共享者选了「只走 P2P」：画面不经服务器")
            } else if q.is_some_and(|q| q.unstable) {
                tr("共享者那边对你设了画面直连（右键名字 → 线路），不看稳不稳")
            } else {
                tr("自动：直连稳定、对方上行预算够")
            };
            t.push_str(&tr!("画面现在走直连：{why}。", "why" => why));
            if q.is_some_and(|q| q.unstable) {
                t.push_str(tr("\n画面有冗余校验包和补发，比语音扛丢包；直连卡顿、花屏时可以改选「服务器」。"));
            }
        }
        Some(false) => {
            let why = if route == 2 {
                tr("你选了画面「服务器」")
            } else if q.is_none() {
                tr("和他打不通直连")
            } else if q.is_some_and(|q| q.unstable) {
                tr("直连不稳")
            } else {
                tr("共享者的上行预算不够直连发给每个人，或直连比经服务器绕远")
            };
            t.push_str(&tr!("画面现在经服务器（或经别的观看者转发）：{why}。", "why" => why));
        }
        None => t.push_str(tr("最近 2 秒没收到画面。")),
    }
    t
}

/// 我和某人之间三条线路的对比（往返延迟）：经队友中继 / 经服务器 / 直连
pub fn relay_compare(via_name: &str, ms: u32, server_ms: u32, direct: Option<&PeerQuality>) -> String {
    let saved = server_ms.saturating_sub(ms);
    let direct_line = match direct {
        Some(q) if q.unstable => {
            tr!("直连：不稳定（{0} ms · 丢包 {1}% · 抖动 {2} ms）", "0" => q.rtt_ms, "1" => q.loss_pct, "2" => q.jitter_ms)
        }
        Some(q) => tr!("直连：已打通 {0} ms，但超出你的上行预算", "0" => q.rtt_ms),
        None => tr("直连：打不通").to_string(),
    };
    [
        tr("线路对比（往返延迟，按实测链路估算）").to_string(),
        tr!("● 经 {via_name} 中转：{ms} ms（当前）", "via_name" => via_name, "ms" => ms),
        tr!("    经服务器中转：{server_ms} ms（慢 {saved} ms）", "server_ms" => server_ms, "saved" => saved),
        format!("    {direct_line}"),
        tr!("语音仍是端到端加密的，{via_name} 只是原样转交。", "via_name" => via_name),
    ]
    .join("
")
}

/// 经队友中转
pub fn relay_info(via_name: &str, ms: u32, server_ms: u32, direct: Option<&PeerQuality>) -> LinkInfo {
    LinkInfo { icon: crate::icons::Icon::Relay, text: tr!("经 {0} 中转，{1} ms", "0" => via_name, "1" => ms), color: latency_color(ms), tip: relay_compare(via_name, ms, server_ms, direct) }
}

/// 和某个成员之间的直连状态（成员名字下面显示）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    Punch(crate::voice::PunchState),
    /// 我没开 P2P
    MeOff,
    /// 对方没开 P2P
    ThemOff,
    /// 对方 UDP 不通（走 TCP 隧道）
    ThemTcp,
    /// 双方都开了 P2P，等服务器交换地址
    Preparing,
}

/// 还没打通时的状态（已打通的用 quality_info）
pub fn link_state_info(st: LinkState) -> LinkInfo {
    use crate::icons::Icon;
    use crate::voice::PunchState::*;
    let fast = crate::voice::PUNCH_FAST_SECS;
    let info = |icon: Icon, text: String, color: Color32, tip: String| LinkInfo { icon, text, color, tip };
    match st {
        LinkState::Punch(WaitingKeys) | LinkState::Preparing => {
            info(Icon::Server, tr("准备直连").to_string(), TEXT_DIM(), tr("正在交换端到端密钥和地址，马上开始打洞。现在语音走服务器。").to_string())
        }
        LinkState::Punch(Punching(s)) => info(
            Icon::Refresh,
            tr!("正在尝试直连（{s} 秒）", "s" => s),
            TEXT_DIM(),
            tr!("正在和他建立 P2P 直连（最多快速尝试 {fast} 秒）。打通前语音走服务器。", "fast" => fast),
        ),
        LinkState::Punch(Failed(s)) => info(
            Icon::Server,
            tr("走服务器").to_string(),
            TEXT_DIM(),
            tr!("已经尝试 {s} 秒还没打通（通常是两边的路由器都比较严格），语音走服务器；有合适的队友时会改由队友中继。\n仍会每 2 秒重试一次。", "s" => s),
        ),
        LinkState::Punch(Connected(_)) => info(Icon::Direct, tr("已打通").to_string(), TEXT_DIM(), String::new()),
        LinkState::MeOff => info(Icon::Server, tr("走服务器（你没开直连）").to_string(), TEXT_DIM(), tr("你关闭了 P2P 直连，语音走服务器。可以在 设置 → 网络 打开。").to_string()),
        LinkState::ThemOff => info(Icon::Server, tr("走服务器（对方没开直连）").to_string(), TEXT_DIM(), tr("对方关闭了 P2P 直连，语音走服务器。").to_string()),
        LinkState::ThemTcp => info(
            Icon::Server,
            tr("走服务器（对方 UDP 不通）").to_string(),
            TEXT_DIM(),
            tr("对方的网络封锁了 UDP，只能经服务器的加密 TCP 通道，无法直连，延迟会高一些。").to_string(),
        ),
    }
}

/// Unix 毫秒 → 电脑本地时区的「时:分」
pub fn fmt_time(ts_ms: u64) -> String {
    let t = crate::applog::local_time(ts_ms);
    format!("{:02}:{:02}", t.3, t.4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_thresholds() {
        assert_eq!(signal_level(40, 0.0, false), 3);
        assert_eq!(signal_level(130, 0.0, false), 2);
        assert_eq!(signal_level(40, 4.0, false), 2);
        assert_eq!(signal_level(260, 0.0, false), 1);
        assert_eq!(signal_level(40, 20.0, false), 1);
        assert_eq!(signal_level(40, 0.0, true), 1);
    }

    #[test]
    fn drop_reasons() {
        use voc_proto::udp::ShareInfo;
        let ok = ShareInfo { target_fps: 60, source_fps: 60, capture_fps: 60, sent_fps: 60, kbps: 8000, rate_pct: 100, ..Default::default() };
        let r = |rx, shown, loss, gaps| ViewRates { rx_fps: rx, shown_fps: shown, loss_pct: loss, gaps, fec: 0, rtx: 0 };
        assert_eq!(drop_reason(Some(&ok), &r(60, 59, 0.0, 0)), None);
        let game = ShareInfo { source_fps: 48, capture_fps: 48, sent_fps: 48, ..ok };
        assert!(drop_reason(Some(&game), &r(48, 48, 0.0, 0)).unwrap().contains("本身只有 48 帧"));
        let busy = ShareInfo { capture_fps: 45, sent_fps: 45, ..ok };
        assert!(drop_reason(Some(&busy), &r(45, 45, 0.0, 0)).unwrap().contains("采集只有 45 帧"));
        let still = ShareInfo { sent_fps: 30, static_skipped: 30, ..ok };
        assert!(drop_reason(Some(&still), &r(30, 30, 0.0, 0)).unwrap().contains("画面变化小"));
        let cong = ShareInfo { sent_fps: 40, rate_skipped: 20, congested: true, rate_pct: 60, ..ok };
        assert!(drop_reason(Some(&cong), &r(40, 40, 0.0, 0)).unwrap().contains("上行带宽不够"));
        let slow = ShareInfo { sent_fps: 40, encode_ms: 25, ..ok };
        assert!(drop_reason(Some(&slow), &r(40, 40, 0.0, 0)).unwrap().contains("编码跟不上"));
        assert!(drop_reason(Some(&ok), &r(50, 50, 6.0, 10)).unwrap().contains("网络丢包 6%"));
        assert!(drop_reason(Some(&ok), &r(60, 40, 0.0, 0)).unwrap().contains("本机解码"));
        assert!(drop_reason(None, &r(40, 40, 8.0, 5)).unwrap().contains("网络丢包"));
        assert_eq!(drop_reason(None, &r(40, 40, 0.0, 0)), None);
        let q = PeerQuality { rtt_ms: 120, loss_pct: 18, jitter_ms: 30, unstable: true };
        let t = video_route_explain(Some(true), Some(&q), 1, false);
        println!("{t}");
        assert!(t.contains("不稳") && t.contains("你选了画面「P2P」"));
        assert!(video_route_explain(Some(false), None, 0, false).contains("打不通"));
    }

    #[test]
    fn relay_comparison_text() {
        let t = relay_compare("阿豪", 62, 148, None);
        println!("{t}");
        assert!(t.contains("经 阿豪 中转：62 ms（当前）"));
        assert!(t.contains("经服务器中转：148 ms（慢 86 ms）"));
        assert!(t.contains("直连：打不通"));
        let q = PeerQuality { rtt_ms: 161, loss_pct: 22, jitter_ms: 95, unstable: true };
        assert!(relay_compare("阿豪", 62, 148, Some(&q)).contains("直连：不稳定（161 ms · 丢包 22% · 抖动 95 ms）"));
        let q = PeerQuality { rtt_ms: 40, loss_pct: 0, jitter_ms: 2, unstable: false };
        assert!(relay_compare("阿豪", 62, 148, Some(&q)).contains("直连：已打通 40 ms，但超出你的上行预算"));
    }
}

#[cfg(test)]
mod vol_tests {
    use super::*;
    #[test]
    fn vol_curve_roundtrip() {
        assert_eq!(pos_to_gain(0.5), 1.0);
        assert_eq!(pos_to_gain(1.0), 2.0);
        assert_eq!(pos_to_gain(0.0), 0.0);
        assert!((pos_to_gain(0.25) - 0.25).abs() < 1e-6);
        for g in [0.0f32, 0.1, 0.5, 1.0, 1.4, 2.0] {
            assert!((pos_to_gain(gain_to_pos(g)) - g).abs() < 1e-4, "{g}");
        }
    }
}
