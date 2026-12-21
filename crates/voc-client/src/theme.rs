//! VOC 的界面主题：深色配色、字号、间距、圆角，以及几个通用小组件。

use voc_i18n::{tn, tr};
use crate::voice::PeerQuality;
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Margin, RichText, Sense, Stroke, TextStyle, Vec2};

// ---------------------------------------------------------------- 配色

/// 一套配色（第 59 项：浅色 / 深色两套，颜色取自效果图——靛蓝强调色、绿色说话、红色闭麦 / 离开）
pub struct Palette {
    pub bg_base: Color32,
    pub rail: Color32,
    pub bg_sidebar: Color32,
    pub bg_panel: Color32,
    pub bg_elevated: Color32,
    pub bg_hover: Color32,
    pub bg_active: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub green: Color32,
    pub green_soft: Color32,
    pub yellow: Color32,
    pub yellow_soft: Color32,
    pub red: Color32,
    pub red_soft: Color32,
    /// 选中的底色（选中按钮、选中文字）：字是正文颜色，要看得清
    pub selection: Color32,
}

const fn c(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const DARK: Palette = Palette {
    bg_base: c(0x0F1115),
    rail: c(0x0A0C0F),
    bg_sidebar: c(0x14171C),
    bg_panel: c(0x1A1D23),
    bg_elevated: c(0x23272F),
    bg_hover: c(0x2B3039),
    bg_active: c(0x343A46),
    border: c(0x2A2E36),
    text: c(0xE8EAED),
    text_dim: c(0xB4BAC4),
    text_faint: c(0x8C94A1),
    accent: c(0x6D72F0),
    accent_hover: c(0xA5ABFF),
    accent_soft: c(0x25284A),
    green: c(0x4ADE80),
    green_soft: c(0x123222),
    yellow: c(0xFBBF24),
    yellow_soft: c(0x3A2A10),
    red: c(0xF87171),
    red_soft: c(0x3A1717),
    selection: c(0x6D72F0),
};

pub const LIGHT: Palette = Palette {
    bg_base: c(0xF4F5F7),
    rail: c(0xE9EBEF),
    bg_sidebar: c(0xFAFAFB),
    bg_panel: c(0xFFFFFF),
    bg_elevated: c(0xF1F2F5),
    bg_hover: c(0xE8EAEF),
    bg_active: c(0xDFE2EA),
    border: c(0xE3E5E9),
    text: c(0x1F2328),
    text_dim: c(0x4B5260),
    text_faint: c(0x646B78),
    accent: c(0x4F46E5),
    accent_hover: c(0x3730A3),
    accent_soft: c(0xEEF0FF),
    green: c(0x15803D),
    green_soft: c(0xE8F7EE),
    yellow: c(0xB45309),
    yellow_soft: c(0xFEF3E2),
    red: c(0xDC2626),
    red_soft: c(0xFDECEC),
    selection: c(0xC7CBFF),
};

pub const GRAPHITE_LIGHT: Palette = Palette {
    bg_base: c(0xF6F6F7),
    rail: c(0xEDEDEF),
    bg_sidebar: c(0xFAFAFA),
    bg_panel: c(0xFFFFFF),
    bg_elevated: c(0xF2F2F4),
    bg_hover: c(0xEBEBEE),
    bg_active: c(0xE2E2E7),
    border: c(0xE6E6E9),
    text: c(0x18181B),
    text_dim: c(0x52525B),
    text_faint: c(0x71717A),
    accent: c(0x5B5BD6),
    accent_hover: c(0x4646B4),
    accent_soft: c(0xEFEFFC),
    green: c(0x1F8F55),
    green_soft: c(0xE9F6EF),
    yellow: c(0xA16207),
    yellow_soft: c(0xFBF4E3),
    red: c(0xC93B3B),
    red_soft: c(0xFBEDED),
    selection: c(0xD9D9F7),
};
pub const GRAPHITE_DARK: Palette = Palette {
    bg_base: c(0x111113),
    rail: c(0x0C0C0E),
    bg_sidebar: c(0x161618),
    bg_panel: c(0x1B1B1E),
    bg_elevated: c(0x232326),
    bg_hover: c(0x2B2B2F),
    bg_active: c(0x333338),
    border: c(0x2A2A2E),
    text: c(0xECECEE),
    text_dim: c(0xB0B0B8),
    text_faint: c(0x85858F),
    accent: c(0x7171E6),
    accent_hover: c(0xAEAEF8),
    accent_soft: c(0x26263F),
    green: c(0x46C987),
    green_soft: c(0x15291F),
    yellow: c(0xE5B454),
    yellow_soft: c(0x2E2614),
    red: c(0xEE7272),
    red_soft: c(0x351A1C),
    selection: c(0x3A3A6E),
};
pub const STONE_LIGHT: Palette = Palette {
    bg_base: c(0xF5F4F2),
    rail: c(0xECEAE6),
    bg_sidebar: c(0xFAF9F7),
    bg_panel: c(0xFFFFFF),
    bg_elevated: c(0xF1EFEC),
    bg_hover: c(0xE9E6E1),
    bg_active: c(0xDFDBD5),
    border: c(0xE5E2DD),
    text: c(0x1C1917),
    text_dim: c(0x57534E),
    text_faint: c(0x78716C),
    accent: c(0x0F766E),
    accent_hover: c(0x115E59),
    accent_soft: c(0xE6F2F0),
    green: c(0x2F855A),
    green_soft: c(0xEAF4EC),
    yellow: c(0xA16207),
    yellow_soft: c(0xF8F1E0),
    red: c(0xB83A3A),
    red_soft: c(0xF8EBEA),
    selection: c(0xCBE6E1),
};
pub const STONE_DARK: Palette = Palette {
    bg_base: c(0x141312),
    rail: c(0x0E0D0C),
    bg_sidebar: c(0x191817),
    bg_panel: c(0x1E1C1B),
    bg_elevated: c(0x272523),
    bg_hover: c(0x302D2B),
    bg_active: c(0x3A3633),
    border: c(0x2E2B28),
    text: c(0xEEEBE7),
    text_dim: c(0xB9B3AC),
    text_faint: c(0x8E8780),
    accent: c(0x1E9C8E),
    accent_hover: c(0x7FD8CC),
    accent_soft: c(0x16302D),
    green: c(0x5CC98A),
    green_soft: c(0x17291E),
    yellow: c(0xE2B45A),
    yellow_soft: c(0x2F2716),
    red: c(0xE77B73),
    red_soft: c(0x361D1B),
    selection: c(0x1E4A45),
};
pub const SEA_LIGHT: Palette = Palette {
    bg_base: c(0xF4F6F9),
    rail: c(0xE8ECF2),
    bg_sidebar: c(0xF9FAFC),
    bg_panel: c(0xFFFFFF),
    bg_elevated: c(0xEFF2F6),
    bg_hover: c(0xE6EBF1),
    bg_active: c(0xDCE3EC),
    border: c(0xE1E6ED),
    text: c(0x0F172A),
    text_dim: c(0x475569),
    text_faint: c(0x64748B),
    accent: c(0x2563EB),
    accent_hover: c(0x1D4ED8),
    accent_soft: c(0xEAF1FE),
    green: c(0x15803D),
    green_soft: c(0xE8F5EC),
    yellow: c(0xA16207),
    yellow_soft: c(0xFBF3E1),
    red: c(0xC53030),
    red_soft: c(0xFBECEC),
    selection: c(0xCFDEFC),
};
pub const SEA_DARK: Palette = Palette {
    bg_base: c(0x0B0F17),
    rail: c(0x070A10),
    bg_sidebar: c(0x0F1420),
    bg_panel: c(0x131A27),
    bg_elevated: c(0x1A2231),
    bg_hover: c(0x222B3C),
    bg_active: c(0x2A3447),
    border: c(0x1F293A),
    text: c(0xE2E8F0),
    text_dim: c(0xA9B4C4),
    text_faint: c(0x7C889A),
    accent: c(0x3B7BEF),
    accent_hover: c(0x93B8FB),
    accent_soft: c(0x172A4A),
    green: c(0x4ACB8A),
    green_soft: c(0x112A1F),
    yellow: c(0xE6B450),
    yellow_soft: c(0x2B2412),
    red: c(0xEF7373),
    red_soft: c(0x341A1E),
    selection: c(0x1F3E73),
};

/// 配色风格（第 63 项，设置 → 外观）：(名字, 浅色, 深色)
pub const STYLES: [(&str, &Palette, &Palette); 4] = [
    (tn!("石墨"), &GRAPHITE_LIGHT, &GRAPHITE_DARK),
    (tn!("暖石"), &STONE_LIGHT, &STONE_DARK),
    (tn!("深海"), &SEA_LIGHT, &SEA_DARK),
    (tn!("靛蓝（0.6.3）"), &LIGHT, &DARK),
];
static STYLE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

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

pub fn p() -> &'static Palette {
    let (_, l, d) = STYLES[(STYLE.load(std::sync::atomic::Ordering::Relaxed) as usize).min(STYLES.len() - 1)];
    if is_light() {
        l
    } else {
        d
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
    BG_ELEVATED => bg_elevated, BG_HOVER => bg_hover, BG_ACTIVE => bg_active, BORDER => border, TEXT => text, TEXT_DIM => text_dim,
    TEXT_FAINT => text_faint, ACCENT => accent, ACCENT_HOVER => accent_hover, ACCENT_SOFT => accent_soft,
    GREEN => green, GREEN_SOFT => green_soft, YELLOW => yellow, YELLOW_SOFT => yellow_soft, RED => red, RED_SOFT => red_soft,
}

// 大块底色：云母窗口时半透明
#[allow(non_snake_case)]
pub fn BG_BASE() -> Color32 {
    glass_tint(p().bg_base)
}
#[allow(non_snake_case)]
pub fn RAIL() -> Color32 {
    glass_tint(p().rail)
}
#[allow(non_snake_case)]
pub fn BG_SIDEBAR() -> Color32 {
    glass_tint(p().bg_sidebar)
}
#[allow(non_snake_case)]
pub fn BG_PANEL() -> Color32 {
    glass_tint(p().bg_panel)
}

/// 外观：0 跟随系统，1 浅色，2 深色；style = 配色风格（STYLES 的下标）。每帧调一次，变了才重设样式（第 59 / 63 项）。translucent = 云母窗口
pub fn sync(ctx: &egui::Context, mode: u8, style: u8, translucent: bool) {
    TRANSLUCENT.store(translucent, std::sync::atomic::Ordering::Relaxed);
    let style = style.min(STYLES.len() as u8 - 1);
    let style_changed = STYLE.swap(style, std::sync::atomic::Ordering::Relaxed) != style;
    let light = match mode {
        1 => true,
        2 => false,
        _ => ctx.system_theme().is_some_and(|t| t == egui::Theme::Light),
    };
    static APPLIED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    let want = if light { 1 } else { 2 };
    if APPLIED.swap(want, std::sync::atomic::Ordering::Relaxed) != want || style_changed {
        LIGHT_ON.store(light, std::sync::atomic::Ordering::Relaxed);
        apply(ctx);
        // 系统标题栏也跟着换颜色
        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if light { egui::SystemTheme::Light } else { egui::SystemTheme::Dark }));
    }
}

/// 应用全局样式
pub fn apply(ctx: &egui::Context) {
    ctx.set_visuals(visuals());
    ctx.all_styles_mut(|s| {
        s.visuals = visuals();
        s.text_styles = [
            (TextStyle::Heading, FontId::new(19.0, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(14.5, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(13.5, FontFamily::Monospace)),
        ]
        .into();
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.window_margin = Margin::same(16);
        s.spacing.menu_margin = Margin::same(8);
        s.spacing.slider_width = 200.0;
        s.spacing.combo_width = 220.0;
    });
}

fn visuals() -> egui::Visuals {
    let mut v = if is_light() { egui::Visuals::light() } else { egui::Visuals::dark() };
    v.override_text_color = Some(TEXT());
    v.panel_fill = BG_PANEL();
    v.window_fill = p().bg_panel;
    v.extreme_bg_color = BG_BASE();
    v.faint_bg_color = BG_ELEVATED();
    v.code_bg_color = BG_ELEVATED();
    v.hyperlink_color = ACCENT_HOVER();
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(10);
    v.window_stroke = Stroke::new(1.0, BORDER());
    let sh = if is_light() { 40 } else { 140 };
    v.window_shadow = egui::epaint::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(sh) };
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha((sh as u16 * 6 / 7) as u8) };
    // 浅色：选中的底色用浅靛蓝（字是深色的，深靛蓝底上看不清）
    v.selection.bg_fill = p().selection;
    v.slider_trailing_fill = true; // 滑条左侧用强调色填充，更容易看清
    v.selection.stroke = Stroke::new(1.0, TEXT());

    let r = CornerRadius::same(8);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = BG_PANEL();
    w.noninteractive.weak_bg_fill = BG_PANEL();
    w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER());
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_DIM());
    w.noninteractive.corner_radius = r;

    w.inactive.bg_fill = BG_ELEVATED();
    w.inactive.weak_bg_fill = BG_ELEVATED();
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, TEXT());
    w.inactive.corner_radius = r;

    w.hovered.bg_fill = BG_HOVER();
    w.hovered.weak_bg_fill = BG_HOVER();
    w.hovered.bg_stroke = Stroke::new(1.0, BORDER());
    w.hovered.fg_stroke = Stroke::new(1.0, TEXT());
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = BG_ACTIVE();
    w.active.weak_bg_fill = BG_ACTIVE();
    w.active.bg_stroke = Stroke::new(1.0, ACCENT());
    w.active.fg_stroke = Stroke::new(1.0, TEXT());
    w.active.corner_radius = r;
    w.active.expansion = 0.0;

    w.open.bg_fill = BG_ACTIVE();
    w.open.weak_bg_fill = BG_ACTIVE();
    w.open.corner_radius = r;
    v
}

// ---------------------------------------------------------------- 小组件

/// 圆角小标签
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

/// 音量滑块（0～200%，gain 是倍数 0～2）：按人耳感觉走，数值框里写百分比（也能直接输入）；靠近 100% 时吸到 100%。
/// 只是一个控件（不包子区域），放在会换行的一行里也能整个换行
pub fn vol_slider(ui: &mut egui::Ui, gain: &mut f32, text: &str, width: f32) -> egui::Response {
    vol_slider_ex(ui, gain, text, width, true)
}

pub fn vol_slider_ex(ui: &mut egui::Ui, gain: &mut f32, text: &str, width: f32, enabled: bool) -> egui::Response {
    let mut p = gain_to_pos(*gain) as f64;
    let old_w = ui.spacing().slider_width;
    ui.spacing_mut().slider_width = width;
    let mut slider = egui::Slider::new(&mut p, 0.0..=1.0)
        .custom_formatter(|p, _| format!("{:.0}%", pos_to_gain(p as f32) * 100.0))
        .custom_parser(|t| t.trim().trim_end_matches('%').trim().parse::<f64>().ok().map(|g| gain_to_pos((g / 100.0).clamp(0.0, 2.0) as f32) as f64));
    if !text.is_empty() {
        slider = slider.text(text);
    }
    let r = ui.add_enabled(enabled, slider);
    ui.spacing_mut().slider_width = old_w;
    if r.changed() {
        let g = pos_to_gain(p as f32);
        *gain = if (g - 1.0).abs() < 0.04 { 1.0 } else { (g * 100.0).round() / 100.0 };
    }
    let db = if *gain > 0.0 { 20.0 * gain.log10() } else { f32::NEG_INFINITY };
    r.on_hover_text(if db.is_finite() { tr!("{0}%（{1} dB）", "0" => format!("{:.0}", *gain * 100.0), "1" => format!("{:+.1}", db)) } else { tr("0%（静音）").into() })
}

/// 先量好整块的大小再占位（第 73 项）：一行放不下时整个换到下一行，不会被挤成一个字一行
pub fn pill(ui: &mut egui::Ui, text: impl Into<String>, fg: Color32, bg: Color32) -> egui::Response {
    let galley = egui::WidgetText::from(RichText::new(text.into()).size(12.0).color(fg)).into_galley(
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
            CornerRadius::same(6),
            bg,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 38)),
            egui::StrokeKind::Inside,
        );
        p.galley(rect.min + pad + egui::vec2(1.0, 1.0), galley, fg);
    }
    resp
}

/// 分区标题（小号、偏灰）
/// 设置页里的说明小字
pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(12.0).color(TEXT_DIM()));
}

pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).size(12.0).strong().color(TEXT_FAINT()));
    ui.add_space(2.0);
}

/// 卡片容器
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(BG_ELEVATED())
        .corner_radius(CornerRadius::same(14))
        .stroke(Stroke::new(1.0, BORDER()))
        .inner_margin(Margin::same(20))
        .show(ui, add)
        .inner
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Normal,
    /// 开着某个「关闭」状态（例如闭麦）：红色
    Danger,
}

/// 方形图标按钮（线条图标，第 59 项）
pub fn icon_button(ui: &mut egui::Ui, icon: crate::icons::Icon, tooltip: &str, tone: Tone) -> egui::Response {
    let size = Vec2::splat(34.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hover = resp.hovered();
    let (bg, fg) = match (tone, hover) {
        (Tone::Danger, _) => (RED_SOFT(), RED()),
        (Tone::Normal, true) => (BG_HOVER(), TEXT()),
        (Tone::Normal, false) => (Color32::TRANSPARENT, TEXT_DIM()),
    };
    // 悬停时底色淡入（轻动画）
    let t = ui.ctx().animate_bool_with_time(resp.id, hover || tone != Tone::Normal, 0.12);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), bg.gamma_multiply(t.max(if tone == Tone::Normal { 0.0 } else { 1.0 })));
    crate::icons::paint(p, rect.shrink(8.0), icon, fg);
    resp.on_hover_text(tooltip)
}

/// 控制台按钮的状态
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Btn {
    Normal,
    /// 开着（共享中、伴奏中）
    On,
    /// 「关」的状态（闭麦、静音）：红色
    Danger,
    /// 离开：红底白图标
    Leave,
}

/// 只显示图标、不显示文字（设置 → 外观 → 底部按钮，第 99-2 项）
static CONSOLE_ICONS_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn set_console_icons_only(on: bool) {
    CONSOLE_ICONS_ONLY.store(on, std::sync::atomic::Ordering::Relaxed);
}
pub fn console_icons_only() -> bool {
    CONSOLE_ICONS_ONLY.load(std::sync::atomic::Ordering::Relaxed) || console_squeeze() > 0
}

/// 窗口窄、放不下时临时压缩控制台按钮：0 = 不压缩，否则 = 只显示图标、每个按钮这么宽（第 108-5 项）
static CONSOLE_SQUEEZE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub fn set_console_squeeze(w: u32) {
    CONSOLE_SQUEEZE.store(w, std::sync::atomic::Ordering::Relaxed);
}
fn console_squeeze() -> u32 {
    CONSOLE_SQUEEZE.load(std::sync::atomic::Ordering::Relaxed)
}

/// 控制台按钮有多宽（按现在的显示方式）
pub fn tool_button_w(ui: &egui::Ui, label: &str, state: Btn) -> f32 {
    let leave = state == Btn::Leave;
    match (console_icons_only(), console_squeeze()) {
        (true, w @ 1..48) => w as f32,
        (true, _) => if leave { 64.0 } else { 48.0 },
        (false, _) => {
            let text_w = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(11.5), Color32::PLACEHOLDER).size().x;
            (if leave { 84.0_f32 } else { 64.0 }).max(text_w + 16.0)
        }
    }
}

fn btn_colors(state: Btn, hover: bool) -> (Color32, Color32) {
    match state {
        Btn::Leave => (if hover { RED().gamma_multiply(0.85) } else { RED() }, Color32::WHITE),
        Btn::Danger => (if hover { RED_SOFT().gamma_multiply(1.3) } else { RED_SOFT() }, RED()),
        Btn::On => (ACCENT_SOFT(), ACCENT_HOVER()),
        Btn::Normal => (if hover { BG_HOVER() } else { BG_ELEVATED() }, TEXT_DIM()),
    }
}

/// 控制台按钮：图标在上、字在下（第 99-3 项）。left_only：右边连着设备下拉箭头，右侧不圆角
pub fn tool_button_ex(ui: &mut egui::Ui, icon: crate::icons::Icon, label: &str, state: Btn, left_only: bool) -> egui::Response {
    use crate::icons::{self, Slot, Tint};
    let icons_only = console_icons_only();
    let size = Vec2::new(tool_button_w(ui, label, state), if icons_only { 48.0 } else { 58.0 });
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let (bg, fg) = btn_colors(state, resp.hovered());
    let p = ui.painter();
    let cr = if left_only { CornerRadius { nw: 12, sw: 12, ne: 0, se: 0 } } else { CornerRadius::same(12) };
    // 磁贴样式：离开按钮是淡红底 + 红色磁贴（和效果图一样），不是整块红
    let tile = icons::style() == icons::Style::Tile;
    let bg = if tile && state == Btn::Leave { RED_SOFT() } else { bg };
    p.rect_filled(rect, cr, bg);
    let ic_c = if icons_only { rect.center() } else { egui::pos2(rect.center().x, rect.top() + 21.0) };
    let ic = egui::Rect::from_center_size(ic_c, Vec2::splat(if tile { 26.0 } else { 22.0 }));
    let tint = match state {
        Btn::Leave if tile => Tint::Fixed(RED()),
        Btn::Leave => Tint::Fixed(Color32::WHITE),
        Btn::Danger => Tint::Fixed(RED()),
        Btn::On => Tint::On,
        Btn::Normal => Tint::Auto(fg),
    };
    icons::paint_with(p, ic, icon, tint, Slot::Button);
    if !icons_only {
        let tc = if tile && state == Btn::Leave { RED() } else { fg };
        p.text(egui::pos2(rect.center().x, rect.bottom() - 12.0), egui::Align2::CENTER_CENTER, label, FontId::proportional(11.5), tc);
    }
    if icons_only {
        resp.on_hover_text(label)
    } else {
        resp
    }
}

pub fn tool_button(ui: &mut egui::Ui, icon: crate::icons::Icon, label: &str, state: Btn) -> egui::Response {
    tool_button_ex(ui, icon, label, state, false)
}

/// 控制台按钮右边的小箭头（选麦克风 / 扬声器）：点开用 egui::Popup::menu 挂菜单
pub fn tool_chevron(ui: &mut egui::Ui, state: Btn) -> egui::Response {
    let h = if console_icons_only() { 48.0 } else { 58.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(22.0, h), Sense::click());
    let (bg, fg) = btn_colors(state, resp.hovered());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius { nw: 0, sw: 0, ne: 12, se: 12 }, bg);
    crate::icons::paint_with(p, egui::Rect::from_center_size(rect.center(), Vec2::splat(14.0)), crate::icons::Icon::ChevronDown, crate::icons::Tint::Fixed(if state == Btn::Danger { RED() } else { TEXT_FAINT() }), crate::icons::Slot::Inline);
    let _ = fg;
    resp
}

/// 小方块图标按钮（标签页上的关闭、搜索的上下条……代替「✕ ▲ ▼」文字）
pub fn mini_icon_button(ui: &mut egui::Ui, icon: crate::icons::Icon, tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    let hover = resp.hovered();
    let p = ui.painter();
    if hover {
        p.rect_filled(rect, CornerRadius::same(6), BG_HOVER());
    }
    crate::icons::paint(p, rect.shrink(5.0), icon, if hover { TEXT() } else { TEXT_FAINT() });
    resp.on_hover_text(tooltip)
}

/// 设置页左侧导航的一项：彩色磁贴图标 + 名字（第 99-4 项）
pub fn nav_item(ui: &mut egui::Ui, icon: crate::icons::Icon, text: &str, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width().max(140.0), 36.0), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, CornerRadius::same(8), BG_ACTIVE());
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(8), BG_HOVER());
    }
    crate::icons::paint_nav(p, egui::Rect::from_center_size(egui::pos2(rect.left() + 20.0, rect.center().y), Vec2::splat(24.0)), icon);
    let g = p.layout_no_wrap(text.to_string(), FontId::proportional(13.5), if selected { TEXT() } else { TEXT_DIM() });
    p.galley(egui::pos2(rect.left() + 40.0, rect.center().y - g.size().y / 2.0), g, TEXT());
    resp
}

/// 一段会换行的提示，前面一个图标（警告、注意）
pub fn warn_text(ui: &mut egui::Ui, text: &str, color: Color32) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        crate::icons::show(ui, crate::icons::Icon::Warn, 16.0, color);
        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(color)).wrap());
    });
}

/// 带图标的圆角小标签（第 99-1 项：代替文字前面的表情符号）
/// 字传空的就只显示图标（窄窗口）
pub fn pill_icon(ui: &mut egui::Ui, icon: crate::icons::Icon, text: impl Into<String>, fg: Color32, bg: Color32) -> egui::Response {
    let galley = egui::WidgetText::from(RichText::new(text.into()).size(12.0).color(fg)).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body);
    let pad = egui::vec2(7.0, 2.0);
    let ic = 13.0;
    let text_w = if galley.size().x > 0.0 { 4.0 + galley.size().x } else { 0.0 };
    let size = egui::vec2(pad.x * 2.0 + ic + text_w + 2.0, galley.size().y.max(ic) + pad.y * 2.0 + 2.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect(rect, CornerRadius::same(6), bg, Stroke::new(1.0, Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 38)), egui::StrokeKind::Inside);
        let ir = egui::Rect::from_center_size(egui::pos2(rect.left() + pad.x + 1.0 + ic / 2.0, rect.center().y), Vec2::splat(ic));
        crate::icons::paint(p, ir, icon, fg);
        p.galley(egui::pos2(ir.right() + 4.0, rect.center().y - galley.size().y / 2.0), galley, fg);
    }
    resp
}

/// pill_icon 有多宽
pub fn pill_w(ui: &egui::Ui, text: &str) -> f32 {
    33.0 + ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(12.0), Color32::PLACEHOLDER).size().x
}

/// 标签页有多宽
pub fn tab_w(ui: &egui::Ui, text: &str, badge: u32) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(13.5), Color32::PLACEHOLDER).size().x + 38.0 + if badge > 0 { 22.0 } else { 0.0 }
}

/// 不带底色的小标签：图标 + 一小段彩色字（侧栏的线路、伴奏这类次要信息，第 99-3 项）
pub fn chip(ui: &mut egui::Ui, icon: crate::icons::Icon, text: impl Into<String>, fg: Color32) -> egui::Response {
    let galley = egui::WidgetText::from(RichText::new(text.into()).size(12.0).color(fg)).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body);
    let ic = 14.0;
    let size = egui::vec2(ic + 4.0 + galley.size().x, galley.size().y.max(ic) + 2.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let ir = egui::Rect::from_center_size(egui::pos2(rect.left() + ic / 2.0, rect.center().y), Vec2::splat(ic));
        crate::icons::paint(p, ir, icon, fg);
        p.galley(egui::pos2(ir.right() + 4.0, rect.center().y - galley.size().y / 2.0), galley, fg);
    }
    resp
}

/// 紧凑：侧栏成员行、卡片矮一些（设置 → 外观 → 界面密度，第 99-2 项）
static COMPACT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn set_compact(on: bool) {
    COMPACT.store(on, std::sync::atomic::Ordering::Relaxed);
}
pub fn compact() -> bool {
    COMPACT.load(std::sync::atomic::Ordering::Relaxed)
}

/// 卡片底色：比面板亮一点点（深色），浅色主题是很淡的灰
pub fn card_bg() -> Color32 {
    if is_light() {
        c(0xF7F7F9)
    } else {
        let (a, b) = (BG_PANEL(), BG_ELEVATED());
        let m = |x: u8, y: u8| ((x as u16 + y as u16) / 2) as u8;
        Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
    }
}

/// 只有图标的分段按钮（卡片 / 列表切换）
pub fn icon_tab(ui: &mut egui::Ui, icon: crate::icons::Icon, selected: bool, tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(32.0, 30.0), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, CornerRadius::same(7), if is_light() { Color32::WHITE } else { BG_ACTIVE() });
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(7), BG_HOVER());
    }
    crate::icons::paint(p, egui::Rect::from_center_size(rect.center(), Vec2::splat(16.0)), icon, if selected { TEXT() } else { TEXT_FAINT() });
    resp.on_hover_text(tooltip)
}

/// 主按钮带图标（例如「观看」）
pub fn primary_icon_button(ui: &mut egui::Ui, icon: crate::icons::Icon, text: &str, width: f32) -> egui::Response {
    let img = crate::icons::image(ui.ctx(), icon, 18.0, Color32::WHITE);
    let btn = egui::Button::image_and_text(img, RichText::new(text).strong().color(Color32::WHITE))
        .fill(ACCENT())
        .corner_radius(CornerRadius::same(10))
        .min_size(Vec2::new(width, 38.0));
    ui.add(btn)
}

/// 说话提示用细边框（不画声纹环，设置 → 外观，第 99-2 项）
static SPEAK_BORDER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn set_speak_border(on: bool) {
    SPEAK_BORDER.store(on, std::sync::atomic::Ordering::Relaxed);
}
pub fn speak_border() -> bool {
    SPEAK_BORDER.load(std::sync::atomic::Ordering::Relaxed)
}

/// 声纹环（第 99-3 项）：说话的人头像外一圈长短跳动的小竖线。r = 头像半径，t = 时间（秒），level 0～1
pub fn voice_ring(p: &egui::Painter, c: egui::Pos2, r: f32, t: f64, level: f32) {
    let n = if r > 24.0 { 40 } else { 28 };
    let base = r + 4.0;
    let max_len = (r * 0.28).clamp(4.0, 10.0);
    p.circle_stroke(c, r + 1.5, Stroke::new(2.0, GREEN()));
    for i in 0..n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let k = i as f64;
        let wob = (0.5 + 0.5 * (t * 7.0 + k * 1.7).sin()) * (0.55 + 0.45 * (t * 3.1 + k * 0.53).cos().abs());
        let len = 2.0 + max_len * level * wob as f32;
        let (sn, cs) = a.sin_cos();
        let d = Vec2::new(cs, sn);
        let alpha = 0.55 + 0.45 * wob as f32;
        p.line_segment([c + d * base, c + d * (base + len)], Stroke::new(2.0, GREEN().gamma_multiply(alpha)));
    }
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

/// 标签页按钮：图标 + 字（第 99-3 项：放在 tab_bar 里，选中是亮一档的底、粗字）
pub fn tab(ui: &mut egui::Ui, icon: crate::icons::Icon, text: &str, selected: bool, badge: u32) -> egui::Response {
    let font = FontId::proportional(13.5);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(tab_w(ui, text, badge), 30.0), Sense::click());
    let fg = if selected {
        TEXT()
    } else if resp.hovered() {
        TEXT()
    } else {
        TEXT_DIM()
    };
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, CornerRadius::same(7), if is_light() { Color32::WHITE } else { BG_ACTIVE() });
        if is_light() {
            p.rect_stroke(rect, CornerRadius::same(7), Stroke::new(1.0, BORDER()), egui::StrokeKind::Inside);
        }
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(7), BG_HOVER());
    }
    crate::icons::paint(p, egui::Rect::from_center_size(egui::pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(16.0)), icon, if selected { ACCENT_HOVER() } else { TEXT_FAINT() });
    let g = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    p.galley(egui::pos2(rect.left() + 30.0, rect.center().y - g.size().y / 2.0), g, fg);
    if badge > 0 {
        let bc = egui::pos2(rect.right() - 14.0, rect.center().y);
        let txt = if badge > 99 { "99+".to_string() } else { badge.to_string() };
        let bg = p.layout_no_wrap(txt, FontId::proportional(11.0), Color32::WHITE);
        let br = egui::Rect::from_center_size(bc, Vec2::new(bg.size().x.max(8.0) + 8.0, 16.0));
        p.rect_filled(br, CornerRadius::same(8), RED());
        p.galley(br.center() - bg.size() / 2.0, bg, Color32::WHITE);
    }
    resp
}

/// 一排标签页的外框（分段控件的样子）
pub fn tab_bar<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(if is_light() { c(0xF0F0F3) } else { BG_BASE() })
        .stroke(Stroke::new(1.0, BORDER()))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(add).inner
        })
        .inner
}

/// 主按钮（强调色，可指定宽度）
pub fn primary_button(ui: &mut egui::Ui, text: &str, width: f32, enabled: bool) -> egui::Response {
    let btn = egui::Button::new(RichText::new(text).strong().color(Color32::WHITE))
        .fill(if enabled { ACCENT() } else { BG_ACTIVE() })
        .corner_radius(CornerRadius::same(10))
        .min_size(Vec2::new(width, 38.0));
    ui.add_enabled(enabled, btn)
}

/// 名字 → 稳定的头像颜色
pub fn name_color(name: &str) -> Color32 {
    let h = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    // 降饱和、明度统一的一组颜色（第 63 项：比纯色更沉稳）
    const P: [Color32; 8] = [
        c(0xC0727F),
        c(0x5A9A84),
        c(0xC09A55),
        c(0xC27660),
        c(0x5F86BF),
        c(0x8A7CC0),
        c(0x4C9AA0),
        c(0xA67AAE),
    ];
    P[h as usize % P.len()]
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

/// 头像上要画的额外信息（第 98-75 / 98-76 项）
#[derive(Default)]
pub struct Face<'a> {
    /// 自定义头像（没有就画字母）
    pub tex: Option<&'a egui::TextureHandle>,
    /// 在线状态：None = 对方是旧版本 / 不知道，不画点
    pub status: Option<u8>,
}

/// 状态点颜色：在线绿、离开黄、勿扰红
pub fn status_color(s: u8) -> Color32 {
    match s {
        voc_proto::e2e::STATUS_AWAY => YELLOW(),
        voc_proto::e2e::STATUS_DND => RED(),
        _ => GREEN(),
    }
}

/// 圆形头像（说话时外圈绿色光环）：有自定义图片就画图片，右下角画在线状态点
pub fn avatar_face(ui: &mut egui::Ui, name: &str, size: f32, speaking: bool, face: &Face) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let r = size / 2.0;
    if speaking {
        p.circle_filled(c, r, GREEN_SOFT());
        p.circle_stroke(c, r - 1.0, Stroke::new(2.0, GREEN()));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
    }
    paint_face(p, c, r - 3.0, name, face.tex, size * 0.42);
    if let Some(st) = face.status {
        paint_status_dot(p, c, r, st);
    }
    resp
}

/// 在 c 画一个半径 r 的圆形头像：有图贴图（圆形裁切），没图画名字首字
pub fn paint_face(p: &egui::Painter, c: egui::Pos2, r: f32, name: &str, tex: Option<&egui::TextureHandle>, font: f32) {
    if let Some(tex) = tex {
        // egui 没有圆形遮罩：用细分的扇形网格贴图
        let mut mesh = egui::Mesh::with_texture(tex.id());
        let n = 48u32;
        mesh.vertices.push(egui::epaint::Vertex { pos: c, uv: egui::pos2(0.5, 0.5), color: Color32::WHITE });
        for k in 0..=n {
            let a = k as f32 / n as f32 * std::f32::consts::TAU;
            let (sn, cs) = a.sin_cos();
            mesh.vertices.push(egui::epaint::Vertex { pos: c + Vec2::new(cs, sn) * r, uv: egui::pos2(0.5 + cs * 0.5, 0.5 + sn * 0.5), color: Color32::WHITE });
            if k > 0 {
                mesh.indices.extend_from_slice(&[0, k, k + 1]);
            }
        }
        p.add(mesh);
    } else {
        p.circle_filled(c, r, name_color(name));
        let ch: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        p.text(c, egui::Align2::CENTER_CENTER, ch, FontId::proportional(font), Color32::WHITE);
    }
}

/// 头像右下角的状态点（r = 头像外圈半径）
pub fn paint_status_dot(p: &egui::Painter, c: egui::Pos2, r: f32, status: u8) {
    let dr = (r * 0.28).max(3.5);
    let dc = c + Vec2::splat(r * 0.70);
    p.circle_filled(dc, dr + 1.5, BG_PANEL());
    p.circle_filled(dc, dr, status_color(status));
}

/// 直连状态小标签。`voice_direct`：语音是否正在直连（否则是超出预算走中转）。第 99-3 项：图标 + 字，不带底色
pub fn quality_chip(ui: &mut egui::Ui, q: &PeerQuality, voice_direct: bool, video_direct: bool) -> egui::Response {
    use crate::icons::Icon;
    let detail = tr!("延迟 {0} ms · 丢包 {1}% · 抖动 {2} ms", "0" => q.rtt_ms, "1" => q.loss_pct, "2" => q.jitter_ms);
    if q.unstable {
        chip(ui, Icon::Warn, tr("不稳·中转"), YELLOW()).on_hover_text(tr!("P2P 直连不稳定（{detail}），已自动改走服务器中转；连续稳定后会自动切回直连", "detail" => detail))
    } else if voice_direct {
        let fg = latency_colors(q.rtt_ms).0;
        let tip = if video_direct { tr("P2P 直连：语音和你共享的画面都不经过服务器") } else { tr("P2P 直连：语音不经过服务器") };
        chip(ui, Icon::Direct, format!("{} ms", q.rtt_ms), fg).on_hover_text(format!("{tip}\n{detail}"))
    } else {
        chip(ui, Icon::Server, tr!("{0} ms·中转", "0" => q.rtt_ms), TEXT_FAINT())
            .on_hover_text(tr!("已打通 P2P，但超出你设置的上行带宽预算，你的语音经服务器中转给他\n{detail}", "detail" => detail))
    }
}

/// 按往返延迟选颜色（和直连徽章一致）
fn latency_colors(ms: u32) -> (Color32, Color32) {
    if ms < 80 {
        (GREEN(), GREEN_SOFT())
    } else if ms < 200 {
        (YELLOW(), YELLOW_SOFT())
    } else {
        (RED(), RED_SOFT())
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

/// 「经 某人 62 ms」小标签，悬停显示线路对比
pub fn relay_chip(ui: &mut egui::Ui, via_name: &str, ms: u32, server_ms: u32, direct: Option<&PeerQuality>) -> egui::Response {
    let fg = latency_colors(ms).0;
    chip(ui, crate::icons::Icon::Relay, format!("{ms} ms"), fg).on_hover_text(relay_compare(via_name, ms, server_ms, direct))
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

/// 打洞状态小标签（已打通的用 quality_chip，不走这里）
pub fn link_state_chip(ui: &mut egui::Ui, st: LinkState) -> egui::Response {
    use crate::voice::PunchState::*;
    let fast = crate::voice::PUNCH_FAST_SECS;
    let (text, tip, fg, bg) = match st {
        LinkState::Punch(WaitingKeys) | LinkState::Preparing => (
            tr("准备直连").to_string(),
            tr("正在交换端到端密钥和地址，马上开始打洞。现在语音走服务器。").to_string(),
            TEXT_FAINT(),
            BG_ELEVATED(),
        ),
        LinkState::Punch(Punching(s)) => (
            tr!("打洞 {s}s", "s" => s),
            tr!("正在和他建立 P2P 直连（最多快速尝试 {fast} 秒）。打通前语音走服务器。", "fast" => fast),
            YELLOW(),
            YELLOW_SOFT(),
        ),
        LinkState::Punch(Failed(s)) => (
            tr("走服务器").to_string(),
            tr!("已经尝试 {s} 秒还没打通（通常是两边的路由器都比较严格），语音走服务器；有合适的队友时会改由队友中继。\n仍会每 2 秒重试一次。", "s" => s),
            TEXT_FAINT(),
            BG_ELEVATED(),
        ),
        LinkState::Punch(Connected(_)) => (tr("已打通").to_string(), String::new(), GREEN(), GREEN_SOFT()),
        LinkState::MeOff => (
            tr("未开直连").to_string(),
            tr("你关闭了 P2P 直连，语音走服务器。可以在 设置 → 网络 打开。").to_string(),
            TEXT_FAINT(),
            BG_ELEVATED(),
        ),
        LinkState::ThemOff => (tr("对方未开直连").to_string(), tr("对方关闭了 P2P 直连，语音走服务器。").to_string(), TEXT_FAINT(), BG_ELEVATED()),
        LinkState::ThemTcp => (
            tr("UDP 不通").to_string(),
            tr("对方的网络封锁了 UDP，只能经服务器的加密 TCP 通道，无法直连，延迟会高一些。").to_string(),
            TEXT_FAINT(),
            BG_ELEVATED(),
        ),
    };
    let _ = bg;
    let icon = match st {
        LinkState::Punch(Connected(_)) => crate::icons::Icon::Direct,
        LinkState::Punch(Punching(_)) => crate::icons::Icon::Refresh,
        _ => crate::icons::Icon::Server,
    };
    let r = chip(ui, icon, text, fg);
    if tip.is_empty() {
        r
    } else {
        r.on_hover_text(tip)
    }
}

/// 分段选择（像一排胶囊按钮）
pub fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    egui::Frame::new().fill(if is_light() { c(0xF0F0F3) } else { BG_BASE() }).stroke(Stroke::new(1.0, BORDER())).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (v, label) in options {
                let sel = *value == *v;
                let rt = RichText::new(*label).color(if sel { TEXT() } else { TEXT_DIM() });
                let btn = egui::Button::new(if sel { rt.strong() } else { rt })
                    .fill(if sel { if is_light() { Color32::WHITE } else { BG_ACTIVE() } } else { Color32::TRANSPARENT })
                    .stroke(if sel && is_light() { Stroke::new(1.0, BORDER()) } else { Stroke::NONE })
                    .corner_radius(CornerRadius::same(7))
                    .min_size(Vec2::new(64.0, 28.0));
                if ui.add(btn).clicked() && !sel {
                    *value = *v;
                    changed = true;
                }
            }
        });
    });
    changed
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
