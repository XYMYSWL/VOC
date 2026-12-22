//! 新界面（第 110 项）用的小组件：卡片、头像、状态角标、说话提示、信号格、开关、滑条、设置页的一行。

use super::*;
use eframe::egui::{Align2, Painter, Pos2, Response, StrokeKind, Ui};
use std::time::Duration;

// ---------------------------------------------------------------- 卡片

/// 画一块卡片的底（按主题：投影 / 纯色 / 细线 / 凹槽）
pub fn paint_card(p: &Painter, rect: Rect, fill: Color32) {
    paint_card_r(p, rect, fill, r_card());
}
pub fn paint_card_r(p: &Painter, rect: Rect, fill: Color32, r: CornerRadius) {
    if shape().card == Card::Shadow {
        let sh = egui::epaint::Shadow { offset: [0, 1], blur: 4, spread: 0, color: shadow_color(0.9) };
        p.add(sh.as_shape(rect, r));
    }
    p.rect_filled(rect, r, fill);
    card_edge(p, rect, r);
}
fn card_edge(p: &Painter, rect: Rect, r: CornerRadius) {
    match shape().card {
        Card::Outline => {
            p.rect_stroke(rect, r, Stroke::new(1.0, BORDER()), StrokeKind::Inside);
        }
        Card::Groove => {
            p.rect_stroke(rect, r, Stroke::new(1.0, BORDER()), StrokeKind::Inside);
            let e = if is_light() { Color32::from_white_alpha(230) } else { Color32::from_white_alpha(18) };
            let k = r.nw as f32;
            p.hline((rect.left() + k)..=(rect.right() - k), rect.top() + 1.5, Stroke::new(1.0, e));
        }
        _ => {}
    }
}

/// 卡片容器
pub fn card_frame(margin: Margin) -> egui::Frame {
    let mut f = egui::Frame::new().fill(PANEL()).corner_radius(r_card()).inner_margin(margin);
    match shape().card {
        Card::Outline | Card::Groove => f = f.stroke(Stroke::new(1.0, BORDER())),
        Card::Shadow => f = f.shadow(egui::epaint::Shadow { offset: [0, 1], blur: 4, spread: 0, color: shadow_color(0.9) }),
        Card::Fill => {}
    }
    f
}

/// 浮在上面的面板（名片、伴奏、麦克风……）的外框
pub fn pop_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL())
        .corner_radius(CornerRadius::same(shape().r_card + 2))
        .stroke(Stroke::new(1.0, BORDER()))
        .shadow(egui::epaint::Shadow { offset: [0, 10], blur: 36, spread: 0, color: shadow_color(1.2) })
        .inner_margin(Margin::same(16))
}

// ---------------------------------------------------------------- 弹窗

/// 弹窗怎么关
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shut {
    /// 只能用里面的按钮（一定要用户选一个）
    Never,
    /// 右上角 ✕ 或 Esc
    Button,
    /// 点外面也关（没有要填的东西时）
    Outside,
}

/// 弹窗后面怎么处理：0 压暗，1 已经垫了毛玻璃，2 这一帧先不画弹窗（正在截毛玻璃要用的图）
static BEHIND: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub fn set_behind_dialogs(v: u8) {
    BEHIND.store(v, std::sync::atomic::Ordering::Relaxed);
}

/// 弹窗（第 110-B 项）：在窗口正中，标题在左、右上角关闭，后面的界面压暗、点不到。
/// 返回（里面的结果，要不要关）；这一帧没画时结果是 None
pub fn dialog<R>(ctx: &egui::Context, id: &str, title: &str, width: f32, shut: Shut, add: impl FnOnce(&mut Ui) -> R) -> (Option<R>, bool) {
    let behind = BEHIND.load(std::sync::atomic::Ordering::Relaxed);
    if behind == 2 {
        return (None, false);
    }
    let full = ctx.content_rect();
    let pad: i8 = if full.width() < 500.0 { 14 } else { 20 };
    let w = width.min(full.width() - 24.0 - 2.0 * pad as f32).max(120.0);
    let dim = match behind {
        1 => Color32::TRANSPARENT,
        _ => Color32::from_black_alpha(if is_light() { 70 } else { 130 }),
    };
    let mut close = false;
    let m = egui::Modal::new(egui::Id::unique(("dialog", id))).backdrop_color(dim).frame(pop_frame().inner_margin(Margin::symmetric(pad, 18))).show(ctx, |ui| {
        ui.set_width(w);
        ui.horizontal(|ui| {
            ui.set_min_height(32.0);
            let g = truncated(ui.painter(), title, bold(H3), TEXT(), w - if shut == Shut::Never { 0.0 } else { 40.0 });
            ui.add(egui::Label::new(g).selectable(false));
            if shut != Shut::Never {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = icon_button_sized(ui, crate::icons::Icon::Close, voc_i18n::tr("关闭"), Tone::Normal, 32.0, 16.0).clicked();
                });
            }
        });
        ui.add_space(4.0);
        // min_scrolled_height：里面变高时窗口跟着变高（不设的话只有上一帧那么高，会切掉最后一行）
        let h = (full.height() - 110.0).max(80.0);
        egui::ScrollArea::vertical().max_height(h).min_scrolled_height(h).auto_shrink([false, true]).show(ui, |ui| add(ui)).inner
    });
    if shut != Shut::Never && m.is_top_modal && !m.any_popup_open {
        close |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        close |= shut == Shut::Outside && m.backdrop_response.clicked();
    }
    (Some(m.inner), close)
}

// ---------------------------------------------------------------- 头像

/// 头像上要画的额外信息（第 98-75 / 98-76 项）
#[derive(Default, Clone, Copy)]
pub struct Face<'a> {
    /// 自定义头像（没有就画字）
    pub tex: Option<&'a egui::TextureHandle>,
    /// 在线状态：None = 对方是旧版本 / 不知道，不画
    pub status: Option<u8>,
    /// 用 8 种底色里的第几种（同一个频道里尽量不重复，见 voc_core::avatar）；None = 按名字算
    pub hue: Option<u8>,
}

pub use voc_core::avatar::{avatar_letter, name_hue, server_letter};

pub fn ava_radius(size: f32) -> CornerRadius {
    let r = match shape().ava {
        Ava::Circle => size / 2.0,
        Ava::Soft(k) => size * k,
        Ava::Px(px) => px.min(size / 4.0),
    };
    CornerRadius::same(r.round().min(255.0) as u8)
}

/// 画一个头像。inv = 反色（黑白主题里正在说话的人）
pub fn paint_avatar(p: &Painter, rect: Rect, name: &str, face: &Face, inv: bool) {
    let size = rect.width();
    let r = ava_radius(size);
    if let Some(tex) = face.tex {
        let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        p.add(egui::epaint::RectShape::filled(rect, r, Color32::WHITE).with_texture(tex.id(), uv));
        return;
    }
    let pal = super::p();
    let (bg, ink) = if inv { (pal.accent, pal.on) } else { (pal.ava[face.hue.unwrap_or_else(|| name_hue(name)) as usize % 8], pal.ava_ink) };
    p.rect_filled(rect, r, bg);
    p.text(rect.center(), Align2::CENTER_CENTER, avatar_letter(name), bold((size * if size < 28.0 { 0.52 } else { 0.42 }).round()), ink);
}

/// 沿着头像外形描一圈（正在说话）。gap = 和头像隔多远
pub fn paint_ring(p: &Painter, rect: Rect, gap: f32, w: f32, col: Color32) {
    let out = rect.expand(gap + w);
    let r = ava_radius(rect.width());
    let r = CornerRadius::same((r.nw as f32 + gap + w).round().min(255.0) as u8);
    p.rect_stroke(out, r, Stroke::new(w, col), StrokeKind::Inside);
}

/// 状态角标（第 110-C-4 项）：离开 = 月亮，勿扰 = 横杠，在线不画。edge = 头像所在的底色（描一圈，和头像分开）
pub fn paint_badge(p: &Painter, ava: Rect, status: Option<u8>, edge: Color32) {
    let Some(st) = status.filter(|s| *s != voc_proto::e2e::STATUS_ONLINE) else { return };
    let size = ava.width();
    let d = (size * 0.24).clamp(11.0, 22.0);
    let off = if size < 34.0 { 1.5 } else { d * 0.02 };
    let c = ava.right_bottom() - Vec2::splat(d / 2.0 - off - if size < 34.0 { 2.0 } else { 0.0 });
    paint_status_mark(p, c, d, st, edge);
}

/// 状态图形本身：直径 d（不含描边）
pub fn paint_status_mark(p: &Painter, c: Pos2, d: f32, status: u8, edge: Color32) {
    let border = (d * 0.16).clamp(1.5, 3.0);
    let col = status_color(status);
    p.circle_filled(c, d / 2.0 + border, edge);
    p.circle_filled(c, d / 2.0, col);
    match status {
        voc_proto::e2e::STATUS_AWAY => {
            // 月牙：一个圆挖掉偏右上的一个圆
            p.circle_filled(c + Vec2::new(-d * 0.03, d * 0.03), d * 0.33, edge);
            p.circle_filled(c + Vec2::new(d * 0.13, -d * 0.13), d * 0.27, col);
        }
        voc_proto::e2e::STATUS_DND => {
            let bar = Rect::from_center_size(c, Vec2::new(d * 0.58, d * 0.19));
            p.rect_filled(bar, CornerRadius::same((d * 0.1).round() as u8), edge);
        }
        _ => {}
    }
}

/// 状态颜色：在线绿、离开黄、勿扰红
pub fn status_color(s: u8) -> Color32 {
    match s {
        voc_proto::e2e::STATUS_AWAY => WARN(),
        voc_proto::e2e::STATUS_DND => BAD(),
        _ => GREEN(),
    }
}

/// 占一块地方画头像（带角标；说话时外面一圈）。edge = 所在的底色
pub fn avatar(ui: &mut Ui, name: &str, size: f32, speaking: bool, face: &Face, edge: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    paint_avatar(p, rect, name, face, false);
    if speaking {
        paint_ring(p, rect, 2.0, 2.5, SPEAK());
    }
    paint_badge(p, rect, face.status, edge);
    resp
}

// ---------------------------------------------------------------- 说话、信号

/// 说话时跳动的六根小竖线，左中对齐在 at，高 14
pub fn paint_bars(p: &Painter, at: Pos2, col: Color32, moving: bool) -> f32 {
    const H: [f32; 6] = [5.0, 10.0, 14.0, 8.0, 12.0, 6.0];
    let t = p.ctx().input(|i| i.time);
    for (i, h) in H.iter().enumerate() {
        let k = if moving { 0.62 + 0.38 * ((t * 6.5 + i as f64 * 1.9).sin() as f32) } else { 1.0 };
        let h = (h * k).max(3.0);
        let r = Rect::from_center_size(egui::pos2(at.x + 1.25 + i as f32 * 4.5, at.y), Vec2::new(2.5, h));
        p.rect_filled(r, CornerRadius::same(1), col);
    }
    if moving {
        p.ctx().request_repaint_after(Duration::from_millis(80));
    }
    25.0
}
pub const BARS_W: f32 = 25.0;

/// 三格信号，右中对齐在 at。level 1～3
pub fn paint_sig(p: &Painter, right: Pos2, level: u8, col: Color32) {
    for i in 0..3u8 {
        let h = [4.0, 7.0, 11.0][i as usize];
        let x = right.x - 13.0 + i as f32 * 5.0;
        let r = Rect::from_min_max(egui::pos2(x, right.y + 5.5 - h), egui::pos2(x + 3.0, right.y + 5.5));
        p.rect_filled(r, CornerRadius::same(1), if i < level { col } else { col.gamma_multiply(0.3) });
    }
}
pub const SIG_W: f32 = 13.0;

/// 录音棚主题：一排电平灯
pub fn paint_vu(p: &Painter, rect: Rect, on: bool) {
    let n = 12;
    let gap = 3.0;
    let w = (rect.width() - gap * (n - 1) as f32) / n as f32;
    let t = p.ctx().input(|i| i.time);
    let lit = if on { (6.5 + 3.5 * ((t * 7.3).sin() * (t * 2.1).cos()) as f32).round() as i32 } else { 0 };
    for i in 0..n {
        let r = Rect::from_min_size(egui::pos2(rect.left() + i as f32 * (w + gap), rect.top()), Vec2::new(w, rect.height()));
        let c = if i < lit { if i >= 10 { BAD() } else { SPEAK() } } else { BORDER() };
        p.rect_filled(r, CornerRadius::same(1), c);
    }
    if on {
        p.ctx().request_repaint_after(Duration::from_millis(80));
    }
}

/// 未读数（红底白字的小圆角块），中心在 c。返回宽度
pub fn paint_count(p: &Painter, c: Pos2, n: u32) -> f32 {
    let txt = if n > 99 { "99+".to_string() } else { n.to_string() };
    let g = p.layout_no_wrap(txt, bold(12.0), Color32::WHITE);
    let r = Rect::from_center_size(c, Vec2::new((g.size().x + 10.0).max(18.0), 18.0));
    p.rect_filled(r, CornerRadius::same(9), BAD_FILL());
    p.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
    r.width()
}

// ---------------------------------------------------------------- 控件

/// 开关
pub fn switch(ui: &mut Ui, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(42.0, 24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    let p = ui.painter();
    let r = CornerRadius::same(12);
    let off_edge = TEXT_FAINT();
    p.rect_filled(rect, r, mix(RAISED(), ACCENT(), t));
    p.rect_stroke(rect, r, Stroke::new(1.5, mix(off_edge, ACCENT(), t)), StrokeKind::Inside);
    let x = egui::lerp((rect.left() + 11.5)..=(rect.right() - 11.5), t);
    p.circle_filled(egui::pos2(x, rect.center().y), 7.5, mix(off_edge, ON(), t));
    focus_ring(ui, &resp, rect, r);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, ""));
    resp
}

/// 用键盘选到这个控件时的外框
pub fn focus_ring(ui: &Ui, resp: &Response, rect: Rect, r: CornerRadius) {
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.expand(3.0), CornerRadius::same(r.nw.saturating_add(3)), Stroke::new(2.0, ACCENT_TEXT()), StrokeKind::Inside);
    }
}

/// 滑槽 + 实心圆钮（0～1）：点、拖都行，选中后左右键微调。white = 画在深色画面上（看共享的工具条）
fn rail(ui: &mut Ui, rect: Rect, id: egui::Id, t: &mut f32, enabled: bool, white: bool) -> Response {
    let mut resp = ui.interact(rect, id, if enabled { Sense::click_and_drag() } else { Sense::hover() });
    let r = if white { 7.0 } else { 8.0 };
    let (x0, x1) = (rect.left() + r, rect.right() - r);
    let mut to = *t;
    if enabled {
        if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on() || resp.clicked()) {
            to = ((p.x - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0);
        }
        if resp.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
            let d = ui.input(|i| i.num_presses(egui::Key::ArrowRight) as f32 - i.num_presses(egui::Key::ArrowLeft) as f32);
            to = (to + d * 0.02).clamp(0.0, 1.0);
        }
    }
    if (to - *t).abs() > 1e-5 {
        *t = to;
        resp.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let (acc, back) = if white { (Color32::WHITE, Color32::from_white_alpha(70)) } else { (ACCENT(), RAISED()) };
        let acc = if enabled { acc } else { mix(back, acc, 0.35) };
        let c = egui::pos2(x0 + (x1 - x0) * t.clamp(0.0, 1.0), rect.center().y);
        let line = |a: f32, b: f32| Rect::from_min_max(egui::pos2(a, c.y - 3.0), egui::pos2(b, c.y + 3.0));
        let p = ui.painter();
        p.rect_filled(line(rect.left(), rect.right()), CornerRadius::same(3), back);
        p.rect_filled(line(rect.left(), c.x), CornerRadius::same(3), acc);
        let grow = if enabled && (resp.hovered() || resp.dragged()) { 1.0 } else { 0.0 };
        p.circle_filled(c, r + grow, acc);
        focus_ring(ui, &resp, rect.expand2(Vec2::new(3.0, 0.0)), r_ctl());
    }
    resp.on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default })
}

/// 滑条右边的数字框：正好占满 rect
fn put_num(ui: &mut Ui, rect: Rect, enabled: bool, d: egui::DragValue<'_>) -> Response {
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    c.spacing_mut().interact_size = rect.size();
    c.spacing_mut().button_padding.x = 4.0;
    c.add_enabled(enabled, d)
}

/// 滑条右边数字框的宽度（含间隔）
pub const NUM_W: f32 = 58.0;

/// 滑条：滑槽 + 右边一个能直接输入的数字。width 是滑槽的宽度，整块再加 NUM_W
pub fn slider<N: egui::emath::Numeric>(ui: &mut Ui, v: &mut N, range: std::ops::RangeInclusive<N>, step: f64, suffix: &str, width: f32) -> Response {
    let num_w = NUM_W + if suffix.len() > 1 { 14.0 } else { 0.0 };
    let (r, _) = ui.allocate_exact_size(Vec2::new(width + num_w, 30.0), Sense::hover());
    let (a, b) = (range.start().to_f64(), range.end().to_f64());
    let mut t = ((v.to_f64() - a) / (b - a)) as f32;
    let id = ui.next_auto_id().with("rail");
    let mut resp = rail(ui, Rect::from_min_size(r.min, Vec2::new(width, 30.0)), id, &mut t, true, false);
    if resp.changed() {
        *v = N::from_f64((((a + t as f64 * (b - a)) / step).round() * step).clamp(a, b));
    }
    let d = put_num(ui, Rect::from_min_max(egui::pos2(r.right() - num_w + 8.0, r.top()), r.max), true, egui::DragValue::new(v).range(range).speed(step.max(0.5)).max_decimals(0).suffix(suffix));
    if d.changed() {
        resp.mark_changed();
    }
    resp
}

/// 音量滑条（0～200%，gain 是倍数）：按人耳感觉走，靠近 100% 时吸住；数字也能直接输入。
/// white = 看共享的工具条上用：全白，不带数字
pub fn volume(ui: &mut Ui, gain: &mut f32, width: f32, enabled: bool, white: bool) -> Response {
    let num_w = if white { 0.0 } else { NUM_W };
    let (r, _) = ui.allocate_exact_size(Vec2::new(width + num_w, 30.0), Sense::hover());
    let mut t = gain_to_pos(*gain);
    let id = ui.next_auto_id().with("vol");
    let mut resp = rail(ui, Rect::from_min_size(r.min, Vec2::new(width, 30.0)), id, &mut t, enabled, white);
    if resp.changed() {
        let g = pos_to_gain(t);
        *gain = if (g - 1.0).abs() < 0.04 { 1.0 } else { (g * 100.0).round() / 100.0 };
    }
    if !white {
        let mut pct = (*gain * 100.0).round();
        let rect = Rect::from_min_max(egui::pos2(r.right() - num_w + 8.0, r.top()), r.max);
        let d = put_num(ui, rect, enabled, egui::DragValue::new(&mut pct).range(0.0..=200.0).max_decimals(0).suffix("%"));
        if d.changed() {
            *gain = pct / 100.0;
            resp.mark_changed();
        }
    }
    let db = if *gain > 0.0 { 20.0 * gain.log10() } else { f32::NEG_INFINITY };
    resp.on_hover_text(if db.is_finite() { tr!("{0}%（{1} dB）", "0" => format!("{:.0}", *gain * 100.0), "1" => format!("{:+.1}", db)) } else { tr("0%（静音）").into() })
}

/// 字在正中的按钮（egui 在竖排里会把字靠左）
fn mid_button(text: RichText, width: f32) -> egui::Button<'static> {
    egui::Button::new((egui::Atom::grow(), text, egui::Atom::grow())).gap(0.0).corner_radius(r_btn()).min_size(Vec2::new(width, 36.0))
}

/// 主按钮（强调色）
pub fn primary_button(ui: &mut Ui, text: &str, width: f32, enabled: bool) -> Response {
    let btn = mid_button(RichText::new(text).b().color(if enabled { ON() } else { TEXT_FAINT() }), width).fill(if enabled { ACCENT() } else { RAISED() });
    ui.add_enabled(enabled, btn)
}
/// 普通按钮
pub fn soft_button(ui: &mut Ui, text: &str, width: f32) -> Response {
    ui.add(mid_button(RichText::new(text), width).fill(RAISED()))
}
/// 红色按钮（停止共享、删除）
pub fn danger_button(ui: &mut Ui, text: &str, width: f32) -> Response {
    ui.add(mid_button(RichText::new(text).b().color(Color32::WHITE), width).fill(BAD_FILL()))
}
/// 只有字的按钮（强调色的字）
pub fn link_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Button::new(RichText::new(text).b().color(ACCENT_TEXT())).fill(Color32::TRANSPARENT).stroke(Stroke::NONE).frame(false)).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 方形图标按钮：平时没有底，鼠标放上去才有
pub fn icon_button(ui: &mut Ui, icon: crate::icons::Icon, tooltip: &str, tone: Tone) -> Response {
    icon_button_sized(ui, icon, tooltip, tone, 34.0, 18.0)
}
pub fn icon_button_sized(ui: &mut Ui, icon: crate::icons::Icon, tooltip: &str, tone: Tone, size: f32, glyph: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hover = resp.hovered();
    let (bg, fg) = match (tone, hover) {
        (Tone::On, _) => (ACCENT_SOFT(), ACCENT_TEXT()),
        (Tone::Normal, true) => (RAISED(), TEXT()),
        (Tone::Normal, false) => (Color32::TRANSPARENT, TEXT_DIM()),
    };
    let p = ui.painter();
    p.rect_filled(rect, r_ctl(), bg);
    crate::icons::paint(p, Rect::from_center_size(rect.center(), Vec2::splat(glyph)), icon, fg);
    focus_ring(ui, &resp, rect, r_ctl());
    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

/// 分段选择（一排按钮，选中的那段亮起来）
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    let sel = options.iter().position(|(v, _)| *v == *value);
    let labels: Vec<&str> = options.iter().map(|(_, l)| *l).collect();
    if let Some(i) = seg_row(ui, &labels, sel, 14.0) {
        if Some(i) != sel {
            *value = options[i].0;
            changed = true;
        }
    }
    changed
}

/// 分段按钮的画法：返回点了第几段
pub fn seg_row(ui: &mut Ui, labels: &[&str], sel: Option<usize>, pad: f32) -> Option<usize> {
    let widths: Vec<f32> = labels.iter().map(|l| ui.painter().layout_no_wrap(l.to_string(), bold(BODY), Color32::PLACEHOLDER).size().x + pad * 2.0).collect();
    let total = widths.iter().sum::<f32>() + 6.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total, 36.0), Sense::hover());
    let r = r_ctl();
    ui.painter().rect_filled(rect, CornerRadius::same(r.nw + 2), RAISED());
    let mut x = rect.left() + 3.0;
    let mut hit = None;
    for (i, l) in labels.iter().enumerate() {
        let seg = Rect::from_min_size(egui::pos2(x, rect.top() + 3.0), Vec2::new(widths[i], 30.0));
        let resp = ui.interact(seg, ui.scope_id().with(("seg", rect.min.x as i32, rect.min.y as i32, i)), Sense::click());
        let on = sel == Some(i);
        let p = ui.painter();
        if on {
            p.rect_filled(seg, r, SEG_ON());
        }
        let fg = if on || resp.hovered() { TEXT() } else { TEXT_DIM() };
        p.text(seg.center(), Align2::CENTER_CENTER, *l, if on { bold(BODY) } else { regular(BODY) }, fg);
        focus_ring(ui, &resp, seg, r);
        if resp.clicked() {
            hit = Some(i);
        }
        x += widths[i];
    }
    hit
}

// ---------------------------------------------------------------- 设置页

/// 设置页的一组：一张卡片，里面一行一行
pub fn group<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let r = card_frame(Margin::symmetric(20, 4)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.scope(add).inner
    });
    ui.add_space(14.0);
    r.inner
}

/// 设置页里的一行：左边名字和说明，右边控件（从右往左排）。放不下时控件换到下一行
pub fn row<R>(ui: &mut Ui, label: &str, desc: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    row_ex(ui, label, desc, 300.0, add)
}
/// ctl_w = 右边控件大约多宽（左边的字让出这么多）
pub fn row_ex<R>(ui: &mut Ui, label: &str, desc: &str, ctl_w: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    row_line(ui);
    let w = ui.available_width();
    let narrow = w < ctl_w + 150.0;
    let text_w = if narrow { w } else { w - ctl_w - 18.0 };
    let label_g = ui.painter().layout(label.to_string(), regular(BODY), TEXT(), text_w);
    let desc_g = (!desc.is_empty()).then(|| ui.painter().layout(desc.to_string(), regular(SMALL), TEXT_DIM(), text_w));
    let text_h = label_g.size().y + desc_g.as_ref().map_or(0.0, |g| g.size().y + 2.0);
    if narrow {
        ui.vertical(|ui| {
            ui.add_space(12.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, text_h), Sense::hover());
            draw_at(ui, rect, &label_g, desc_g.as_ref(), text_h);
            ui.add_space(2.0);
            let r = ui.horizontal_wrapped(|ui| add(ui)).inner;
            ui.add_space(12.0);
            r
        })
        .inner
    } else {
        let h = (text_h + 20.0).max(54.0);
        ui.allocate_ui_with_layout(Vec2::new(w, h), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.set_min_height(h);
            ui.set_min_width(w);
            let rect = ui.max_rect();
            draw_at(ui, rect, &label_g, desc_g.as_ref(), text_h);
            ui.spacing_mut().item_spacing.x = 10.0;
            add(ui)
        })
        .inner
    }
}
fn draw_at(ui: &Ui, rect: Rect, label: &std::sync::Arc<egui::Galley>, desc: Option<&std::sync::Arc<egui::Galley>>, text_h: f32) {
    let p = ui.painter();
    let top = rect.center().y - text_h / 2.0;
    p.galley(egui::pos2(rect.left(), top), label.clone(), TEXT());
    if let Some(g) = desc {
        p.galley(egui::pos2(rect.left(), top + label.size().y + 2.0), g.clone(), TEXT_DIM());
    }
}
/// 组里两行之间的分隔线（第一行上面不画）
pub fn row_line(ui: &mut Ui) {
    let top = ui.max_rect().top();
    let y = ui.cursor().top();
    if y > top + 1.0 {
        let x = ui.max_rect().x_range();
        ui.painter().hline(x, y, Stroke::new(1.0, BORDER()));
    }
}
/// 开关的一行。整行都能点
pub fn row_switch(ui: &mut Ui, label: &str, desc: &str, on: &mut bool) -> Response {
    row_ex(ui, label, desc, 60.0, |ui| switch(ui, on))
}
/// 组里的一段自由内容（列表、说明）
pub fn row_free<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    row_line(ui);
    ui.add_space(12.0);
    let r = ui.vertical(add).inner;
    ui.add_space(12.0);
    r
}
/// 组上面的小标题
pub fn group_title(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        ui.label(RichText::new(text).b().size(BODY).color(TEXT_DIM()));
    });
    ui.add_space(2.0);
}
/// 「高级」：点一下展开。返回现在是不是展开的
pub fn advanced(ui: &mut Ui, open: &mut bool, hint: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.0), Sense::click());
    let p = ui.painter();
    paint_card(p, rect, if resp.hovered() { mix(PANEL(), RAISED(), 0.5) } else { PANEL() });
    let g = p.layout_no_wrap(tr("高级").to_string(), bold(BODY), TEXT());
    let x = rect.left() + 20.0;
    let gw = g.size().x;
    p.galley(egui::pos2(x, rect.center().y - g.size().y / 2.0), g, TEXT());
    let room = rect.width() - gw - 90.0;
    if room > 60.0 {
        let mut job = egui::text::LayoutJob::simple_singleline(hint.to_string(), regular(SMALL), TEXT_DIM());
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let g = p.layout_job(job);
        p.galley(egui::pos2(x + gw + 14.0, rect.center().y - g.size().y / 2.0), g, TEXT_DIM());
    }
    crate::icons::paint(p, Rect::from_center_size(egui::pos2(rect.right() - 26.0, rect.center().y), Vec2::splat(16.0)), if *open { crate::icons::Icon::ChevronUp } else { crate::icons::Icon::ChevronDown }, TEXT_FAINT());
    focus_ring(ui, &resp, rect, r_card());
    if resp.clicked() {
        *open = !*open;
    }
    ui.add_space(12.0);
    *open
}

/// 一行里放不下就截断加省略号
pub fn truncated(p: &Painter, text: &str, font: FontId, col: Color32, w: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(w.max(0.0));
    p.layout_job(job)
}
