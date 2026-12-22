//! 设置页（第 110-C-10、110-D-33 条）：整页显示，左边按用途分组，内容放在中间；
//! 常用的在上面，少用的收进「高级」。底部的闭麦、离开一直都在。

use super::*;
use crate::icons::Icon;
use crate::theme::{self as th, BoldText, Tone};
use eframe::egui::{pos2, vec2, Align, Align2, CornerRadius, Layout, Margin, Rect, RichText, Sense, Stroke, UiBuilder, Vec2};
use voc_i18n::{tn, tr};

pub(crate) const AUDIO: u8 = 0;
pub(crate) const DENOISE: u8 = 1;
pub(crate) const NET: u8 = 2;
pub(crate) const CRYPTO: u8 = 3;
pub(crate) const VIDEO: u8 = 4;
pub(crate) const ABOUT: u8 = 5;
pub(crate) const KEYS: u8 = 6;
pub(crate) const LOOK: u8 = 7;
pub(crate) const PROFILE: u8 = 8;

type Page = (u8, Icon, &'static str);
/// 左边的导航：三组
const NAV: [(&str, [Page; 3]); 3] = [
    (tn!("声音"), [(AUDIO, Icon::Mic, tn!("音频")), (DENOISE, Icon::Noise, tn!("降噪")), (KEYS, Icon::Keyboard, tn!("按键"))]),
    (tn!("画面和网络"), [(VIDEO, Icon::Screen, tn!("视频")), (NET, Icon::Wifi, tn!("网络")), (CRYPTO, Icon::Shield, tn!("加密"))]),
    ("VOC", [(PROFILE, Icon::User, tn!("个人资料")), (LOOK, Icon::Palette, tn!("外观")), (ABOUT, Icon::Info, tn!("关于"))]),
];

/// 内容最宽多少
const CONTENT_W: f32 = 860.0;

/// 这一帧里改了什么，画完再做
#[derive(Default)]
struct Later {
    restart_audio: bool,
    apply_denoise: bool,
}

/// 单选的一行：左边圆圈，名字 + 说明，整行都能点
fn choice_row(ui: &mut egui::Ui, on: bool, label: &str, desc: &str) -> egui::Response {
    th::row_line(ui);
    let w = ui.available_width();
    let p = ui.painter();
    let tw = w - 34.0;
    let g = p.layout(label.to_string(), if on { th::bold(th::BODY) } else { th::regular(th::BODY) }, th::TEXT(), tw);
    let d = (!desc.is_empty()).then(|| p.layout(desc.to_string(), th::regular(th::SMALL), th::TEXT_DIM(), tw));
    let th_ = g.size().y + d.as_ref().map_or(0.0, |d| d.size().y + 2.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, th_ + 22.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r.expand2(vec2(10.0, -2.0)), th::r_ctl(), th::HOVER());
    }
    let c = pos2(r.left() + 9.0, r.top() + 11.0 + g.size().y / 2.0);
    if on {
        p.circle_filled(c, 9.0, th::ACCENT());
        p.circle_filled(c, 3.5, th::ON());
    } else {
        p.circle_stroke(c, 8.0, Stroke::new(1.5, th::TEXT_FAINT()));
    }
    let y = r.top() + 11.0;
    let gh = g.size().y;
    p.galley(pos2(r.left() + 32.0, y), g, th::TEXT());
    if let Some(d) = d {
        p.galley(pos2(r.left() + 32.0, y + gh + 2.0), d, th::TEXT_DIM());
    }
    th::focus_ring(ui, &resp, r.expand2(vec2(8.0, 0.0)), th::r_ctl());
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 外观页的卡片：上面画一个小样，下面是名字和一句说明
fn option_card(ui: &mut egui::Ui, on: bool, label: &str, blurb: &str, size: Vec2, preview: impl FnOnce(&egui::Painter, Rect)) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    p.rect_filled(r, th::r_btn(), if resp.hovered() && !on { th::HOVER() } else { th::RAISED() });
    let text_h = if blurb.is_empty() { 32.0 } else { 50.0 };
    preview(p, Rect::from_min_max(r.min + vec2(6.0, 6.0), pos2(r.right() - 6.0, r.bottom() - text_h)));
    let y = r.bottom() - text_h + 6.0;
    let g = th::truncated(p, label, if on { th::bold(th::BODY) } else { th::regular(th::BODY) }, th::TEXT(), size.x - 20.0);
    let gh = g.size().y;
    p.galley(pos2(r.left() + 10.0, y), g, th::TEXT());
    if !blurb.is_empty() {
        let g = th::truncated(p, blurb, th::regular(th::SMALL), th::TEXT_DIM(), size.x - 20.0);
        p.galley(pos2(r.left() + 10.0, y + gh), g, th::TEXT_DIM());
    }
    if on {
        p.rect_stroke(r, th::r_btn(), Stroke::new(2.5, th::ACCENT()), egui::StrokeKind::Inside);
    } else {
        th::focus_ring(ui, &resp, r, th::r_btn());
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 主题小样：左栏、一张在说话的卡片、一张普通的、一个按钮
fn theme_preview(p: &egui::Painter, r: Rect, t: &th::Theme, light: bool) {
    let c = if light { t.light } else { t.dark };
    let sh = &t.shape;
    let round = CornerRadius::same(6);
    p.rect_filled(r, round, if sh.float { c.page } else { c.bg });
    let g = if sh.float { 4.0 } else { 0.0 };
    let side = Rect::from_min_max(r.min + vec2(g, g), pos2(r.left() + r.width() * 0.3, r.bottom() - g));
    p.rect_filled(side, if sh.float { round } else { CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 } }, c.side);
    for i in 0..3 {
        let l = Rect::from_min_size(side.min + vec2(6.0, 9.0 + i as f32 * 12.0), vec2(side.width() * [0.62, 0.74, 0.5][i], 5.0));
        if i == 1 {
            p.rect_filled(l.expand2(vec2(3.0, 3.0)), CornerRadius::same(3), c.side_sel);
        }
        p.rect_filled(l, CornerRadius::same(2), if i == 1 { c.side_sel_text } else { c.side_dim });
    }
    if !sh.float {
        p.vline(side.right(), r.y_range(), Stroke::new(1.0, c.side_line));
    }
    // 两张卡片
    let area = Rect::from_min_max(pos2(side.right() + 7.0, r.top() + 7.0), r.max - vec2(7.0, 7.0));
    let w = (area.width() - 6.0) / 2.0;
    let rc = CornerRadius::same((sh.r_card / 2).max(2));
    for i in 0..2 {
        let k = Rect::from_min_size(area.min + vec2(i as f32 * (w + 6.0), 0.0), vec2(w, area.height() - 15.0));
        let speaking = i == 0;
        let fill = match (speaking, sh.speak) {
            (true, th::Speak::Invert) => c.text,
            (true, th::Speak::Flood) => c.accent,
            (true, th::Speak::Plate) => c.plate,
            (true, _) => c.panel,
            (false, _) => c.panel,
        };
        p.rect_filled(k, rc, fill);
        if speaking && !matches!(sh.speak, th::Speak::Invert | th::Speak::Flood | th::Speak::Plate) {
            p.rect_stroke(k, rc, Stroke::new(2.0, c.speak), egui::StrokeKind::Inside);
        } else if !speaking || matches!(sh.card, th::Card::Outline) {
            p.rect_stroke(k, rc, Stroke::new(1.0, c.line), egui::StrokeKind::Inside);
        }
        let d = (k.height() * 0.5).min(k.width() * 0.5);
        let ar = Rect::from_center_size(k.center(), Vec2::splat(d));
        let rad = match sh.ava {
            th::Ava::Circle => (d / 2.0) as u8,
            th::Ava::Soft(f) => (d * f) as u8,
            th::Ava::Px(v) => v as u8,
        };
        p.rect_filled(ar, CornerRadius::same(rad), c.ava[i * 2]);
    }
    let b = Rect::from_min_size(pos2(area.left(), area.bottom() - 9.0), vec2(area.width() * 0.4, 9.0));
    p.rect_filled(b, CornerRadius::same((sh.r_btn / 2).clamp(2, 4)), c.accent);
}

/// 图标配色的色块按钮：圆形色块 + 名字
fn swatch_chip(ui: &mut egui::Ui, pal: crate::icons::Pal, label: &str, on: bool) -> egui::Response {
    let g = ui.painter().layout_no_wrap(label.to_string(), if on { th::bold(th::BODY) } else { th::regular(th::BODY) }, th::TEXT());
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 46.0, 34.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, th::r_ctl(), if on { th::SEG_ON() } else if resp.hovered() { th::HOVER() } else { th::RAISED() });
    if on {
        p.rect_stroke(rect, th::r_ctl(), Stroke::new(2.0, th::ACCENT()), egui::StrokeKind::Inside);
    }
    let c = pos2(rect.left() + 18.0, rect.center().y);
    let r = 9.0;
    if pal == crate::icons::Pal::Multi {
        // 多彩：几种颜色分成扇形
        let hues = crate::icons::multi_hues();
        let n = hues.len();
        for (k, h) in hues.iter().enumerate() {
            let a0 = k as f32 / n as f32 * std::f32::consts::TAU;
            let a1 = (k + 1) as f32 / n as f32 * std::f32::consts::TAU;
            let mut pts = vec![c];
            for t in 0..=6 {
                let a = a0 + (a1 - a0) * t as f32 / 6.0;
                pts.push(c + vec2(a.cos(), a.sin()) * r);
            }
            p.add(egui::Shape::convex_polygon(pts, *h, Stroke::NONE));
        }
    } else {
        let (a, b) = crate::icons::pal_swatch(pal);
        if a == b {
            p.circle_filled(c, r, a);
        } else {
            // 渐变色块：一圈顶点按「左上 → 右下」取色，三角扇画，没有接缝
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(c, th::mix(a, b, 0.5));
            let n = 32u32;
            for k in 0..=n {
                let ang = k as f32 / n as f32 * std::f32::consts::TAU;
                let d = vec2(ang.cos(), ang.sin());
                mesh.colored_vertex(c + d * r, th::mix(a, b, (0.5 + (d.x + d.y) * 0.3536).clamp(0.0, 1.0)));
                if k > 0 {
                    mesh.add_triangle(0, k, k + 1);
                }
            }
            p.add(egui::Shape::mesh(mesh));
        }
    }
    p.circle_stroke(c, r, Stroke::new(1.0, th::BORDER()));
    p.galley(pos2(rect.left() + 35.0, rect.center().y - g.size().y / 2.0), g, th::TEXT());
    th::focus_ring(ui, &resp, rect, th::r_ctl());
    resp
}

/// 右边只是一段字的一行
fn value_row(ui: &mut egui::Ui, label: &str, desc: &str, value: impl Into<String>) {
    let v: String = value.into();
    let w = (ui.painter().layout_no_wrap(v.clone(), th::regular(th::BODY), th::TEXT()).size().x + 8.0).min(ui.available_width() * 0.6);
    th::row_ex(ui, label, desc, w, |ui| ui.add(egui::Label::new(RichText::new(v).color(th::TEXT_DIM())).wrap()));
}

/// 设置页里的滑条：右边写数值，也能直接输入
fn slider_row<N: egui::emath::Numeric>(ui: &mut egui::Ui, label: &str, desc: &str, v: &mut N, range: std::ops::RangeInclusive<N>, step: f64, suffix: &str) -> egui::Response {
    th::row_ex(ui, label, desc, 242.0, |ui| th::slider(ui, v, range, step, suffix, 170.0))
}

impl App {
    pub(crate) fn ui_settings_page(&mut self, ui: &mut egui::Ui) {
        if self.input_devices.is_empty() && self.output_devices.is_empty() {
            if self.demo.active {
                // 截图用：不写真实的设备名
                self.input_devices = vec!["麦克风 (USB Audio)".into()];
                self.output_devices = vec!["扬声器 (USB Audio)".into(), "耳机 (Bluetooth)".into()];
            } else {
                self.refresh_devices();
            }
        }
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        let float = th::shape().float;
        let w = full.width();
        let mut close = false;
        let mut later = Later::default();
        let title = NAV.iter().flat_map(|g| g.1).find(|n| n.0 == self.settings_tab).map(|n| tr(n.2)).unwrap_or("");
        let content = if w < 640.0 {
            // ---------------- 很窄：上面一行，换页用菜单
            let head = Rect::from_min_size(full.min + vec2(10.0, 0.0), vec2(w - 20.0, 54.0));
            let mut h = ui.new_child(UiBuilder::new().max_rect(head).id_salt("set_head").layout(Layout::left_to_right(Align::Center)));
            close |= th::icon_button(&mut h, Icon::Back, tr("返回"), Tone::Normal).clicked();
            h.label(RichText::new(title).b().size(th::H2));
            h.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let r = th::soft_button(ui, tr("换一类"), 0.0);
                egui::Popup::menu(&r).show(|ui| {
                    for (g, pages) in NAV {
                        th::section(ui, tr(g));
                        for (id, icon, label) in pages {
                            if crate::icons::item(ui, icon, tr(label)).clicked() {
                                self.settings_tab = id;
                            }
                        }
                    }
                });
            });
            Rect::from_min_max(pos2(full.left() + 14.0, head.bottom()), full.max - vec2(14.0, 0.0))
        } else {
            // ---------------- 左边的导航靠着内容，内容放在中间
            let nav_w = if w < 900.0 { 148.0 } else { 196.0 };
            let col = if w < 900.0 { 172.0 } else { ((w - CONTENT_W) / 2.0).max(nav_w + 24.0) };
            let left = Rect::from_min_max(full.min, pos2(full.left() + col, full.bottom()));
            let r = if float { let c = th::r_card().nw; CornerRadius { nw: c, sw: c, ne: 0, se: 0 } } else { CornerRadius::ZERO };
            ui.painter().rect_filled(left, r, th::SIDE());
            if !float {
                ui.painter().vline(left.right() - 0.5, left.y_range(), Stroke::new(1.0, th::SIDE_LINE()));
            }
            let nav = Rect::from_min_max(pos2(left.right() - nav_w - 12.0, left.top() + 14.0), pos2(left.right() - 12.0, left.bottom() - 8.0));
            let mut n = ui.new_child(UiBuilder::new().max_rect(nav).id_salt("set_nav"));
            n.set_clip_rect(left.intersect(ui.clip_rect()));
            n.spacing_mut().item_spacing.y = 2.0;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut n, |ui| {
                // 返回 + 「设置」
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                th::side_row_bg(ui, r, false, resp.hovered());
                crate::icons::paint(ui.painter(), Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), Vec2::splat(18.0)), Icon::Back, th::SIDE_DIM());
                ui.painter().text(pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, tr("设置"), th::bold(th::H2), th::SIDE_TEXT());
                th::focus_ring(ui, &resp, r, th::r_ctl());
                close |= resp.on_hover_text(tr("返回（Esc）")).clicked();
                for (g, pages) in NAV {
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.add_space(11.0);
                        ui.label(RichText::new(tr(g)).size(th::SMALL).color(th::SIDE_FAINT()));
                    });
                    ui.add_space(2.0);
                    for (id, icon, label) in pages {
                        if th::nav_item(ui, icon, tr(label), self.settings_tab == id).clicked() {
                            self.settings_tab = id;
                        }
                    }
                }
            });
            let pad = if w < 900.0 { 20.0 } else { 36.0 };
            Rect::from_min_max(pos2(left.right() + pad, full.top()), pos2((left.right() + CONTENT_W).min(full.right()) - pad * 0.5, full.bottom()))
        };
        // ---------------- 内容
        let tab = self.settings_tab;
        let mut c = ui.new_child(UiBuilder::new().max_rect(content).id_salt(("set_body", tab)));
        c.set_clip_rect(content.expand2(vec2(6.0, 0.0)).intersect(ui.clip_rect()));
        egui::ScrollArea::vertical().id_salt(("set_scroll", tab)).auto_shrink([false, false]).show(&mut c, |ui| {
            ui.set_max_width(content.width() - 18.0);
            if w >= 640.0 {
                ui.add_space(24.0);
                ui.label(RichText::new(title).b().size(th::H1));
                ui.add_space(8.0);
            }
            match tab {
                DENOISE => self.page_denoise(ui, &mut later),
                NET => self.page_net(ui),
                CRYPTO => self.page_crypto(ui),
                VIDEO => self.page_video(ui),
                ABOUT => self.page_about(ui),
                KEYS => self.page_keys(ui),
                LOOK => self.page_look(ui),
                PROFILE => self.ui_profile_page(ui),
                _ => self.page_audio(ui, &mut later),
            }
            ui.add_space(24.0);
        });
        if later.restart_audio {
            self.restart_audio();
        }
        if later.apply_denoise {
            self.apply_denoise();
        }
        // Esc 返回：正在录键、开着菜单、正在打字时先归它们
        let busy = self.key_edit.is_some() || self.show_violent || self.pop.is_some() || egui::Popup::is_any_open(&ctx) || ctx.memory(|m| m.focused().is_some());
        close |= !busy && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if close {
            self.show_settings = false;
        }
        self.violent_dialog(&ctx);
    }

    /// 离开设置页时要收尾的：停掉「听自己的声音」、没录完的键不算
    pub(crate) fn settings_closed(&mut self) {
        if self.settings.loopback.swap(false, Ordering::Relaxed) {
            self.mixer.lock().unwrap().retain_users(|id| id != LOOPBACK_ID);
        }
        if self.key_edit.is_some() {
            self.end_key_edit(None);
        }
    }

    /// 「高级」是不是展开着（每一页各记各的）
    fn advanced(&mut self, ui: &mut egui::Ui, tab: u8, hint: &str) -> bool {
        let mut open = self.settings_adv & (1 << tab) != 0;
        let r = th::advanced(ui, &mut open, hint);
        self.settings_adv = if open { self.settings_adv | 1 << tab } else { self.settings_adv & !(1 << tab) };
        r
    }

    // ============================================================ 音频

    /// 「说话方式」一行：音频页和按键页都有
    fn ptt_row(&mut self, ui: &mut egui::Ui) {
        use crate::hotkey as hk;
        let mut ptt = self.cfg.ptt_on;
        let desc = if self.cfg.ptt_on && self.cfg.ptt_key.is_set() {
            tr!("按住 {0} 才发声，松开就停", "0" => self.cfg.ptt_key.label())
        } else {
            tr("一说话就发出去，不说话不发").to_string()
        };
        let changed = th::row(ui, tr("说话方式"), &desc, |ui| th::segmented(ui, &mut ptt, &[(false, tr("语音激活")), (true, tr("按键说话"))]));
        if changed {
            if ptt && !self.cfg.ptt_key.is_set() {
                // 还没设说话键：先录，录好了才切过去（取消就留在语音激活）
                self.begin_key_edit(hk::PTT);
            } else {
                self.cfg.ptt_on = ptt;
                self.apply_hotkeys();
            }
        }
    }

    /// 「说句话试试」：电平、是不是在发送、听自己的声音
    fn try_mic(&mut self, ui: &mut egui::Ui) {
        let on = self.settings.transmitting.load(Ordering::Relaxed) || self.demo.active;
        let level = if self.demo.active { -24.0 } else { self.settings.input_level_db.get() };
        let auto = self.cfg.vad_auto == Some(true) && !self.cfg.ptt_on;
        let line = if auto { self.settings.vad_auto_line_db.get() } else { self.cfg.vad_threshold_db };
        th::card_frame(Margin::symmetric(20, 16)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("说句话试试")).b().size(th::H3));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (t, c) = if self.streams.is_none() && !self.demo.active {
                        (tr("麦克风没有打开"), th::RED())
                    } else if on {
                        (tr("别人能听到你"), th::GREEN())
                    } else if self.cfg.ptt_on {
                        (tr("按住说话键才会发出去"), th::TEXT_DIM())
                    } else {
                        (tr("还没听到你说话"), th::TEXT_DIM())
                    };
                    ui.label(RichText::new(t).color(c));
                });
            });
            ui.add_space(6.0);
            pops::meter(ui, level, (!self.cfg.ptt_on).then_some(if self.demo.active { -42.0 } else { line }), on, 36);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let mut lb = self.settings.loopback.load(Ordering::Relaxed);
                if th::switch(ui, &mut lb).changed() {
                    self.settings.loopback.store(lb, Ordering::Relaxed);
                    if !lb {
                        self.mixer.lock().unwrap().retain_users(|id| id != LOOPBACK_ID);
                    }
                }
                ui.label(tr("听自己的声音"));
                ui.label(RichText::new(tr("建议戴耳机")).size(th::SMALL).color(th::TEXT_FAINT()));
            });
        });
        ui.add_space(14.0);
        ui.ctx().request_repaint_after(Duration::from_millis(60));
    }

    fn page_audio(&mut self, ui: &mut egui::Ui, later: &mut Later) {
        self.try_mic(ui);
        for e in &self.audio_errors {
            th::warn_text(ui, e, th::RED());
            ui.add_space(6.0);
        }
        th::group_title(ui, tr("设备"));
        th::group(ui, |ui| {
            let cw = 280.0;
            later.restart_audio |= th::row(ui, tr("麦克风"), "", |ui| ui::device_combo_w(ui, "in", &mut self.cfg.input_device, &self.input_devices, cw));
            // 第 80 / 86 项：按人耳感觉走，最高 200%（和底部麦克风 / 耳机小窗口里的是同一个值）
            if th::row(ui, tr("麦克风音量"), "", |ui| th::volume(ui, &mut self.cfg.input_gain, 200.0, true, false)).changed() {
                self.settings.input_gain.set(self.cfg.input_gain);
            }
            later.restart_audio |= th::row(ui, tr("扬声器"), "", |ui| ui::device_combo_w(ui, "out", &mut self.cfg.output_device, &self.output_devices, cw));
            if th::row(ui, tr("输出音量（所有人）"), "", |ui| th::volume(ui, &mut self.cfg.output_volume, 200.0, true, false)).changed() {
                self.settings.output_volume.set(self.cfg.output_volume);
            }
        });
        th::group_title(ui, tr("说话"));
        th::group(ui, |ui| {
            self.ptt_row(ui);
            if !self.cfg.ptt_on {
                // 自动灵敏度（第 98-8 项）
                let mut a = self.cfg.vad_auto == Some(true);
                let desc = if a { tr("自动判断什么时候在说话。说话被截断、或者噪音被发出去时，可以换成手动") } else { tr("说话时要超过竖线，不说话时低于竖线") };
                if th::row(ui, tr("灵敏度"), desc, |ui| th::segmented(ui, &mut a, &[(true, tr("自动")), (false, tr("手动"))])) {
                    self.cfg.vad_auto = Some(a);
                    self.settings.vad_auto.store(a, Ordering::Relaxed);
                }
                if !a && slider_row(ui, tr("灵敏度阈值"), tr("背景噪音大就调高"), &mut self.cfg.vad_threshold_db, -80.0..=-10.0, 1.0, " dB").changed() {
                    self.settings.vad_threshold_db.set(self.cfg.vad_threshold_db);
                }
            }
            if th::row_switch(ui, tr("回声消除"), tr("不戴耳机、用扬声器外放时打开：别人就不会听到自己的回声"), &mut self.cfg.aec).changed() {
                self.settings.aec.store(self.cfg.aec, Ordering::Relaxed);
            }
        });
        th::group_title(ui, tr("提醒"));
        th::group(ui, |ui| {
            th::row_switch(ui, tr("提示音"), tr("有人进出频道、按快捷键时响一声"), &mut self.cfg.sfx);
            if self.cfg.sfx {
                let mut v = self.cfg.sfx_volume * 100.0;
                th::row_ex(ui, tr("提示音音量"), "", 300.0, |ui| {
                    if th::soft_button(ui, tr("试听"), 0.0).clicked() {
                        let mut m = self.mixer.lock().unwrap();
                        m.set_volume(SFX_ID, self.cfg.sfx_volume);
                        for f in audio::chime(Chime::Join).chunks(voc_proto::FRAME_SAMPLES) {
                            self.sfx_seq = self.sfx_seq.wrapping_add(1);
                            m.push(SFX_ID, self.sfx_seq, f);
                        }
                    }
                    if th::slider(ui, &mut v, 0.0..=100.0, 1.0, "%", 150.0).changed() {
                        self.cfg.sfx_volume = v / 100.0;
                    }
                });
            }
            th::row_switch(ui, tr("Windows 通知"), tr("被 @ 或收到私聊、而 VOC 不在前台时弹出来。绿色版只会让任务栏图标闪烁、托盘显示红点"), &mut self.cfg.notify);
        });
        if !self.advanced(ui, AUDIO, tr("音质、低延迟、立体声、指挥压低别人的声音")) {
            return;
        }
        th::group(ui, |ui| {
            // 语音音质（第 68 项）：码率越高越清楚、越费流量（每个人说话时每路都按这个发）
            let desc = if self.cfg.low_bandwidth {
                tr("现在开着「低带宽模式」：语音固定 12 kbps，这里的选择不生效")
            } else {
                tr("越高人声越清楚，流量也越大：96 kbps 说话时每分钟约 0.7 MB")
            };
            if th::row_ex(ui, tr("语音音质（kbps）"), desc, 250.0, |ui| th::segmented(ui, &mut self.cfg.voice_kbps, &[(32u32, "32"), (64, "64"), (96, "96"), (128, "128")])) {
                crate::audio::VOICE_BITRATE.store(self.cfg.voice_kbps * 1000, Ordering::Relaxed);
            }
            // 指挥（第 98-26 项）：他说话时其他人压低多少
            slider_row(ui, tr("指挥说话时其他人变小"), tr("频道里有人被设成「指挥」时，他一说话，其他人的声音自动压低这么多；0 = 不压。只影响你自己听到的"), &mut self.cfg.commander_duck_db, 0.0..=30.0, 1.0, " dB");
            // 立体声麦克风（第 98-17 项）
            if th::row_switch(ui, tr("立体声输入"), tr("唱歌、乐器、外置声卡用：左右分开按 128 kbps 发。默认不降噪、不消回声；麦克风只有一个声道时照常发单声道"), &mut self.cfg.stereo_mic).changed() {
                crate::audio::STEREO_MIC.store(self.cfg.stereo_mic, Ordering::Relaxed);
            }
            if self.cfg.stereo_mic {
                // 第 104 项：立体声时也可以分别开回声消除、降噪
                if th::row_switch(ui, tr("立体声时也消回声"), tr("用外放时打开，要同时开着上面的「回声消除」"), &mut self.cfg.stereo_aec).changed() {
                    self.settings.stereo_aec.store(self.cfg.stereo_aec, Ordering::Relaxed);
                }
                if th::row_switch(ui, tr("立体声时也降噪"), tr("左右声道各用一个 RNNoise；唱歌、弹琴时可能把乐器也压掉一些"), &mut self.cfg.stereo_denoise).changed() {
                    self.settings.stereo_denoise.store(self.cfg.stereo_denoise, Ordering::Relaxed);
                }
            }
            if th::row_switch(ui, tr("声卡低延迟模式（实验）"), tr("驱动支持时来回少十几毫秒，不支持时自动用普通方式"), &mut self.cfg.low_latency_device).changed() {
                crate::audio::LOW_LATENCY_DEVICE.store(self.cfg.low_latency_device, Ordering::Relaxed);
                later.restart_audio = true;
            }
            th::row_switch(ui, tr("低延迟语音（10 ms 一包）"), tr("少 10 ms 延迟，每条线路多占约 30 kbps 上行。频道里有人用旧版本时自动按 20 ms 发"), &mut self.cfg.voice_10ms);
            // 现在用的是哪个设备、哪种方式
            let desc = self.streams.as_ref().map(|st| format!("{}\n{}", tr!("输入：{0}", "0" => st.input_desc), tr!("输出：{0}", "0" => st.output_desc))).unwrap_or_default();
            if th::row_ex(ui, tr("声音设备"), &desc, 110.0, |ui| th::soft_button(ui, tr("刷新设备"), 0.0)).clicked() {
                self.refresh_devices();
                later.restart_audio = true;
            }
        });
    }

    // ============================================================ 降噪

    fn page_denoise(&mut self, ui: &mut egui::Ui, later: &mut Later) {
        self.try_mic(ui);
        th::group_title(ui, tr("用哪种降噪"));
        th::group(ui, |ui| {
            let opts = [
                (DenoiseMode::Rnnoise2, tr("RNNoise 新版"), tr("推荐。免费内置，对风扇、空调、键盘声效果好，几乎不占 CPU")),
                (DenoiseMode::Dfn3, "DeepFilterNet3", tr("压得更干净，多占一些 CPU、多约 20 ms 延迟；电脑跑不过来时自动退回 RNNoise")),
                (DenoiseMode::Rnnoise, tr("RNNoise 旧版"), tr("0.6.5 以前用的那一种")),
                (DenoiseMode::Plugin, tr("Krisp / 插件"), tr("要向 Krisp 申请 SDK 授权后编译插件")),
                (DenoiseMode::Off, voc_i18n::trc("关闭@@降噪"), tr("原样发出去")),
            ];
            for (m, name, desc) in opts {
                if choice_row(ui, self.cfg.denoise == m, name, desc).clicked() && self.cfg.denoise != m {
                    self.cfg.denoise = m;
                    later.apply_denoise = true;
                }
            }
        });
        // DeepFilterNet3 的降噪强度（第 67 项）；选「暴力」弹个提示
        if self.cfg.denoise == DenoiseMode::Dfn3 {
            th::group(ui, |ui| {
                let opts: Vec<(u8, &str)> = crate::denoise::DFN_LEVELS.iter().enumerate().map(|(i, l)| (i as u8, tr(l.0))).collect();
                if th::row(ui, tr("降噪强度"), tr("标准最多压 12 dB，人声最自然；高 24 dB；极高不设上限；暴力压得最狠，人声可能发闷"), |ui| th::segmented(ui, &mut self.cfg.dfn_level, &opts)) {
                    later.apply_denoise = true;
                    if self.cfg.dfn_level as usize == crate::denoise::DFN_LEVELS.len() - 1 {
                        self.show_violent = true;
                    }
                }
            });
        }
        if self.cfg.denoise == DenoiseMode::Plugin {
            th::group(ui, |ui| {
                th::row_ex(ui, tr("插件 DLL"), "", 360.0, |ui| ui.add(egui::TextEdit::singleline(&mut self.cfg.denoise_plugin).align(egui::Align2::LEFT_CENTER).hint_text("D:\\krisp\\voc_krisp.dll").desired_width(340.0)));
                th::row_ex(ui, tr("模型文件"), "", 360.0, |ui| ui.add(egui::TextEdit::singleline(&mut self.cfg.denoise_model).align(egui::Align2::LEFT_CENTER).hint_text(tr("Krisp 模型文件路径")).desired_width(340.0)));
                later.apply_denoise |= th::row(ui, "", "", |ui| th::primary_button(ui, tr("加载插件"), 0.0, true)).clicked();
            });
        }
        // 降噪器的名字随时读（第 82 项：DeepFilterNet3 加载好以前是「加载中」）；编码线程正拿着锁时用上次的
        if let (Ok(_), Ok(slot)) = (&self.denoise_status, self.denoise.try_lock()) {
            if let Some(d) = slot.as_ref() {
                self.denoise_status = match d.error() {
                    Some(e) => Err(e),
                    None => Ok(tr!("已启用：{0}", "0" => d.name())),
                };
            }
        }
        match &self.denoise_status {
            Ok(st) if !st.is_empty() => {
                crate::icons::label(ui, Icon::CheckCircle, st.as_str(), th::SMALL, th::GREEN());
            }
            Ok(_) => {}
            Err(e) => th::warn_text(ui, e, th::RED()),
        }
        ui.add_space(10.0);
        // 压键盘 / 鼠标声（第 98-11 项）
        th::group(ui, |ui| {
            if th::row_switch(ui, tr("压低键盘、鼠标的咔哒声"), tr("只压那几十毫秒的敲击声，不伤人声、不加延迟。和 AI 降噪一起用效果最好"), &mut self.cfg.keyclick).changed() {
                self.settings.keyclick.store(self.cfg.keyclick, Ordering::Relaxed);
            }
        });
    }

    /// 选了「暴力」档（第 67 项）
    fn violent_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_violent {
            return;
        }
        let (_, close) = th::dialog(ctx, "violent", tr("降噪强度"), 260.0, th::Shut::Outside, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(tr("收到！暴力了嗷")).b().size(th::H2));
                ui.add_space(12.0);
                if th::primary_button(ui, tr("好"), 120.0, true).clicked() {
                    self.show_violent = false;
                }
            });
        });
        self.show_violent &= !close;
    }

    // ============================================================ 视频

    fn page_video(&mut self, ui: &mut egui::Ui) {
        th::group_title(ui, tr("我共享画面时"));
        th::group(ui, |ui| {
            let choices = if self.demo.active { vec![(String::new(), tr("自动").to_string())] } else { video::encoder_choices() };
            let cur = choices.iter().find(|c| c.0 == self.cfg.share.encoder).or(choices.first()).map(|c| c.1.clone()).unwrap_or_default();
            th::row_ex(ui, tr("编码器"), tr("「自动」挑所有观看的人都能解、最省流量的格式，优先用显卡；出错会自动改用 CPU"), 340.0, |ui| {
                egui::ComboBox::from_id_salt("encoder").width(330.0).selected_text(cur).show_ui(ui, |ui| {
                    for (k, label) in &choices {
                        ui.selectable_value(&mut self.cfg.share.encoder, k.clone(), label);
                    }
                });
            });
        });
        th::hint(ui, tr("分辨率、帧率、画质在每次共享时选，会记住上次选的。"));
        ui.add_space(12.0);
        th::group_title(ui, tr("我看别人共享时"));
        th::group(ui, |ui| {
            if th::row(ui, tr("解码方式"), tr("显卡解码省 CPU，适合一边打游戏一边看；CPU 解码延迟更低、兼容性最好。AV1 总是用显卡"), |ui| th::segmented(ui, &mut self.cfg.hw_decode, &[(true, tr("显卡")), (false, "CPU")])) {
                video::HW_DECODE.store(self.cfg.hw_decode, Ordering::Relaxed);
            }
            let can: Vec<&str> = if self.demo.active { vec!["AV1", "HEVC", "H.264"] } else { video::local_decoders().iter().map(|c| c.label()).collect() };
            value_row(ui, tr("这台电脑能解的格式"), tr("HEVC / AV1 要系统装有「HEVC 视频扩展」「AV1 视频扩展」"), can.join(tr("、")));
        });
    }

    // ============================================================ 网络

    fn page_net(&mut self, ui: &mut egui::Ui) {
        th::group(ui, |ui| {
            if th::row_switch(ui, tr("低带宽模式"), tr("手机热点、流量少或很卡的网络用：语音每人每小时约 5 MB，共享最高 480p 30 帧"), &mut self.cfg.low_bandwidth).changed() {
                crate::audio::LOW_BANDWIDTH.store(self.cfg.low_bandwidth, Ordering::Relaxed);
                self.net.auto_low = false; // 手动改过：离开计费网络时不再自动关回
            }
            let desc = if self.net.metered { tr("Windows 说现在的网络是按流量计费的") } else { tr("手机热点通常会被 Windows 标成「按流量计费」；离开后自动关回") };
            th::row_switch(ui, tr("按流量计费的网络自动打开"), desc, &mut self.cfg.auto_low_metered);
            if th::row_switch(ui, tr("P2P 直连"), tr("能直连的人之间不经过服务器，延迟更低。代价：同频道的人能拿到你的公网 IP；关掉就全部经服务器"), &mut self.cfg.p2p).changed() {
                if let Some(l) = self.voice.current_link() {
                    l.set_p2p(self.cfg.p2p);
                }
            }
        });
        // ---------------- 自检
        self.netcheck(ui);
        self.ui_net_graph(ui);
        self.speedtest(ui);
        if !self.advanced(ui, NET, tr("直连上行预算、帮队友中转、本次流量、记住的直连地址")) {
            return;
        }
        th::group(ui, |ui| {
            if self.cfg.p2p {
                if slider_row(ui, tr("直连上行预算"), tr("直连要给每个人各发一份。语音优先，剩下的给共享画面；超出的人走服务器中转"), &mut self.cfg.p2p_budget_mbps, 1..=100, 1.0, " Mbps").changed() {
                    if let Some(l) = self.voice.current_link() {
                        l.set_budget(self.cfg.p2p_budget_mbps * 1_000_000);
                    }
                }
                if th::row_switch(ui, tr("帮队友中转语音"), tr("两个队友之间打不通时，由你帮忙转发，比经服务器快。每路约 0.06 Mbps，最多 8 路；转发的是加密后的包"), &mut self.cfg.relay).changed() {
                    if let Some(l) = self.voice.current_link() {
                        l.set_relay_enabled(self.cfg.relay);
                    }
                }
                let n = crate::pathcache::count();
                let clear = th::row_ex(ui, tr("记住的直连地址"), tr("下次上线先试这些地址，打洞更快。加密存在本机，30 天没用自动删"), 170.0, |ui| {
                    let c = n > 0 && th::soft_button(ui, tr("清除"), 0.0).clicked();
                    ui.label(RichText::new(tr!("{n} 位队友", "n" => n)).color(th::TEXT_DIM()));
                    c
                });
                if clear {
                    crate::pathcache::clear();
                }
            }
            value_row(ui, tr("本次流量"), tr("从登录起算，按收发的包计，含包头估算"), crate::traffic::summary_ui());
            if self.cfg.p2p {
                let summary = match self.voice.current_link() {
                    Some(l) => {
                        let (v, d) = l.allocation();
                        let all = l.direct_peers();
                        let bad = all.values().filter(|q| q.unstable).count();
                        let me = l.my_id();
                        let routes = l.relays();
                        let mut helped: Vec<u32> = routes.iter().filter(|r| r.via == me).flat_map(|r| [r.from, r.to]).collect();
                        helped.sort();
                        helped.dedup();
                        let via_others = routes.iter().filter(|r| r.to == me).count();
                        tr!("已打通 {0} 人 · 语音直连 {1} 人 · 画面直连 {2} 人 · 不稳改中转 {3} 人 · 经队友中继收听 {4} 人 · 我在帮 {5} 人中转", "0" => all.len(), "1" => v.len(), "2" => d.len(), "3" => bad, "4" => via_others, "5" => helped.len())
                    }
                    None => tr("未连接").into(),
                };
                th::row_free(ui, |ui| {
                    ui.label(tr("现在的线路"));
                    th::hint(ui, &summary);
                    th::hint(ui, tr("直连丢包 ≥15%、延迟 >350 ms 或抖动 >80 ms 时自动改走服务器中转。"));
                });
            }
        });
    }

    /// 网络自检
    fn netcheck(&mut self, ui: &mut egui::Ui) {
        th::group_title(ui, tr("网络自检"));
        th::group(ui, |ui| {
            th::row_free(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                let Some(l) = self.voice.current_link() else {
                    ui.label(RichText::new(tr("登录服务器后显示")).color(th::TEXT_DIM()));
                    return;
                };
                let rep = crate::netcheck::analyze(&l.netcheck_snapshot());
                egui::Grid::new("netcheck").num_columns(2).spacing([20.0, 7.0]).show(ui, |ui| {
                    for it in &rep.items {
                        use crate::netcheck::Level;
                        let (icon, color) = match it.level {
                            Level::Good => (Icon::CheckCircle, th::GREEN()),
                            Level::Warn => (Icon::Warn, th::YELLOW()),
                            Level::Bad => (Icon::XCircle, th::RED()),
                            Level::Pending => (Icon::More, th::TEXT_FAINT()),
                            Level::Info => (Icon::Info, th::TEXT_DIM()),
                        };
                        crate::icons::label(ui, icon, it.label, th::BODY, color);
                        ui.label(&it.value);
                        ui.end_row();
                    }
                });
                let (now, avg, peak) = l.upload_kbps();
                th::hint(ui, &tr!("VOC 上行：当前 {now} kbps · 30 秒平均 {avg} · 峰值 {peak}（丢包多时先看是不是共享屏幕或别的程序占满了上传）", "now" => now, "avg" => avg, "peak" => peak));
                for a in &rep.advice {
                    ui.horizontal_top(|ui| {
                        crate::icons::show(ui, Icon::ChevronRight, 14.0, th::TEXT_DIM());
                        ui.add(egui::Label::new(a.as_str()).wrap());
                    });
                }
                th::hint(ui, tr("只用连接时已有的测量，不额外发包；这里显示的 IP 只有你自己看得到。"));
                ui.ctx().request_repaint_after(Duration::from_secs(1));
            });
        });
    }

    /// 测上行带宽（第 71 项）
    fn speedtest(&mut self, ui: &mut egui::Ui) {
        th::group_title(ui, tr("上行带宽"));
        let running = self.speed.lock().unwrap().running;
        let link = self.voice.current_link();
        let server_ok = matches!(&self.screen, Screen::Main(s) if s.features.iter().any(|f| f == voc_proto::FEATURE_SPEEDTEST));
        let (rows, chosen, fresh) = {
            let s = self.speed.lock().unwrap();
            (s.rows.clone(), s.chosen, s.fresh)
        };
        let mut start = false;
        th::group(ui, |ui| {
            th::row_ex(ui, tr("测一下你的上传速度"), tr("只在你点按钮时测，约 20 秒。会连你的 VOC 服务器、speed.cloudflare.com 和 Leaseweb 香港测速节点，它们会看到你的 IP；测的时候语音可能卡一下"), 130.0, |ui| {
                if running {
                    ui.add(egui::Spinner::new().size(20.0).color(th::ACCENT_TEXT()));
                    ui.label(tr("正在测…"));
                } else {
                    start = th::soft_button(ui, tr("开始测"), 0.0).clicked();
                }
            });
            if !rows.is_empty() {
                th::row_free(ui, |ui| {
                    egui::Grid::new("speed").num_columns(4).spacing([18.0, 7.0]).show(ui, |ui| {
                        for h in [tr("测速服务器"), tr("延迟"), tr("上行"), ""] {
                            ui.label(RichText::new(h).size(th::SMALL).color(th::TEXT_FAINT()));
                        }
                        ui.end_row();
                        for r in &rows {
                            ui.label(&r.name);
                            ui.label(r.latency_ms.map(|l| format!("{l} ms")).unwrap_or_else(|| "—".into()));
                            let m = r.mbps.map(|m| format!("{m:.1} Mbps")).unwrap_or_else(|| "—".into());
                            ui.label(if r.dropped { RichText::new(m).strikethrough().color(th::TEXT_FAINT()) } else { RichText::new(m).b() });
                            let note = if r.dropped { tr("比其他的低太多，没算进平均").to_string() } else { r.note.clone() };
                            ui.label(RichText::new(note).size(th::SMALL).color(th::TEXT_FAINT()));
                            ui.end_row();
                        }
                    });
                });
            }
            if let Some(avg) = chosen {
                // 自动选择：直连上行预算设成平均值的八成（留点余量给语音和别的程序）
                let budget = ((avg * 0.8).round() as u32).clamp(1, 100);
                if fresh {
                    self.speed.lock().unwrap().fresh = false;
                    self.cfg.p2p_budget_mbps = budget;
                    if let Some(l) = &link {
                        l.set_budget(budget * 1_000_000);
                    }
                }
                let tip = match avg {
                    a if a < 5.0 => tr("共享建议 720P 30 帧「标准」"),
                    a if a < 10.0 => tr("共享建议 1080P 60 帧「标准」"),
                    a if a < 20.0 => tr("共享建议 1080P 60 帧「高」"),
                    _ => tr("共享用 1080P 60 帧「极高」也够"),
                };
                th::row_free(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(tr!("上行约 {avg} Mbps（去掉离谱的低值后平均）：已把「直连上行预算」设成 {budget} Mbps；{tip}", "avg" => format!("{:.1}", avg), "budget" => budget, "tip" => tip)).color(th::GREEN())).wrap());
                });
            } else if !running && !rows.is_empty() {
                th::row_free(ui, |ui| ui.label(RichText::new(tr("都没测出来，上行预算没改")).color(th::YELLOW())));
            }
        });
        if start {
            let server = match (&link, server_ok) {
                (Some(l), true) => {
                    let (l1, l2) = (l.clone(), l.clone());
                    let c: Box<dyn Fn(bool) + Send> = Box::new(move |s| l1.speed_control(s));
                    let p: Box<dyn Fn(usize) + Send> = Box::new(move |n| l2.speed_probe(n));
                    Some((l.server_rtt_ms(), c, p))
                }
                _ => None,
            };
            crate::speedtest::spawn(self.speed.clone(), ui.ctx().clone(), server);
        }
    }

    // ============================================================ 加密

    fn page_crypto(&mut self, ui: &mut egui::Ui) {
        th::group(ui, |ui| {
            th::row_free(ui, |ui| {
                ui.label(RichText::new(tr("我的安全码")).b());
                ui.add_space(2.0);
                let code = voc_proto::e2e::safety_code(&Identity::from_seed(&self.identity_seed).public);
                egui::Frame::new().fill(th::RAISED()).corner_radius(th::r_ctl()).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(code).monospace().size(th::H3)).wrap());
                });
                ui.add_space(2.0);
                th::hint(ui, tr("别人核对你的身份时，把这串数字念给对方。它来自你本机的身份密钥，换电脑或重装后会变。"));
            });
        });
        th::group_title(ui, tr("隐私"));
        th::group(ui, |ui| {
            th::row_switch(ui, tr("对服务器隐藏昵称"), tr("服务器只知道你是「成员-XXXX」，真名经端到端加密发给大家；旧版本 VOC 的人也只看得到「成员-XXXX」。重新连接后生效"), &mut self.cfg.hide_name);
            // 第 93-15 项
            th::row_switch(ui, tr("发送已读回执"), tr("你看过的消息，对方那边会显示「已读」，服务器看不到。关掉后你也看不到别人的已读"), &mut self.cfg.read_receipts);
            let id = match &self.screen {
                Screen::Main(s) => Some(s.user_id),
                _ => None,
            };
            if let Some(id) = id {
                value_row(ui, tr("你在这台服务器上的编号"), tr("服务器日志里只写编号"), format!("#{id}"));
            }
        });
        th::hint(ui, tr("语音、聊天、共享画面都是端到端加密，用 ML-KEM-768 抗量子密钥交换；流量随机化，不容易被识别成语音软件。"));
    }

    // ============================================================ 外观

    fn page_look(&mut self, ui: &mut egui::Ui) {
        th::group_title(ui, tr("主题"));
        let full = ui.available_width();
        let cols = if full > 700.0 { 4 } else if full > 480.0 { 3 } else { 2 };
        let w = ((full - 10.0 * (cols as f32 - 1.0)) / cols as f32).floor();
        let cur = self.cfg.skin();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            for row in (0..th::THEMES.len()).collect::<Vec<_>>().chunks(cols) {
                ui.horizontal(|ui| {
                    for &i in row {
                        let t = &th::THEMES[i];
                        if option_card(ui, cur as usize == i, tr(t.name), tr(t.blurb), vec2(w, 138.0), |p, r| theme_preview(p, r, t, th::is_light())).on_hover_text(tr(t.blurb)).clicked() {
                            self.cfg.skin = Some(i as u8);
                        }
                    }
                });
            }
        });
        ui.add_space(12.0);
        th::group(ui, |ui| {
            th::row(ui, tr("深色 / 浅色"), tr("「跟随系统」按 Windows 设置里的「应用模式」"), |ui| th::segmented(ui, &mut self.cfg.theme, &[(0u8, tr("跟随系统")), (1, tr("浅色")), (2, tr("深色"))]));
            th::row(ui, tr("语言 / Language"), tr("改了马上生效；托盘菜单下次打开 VOC 时换"), |ui| self.lang_combo(ui));
        });
        th::group_title(ui, tr("大小"));
        th::group(ui, |ui| {
            th::row_ex(ui, tr("界面大小"), tr("「自动」跟着窗口大小变，最小 85%"), 420.0, |ui| th::segmented(ui, &mut self.cfg.ui_scale, &[(0u32, tr("自动")), (90, "90%"), (100, "100%"), (110, "110%"), (125, "125%"), (150, "150%")]));
            th::row_ex(ui, tr("聊天字号"), tr("只影响聊天里的字"), 420.0, |ui| th::segmented(ui, &mut self.cfg.chat_font_pct, &[(80u32, "80%"), (90, "90%"), (100, "100%"), (115, "115%"), (130, "130%"), (160, "160%")]));
            th::row(ui, tr("底部按钮"), "", |ui| th::segmented(ui, &mut self.cfg.console_icons_only, &[(false, tr("图标 + 文字")), (true, tr("只显示图标"))]));
            th::row(ui, tr("界面密度"), tr("紧凑时列表的行矮一些"), |ui| th::segmented(ui, &mut self.cfg.compact_ui, &[(false, tr("舒适")), (true, tr("紧凑"))]));
        });
        self.icon_options(ui);
        if !self.advanced(ui, LOOK, tr("游戏模式、毛玻璃")) {
            return;
        }
        th::group(ui, |ui| {
            th::row_switch(ui, tr("检测到全屏游戏时自动省资源"), tr("前台是全屏程序时少画动画、不做毛玻璃，少占显卡和 CPU；语音、聊天照常"), &mut self.cfg.game_mode_auto);
            if th::row_switch(ui, tr("毛玻璃效果"), tr("弹出窗口时，后面的界面变成模糊的磨砂玻璃"), &mut self.cfg.glass).changed() {
                self.glass_backdrop = None;
                self.glass_pending = None;
                crate::glass::remember(self.cfg.glass);
            }
        });
    }

    /// 图标样式 × 配色（第 99-2 项）
    fn icon_options(&mut self, ui: &mut egui::Ui) {
        use crate::icons::{Icon as I, Slot, Style, Tint, FOLLOW, PALS, STYLES};
        th::group_title(ui, tr("图标"));
        th::group(ui, |ui| {
            th::row_free(ui, |ui| {
                let names = [tn!("线条"), tn!("双色"), tn!("实心"), tn!("磁贴")];
                let pal_now = PALS[self.cfg.icon_pal as usize % PALS.len()];
                let full = ui.available_width();
                let cols = if full > 620.0 { 5 } else { 3 };
                let w = ((full - 10.0 * (cols as f32 - 1.0)) / cols as f32).floor();
                ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                // 第一个：跟着主题走
                let all: Vec<(u8, Style, &str)> = std::iter::once((FOLLOW, th::shape().icon, tr("跟着主题"))).chain(STYLES.iter().enumerate().map(|(i, s)| (i as u8, *s, tr(names[i])))).collect();
                for row in all.chunks(cols) {
                    ui.horizontal(|ui| {
                        for (id, st, name) in row {
                            let r = option_card(ui, self.cfg.icon_style == *id, name, "", vec2(w, 84.0), |p, r| {
                                let step = r.width() / 4.0;
                                for (k, ic) in [I::Mic, I::Headphones, I::Screen, I::Music].iter().enumerate() {
                                    let c = pos2(r.left() + step * (k as f32 + 0.5), r.center().y);
                                    let slot = if *st == Style::Tile { Slot::Button } else { Slot::Inline };
                                    crate::icons::paint_as(p, Rect::from_center_size(c, Vec2::splat(22.0)), *ic, Tint::Auto(th::TEXT()), slot, *st, pal_now);
                                }
                            });
                            if r.clicked() {
                                self.cfg.icon_style = *id;
                            }
                        }
                    });
                }
            });
            th::row_free(ui, |ui| {
                ui.label(tr("图标配色"));
                ui.add_space(4.0);
                let names = [tn!("跟随主题"), tn!("多彩"), tn!("霓虹"), tn!("晚霞"), tn!("单色"), tn!("自定义")];
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    for (i, pl) in PALS.iter().enumerate() {
                        if swatch_chip(ui, *pl, tr(names[i]), self.cfg.icon_pal == i as u8).clicked() {
                            self.cfg.icon_pal = i as u8;
                        }
                    }
                    if self.cfg.icon_pal == 5 {
                        let mut c = self.cfg.icon_custom;
                        if egui::color_picker::color_edit_button_srgb(ui, &mut c).changed() {
                            self.cfg.icon_custom = c;
                        }
                    }
                });
                th::hint(ui, tr("闭麦、静音、离开这些按钮在任何配色下都是红色，一眼能认出来。"));
            });
        });
    }

    // ============================================================ 关于

    fn page_about(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        th::group(ui, |ui| {
            th::row_free(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                    th::paint_logo(ui.painter(), r);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(4.0);
                        ui.label(RichText::new(tr!("VOC {0}", "0" => crate::update::VERSION)).b().size(th::H2));
                        ui.horizontal_wrapped(|ui| {
                            ui.hyperlink_to(format!("github.com/{}", crate::update::REPO), format!("https://github.com/{}", crate::update::REPO));
                            ui.label(RichText::new(tr("开源协议：MIT")).color(th::TEXT_DIM()));
                        });
                    });
                });
            });
            self.update_line(ui, &ctx);
            th::row_switch(ui, tr("启动时自动检查更新"), tr("只访问 GitHub 公开的版本信息，不上传任何本机数据"), &mut self.cfg.auto_update);
            if th::row_switch(ui, tr("中国大陆加速更新"), tr("优先从国内的 GitHub 镜像下载。文件用 GitHub 官方的 SHA-256 核对，镜像改不了安装包；连不上 GitHub 时不打开也会自动走镜像"), &mut self.cfg.update_accel).changed() {
                self.updater.accel.store(self.cfg.update_accel, Ordering::Relaxed);
            }
        });
        th::group_title(ui, tr("启动与托盘"));
        th::group(ui, |ui| {
            let desc = if self.tray.is_none() && !self.demo.active { tr("托盘图标没能创建，关闭窗口会直接退出") } else { tr("点右上角的关闭后，VOC 留在右下角继续语音；右键托盘图标可以闭麦、静音或退出") };
            th::row_switch(ui, tr("关闭窗口时缩到托盘"), desc, &mut self.cfg.close_to_tray);
            let mut on = self.autostart == crate::autostart::AutoStart::On;
            let blocked = self.autostart == crate::autostart::AutoStart::BlockedByUser;
            let desc = match &self.autostart {
                crate::autostart::AutoStart::BlockedByUser => tr("已在任务管理器「启动应用」里被禁用，请在那里重新启用").to_string(),
                crate::autostart::AutoStart::Unsupported(e) => tr!("无法设置开机自启：{e}", "e" => e),
                _ => tr("自动登录上次的服务器、回到上次的频道，窗口缩在托盘里。需要记住授权码").to_string(),
            };
            let changed = ui
                .scope(|ui| {
                    if blocked {
                        ui.disable();
                    }
                    th::row_switch(ui, tr("开机自动启动"), &desc, &mut on).changed()
                })
                .inner;
            if changed {
                self.autostart = crate::autostart::set(on);
            }
        });
        th::group_title(ui, tr("出问题时"));
        th::group(ui, |ui| {
            let copied = self.diag_copied.is_some_and(|t| t.elapsed() < Duration::from_secs(3));
            if th::row_ex(ui, tr("诊断信息"), tr("版本、系统、网络质量、声卡、最近的日志，可以直接发给帮你排查的人。不含聊天、密钥、授权码、服务器地址和任何人的 IP，队友只写编号"), 110.0, |ui| th::soft_button(ui, if copied { tr("已复制") } else { tr("复制") }, 0.0)).clicked() {
                ctx.copy_text(self.diagnostics());
                self.diag_copied = Some(std::time::Instant::now());
            }
            th::row_switch(ui, tr("附上编号和昵称的对照"), tr("在诊断信息末尾写明每个编号是谁，方便对方看懂"), &mut self.diag_names);
            th::row_switch(ui, tr("记录观看诊断"), tr("看共享卡顿、掉帧时打开：每秒把帧数、丢包、往返时间写一行进日志，不记画面内容"), &mut self.cfg.view_diag_log);
            match crate::applog::path() {
                Some(p) => {
                    let copied = self.log_path_copied.is_some_and(|t| t.elapsed() < Duration::from_secs(3));
                    let shown = if self.demo.active { "…\\voc\\voc.log".to_string() } else { p.display().to_string() };
                    th::row_ex(ui, tr("运行日志"), &shown, 230.0, |ui| {
                        if th::soft_button(ui, tr("打开文件夹"), 0.0).on_hover_text(tr("在资源管理器里打开，选中日志文件")).clicked() {
                            let _ = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
                        }
                        if th::soft_button(ui, if copied { tr("已复制") } else { tr("复制路径") }, 0.0).clicked() {
                            ctx.copy_text(p.display().to_string());
                            self.log_path_copied = Some(std::time::Instant::now());
                        }
                    });
                }
                None => value_row(ui, tr("运行日志"), tr("没有开（设置了 VOC_NO_LOG，或者没有可写的位置）"), ""),
            }
        });
    }

    /// 检查更新 / 一键更新
    fn update_line(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        use crate::update::UpdateState as U;
        let st = self.updater.get();
        let desc = match &st {
            U::UpToDate => tr("已是最新版本").to_string(),
            U::Available { version, .. } => tr!("发现新版本 v{version}。设置和身份密钥都会保留", "version" => version),
            U::Downloading { version, percent } => tr!("正在下载 v{version}… {percent}%", "version" => version, "percent" => percent),
            U::Launched => tr("正在启动安装程序…").to_string(),
            U::Failed(e) => e.clone(),
            U::Idle | U::Checking => tr("安装版可以一键更新；绿色版请下载新的 zip").to_string(),
        };
        let mut check = false;
        th::row_ex(ui, tr("更新"), &desc, 170.0, |ui| match &st {
            U::Checking => {
                ui.add(egui::Spinner::new().size(20.0).color(th::ACCENT_TEXT()));
            }
            U::Available { url, .. } => {
                if self.updater.can_auto_install() {
                    if th::primary_button(ui, tr("一键更新"), 0.0, true).clicked() {
                        self.updater.install(ctx.clone());
                    }
                } else if th::primary_button(ui, tr("打开下载页"), 0.0, true).clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(url));
                }
            }
            U::Downloading { percent, .. } => {
                ui.add(egui::ProgressBar::new(*percent as f32 / 100.0).desired_width(150.0).fill(th::ACCENT()));
            }
            U::Launched => {}
            _ => check = th::soft_button(ui, tr("检查更新"), 0.0).clicked(),
        });
        if check {
            self.updater.check(ctx.clone());
        }
    }

    // ============================================================ 按键（第 58 项）

    /// 说话方式、一张动作表（按键、范围、更改 / 清除 / 默认）、拖尾、冲突提示
    fn page_keys(&mut self, ui: &mut egui::Ui) {
        use crate::hotkey::{self as hk, Hotkey};
        th::group(ui, |ui| {
            self.ptt_row(ui);
            if self.cfg.ptt_on {
                let mut tail = self.cfg.ptt_tail_ms as f32;
                if slider_row(ui, tr("松开后多发"), tr("松开说话键后再多发一会儿，句尾不会被截断。0 = 松开立刻停"), &mut tail, 0.0..=1000.0, 50.0, " ms").changed() {
                    self.cfg.ptt_tail_ms = tail as u32;
                    self.apply_hotkeys();
                }
            }
        });

        th::group_title(ui, tr("快捷键"));
        let keys = self.cfg.keys();
        let (mut clear, mut reset, mut edit, mut scope) = (None, None, None, None);
        th::group(ui, |ui| {
            for (i, (name, tip)) in hk::ACTIONS.iter().enumerate() {
                let k = keys[i];
                let dim = i == hk::PTT && !self.cfg.ptt_on;
                let tip = if dim { tr("现在是语音激活：这个键不起作用，切到「按键说话」才用") } else { tr(tip) };
                th::row_ex(ui, tr(name), tip, 390.0, |ui| {
                    // 从右往左：更多（清除、恢复默认、范围）、按键
                    let more = th::icon_button(ui, Icon::More, tr("更多"), Tone::Normal);
                    egui::Popup::menu(&more).show(|ui| {
                        let d = hk::default_key(i);
                        if d.is_set() && !d.same_combo(&k) && ui.button(tr!("改回 {0}", "0" => d.label())).clicked() {
                            reset = Some(i);
                        }
                        if k.is_set() && ui.button(tr("清除")).clicked() {
                            clear = Some(i);
                        }
                        if !k.is_set() && !d.is_set() {
                            ui.label(RichText::new(tr("还没设按键")).color(th::TEXT_FAINT()));
                        }
                    });
                    ui.scope(|ui| {
                        if !k.is_set() {
                            ui.disable();
                        }
                        let mut fo = k.focus_only;
                        egui::ComboBox::from_id_salt(("scope", i)).width(112.0).selected_text(if fo { tr("仅 VOC 前台") } else { tr("全局") }).show_ui(ui, |ui| {
                            ui.selectable_value(&mut fo, false, tr("全局")).on_hover_text(tr("游戏、浏览器在前台时也有效"));
                            ui.selectable_value(&mut fo, true, tr("仅 VOC 前台")).on_hover_text(tr("只有 VOC 的窗口（含弹出的观看窗口）在最前面时才有效"));
                        });
                        if fo != k.focus_only {
                            scope = Some((i, fo));
                        }
                    });
                    let mut t = RichText::new(k.label());
                    t = if k.is_set() { t.b() } else { t.color(th::TEXT_FAINT()) };
                    if ui.add(egui::Button::new(t).fill(th::RAISED()).corner_radius(th::r_ctl()).min_size(vec2(150.0, 34.0))).on_hover_text(tr("点一下，再按新的键")).clicked() {
                        edit = Some(i);
                    }
                });
            }
        });
        if let Some(i) = edit {
            self.begin_key_edit(i);
        }
        if let Some(i) = clear {
            *self.cfg.key_mut(i) = Hotkey::default();
            if i == hk::PTT {
                // 说话键清掉了就回到语音激活，免得永远发不出声
                self.cfg.ptt_on = false;
            }
            self.apply_hotkeys();
        }
        if let Some(i) = reset {
            let d = hk::default_key(i);
            let keys = self.cfg.keys();
            match hk::check(i, &d, &keys, false) {
                Some(hk::Problem::Dup(j)) | Some(hk::Problem::Overlap(j)) => {
                    self.key_note = Some(tr!("{0} 已经用于「{1}」，先改掉那个再恢复默认", "0" => d.label(), "1" => tr(hk::ACTIONS[j].0)));
                }
                _ => {
                    let fo = self.cfg.key_mut(i).focus_only;
                    *self.cfg.key_mut(i) = Hotkey { focus_only: fo, ..d };
                    self.apply_hotkeys();
                }
            }
        }
        if let Some((i, fo)) = scope {
            self.cfg.key_mut(i).focus_only = fo;
            self.apply_hotkeys();
        }

        // 冲突、容易误触的提示（老配置留下的也在这里显示）
        let keys = self.cfg.keys();
        for (i, p) in hk::current_problems(&keys) {
            if i == hk::PTT && !self.cfg.ptt_on {
                continue;
            }
            let msg = match p {
                hk::Problem::Dup(j) => tr!("「{0}」和「{1}」用了同一个键 {2}，请改掉一个", "0" => tr(hk::ACTIONS[i].0), "1" => tr(hk::ACTIONS[j].0), "2" => keys[i].label()),
                hk::Problem::Overlap(j) => {
                    let (p, t) = if i == hk::PTT { (i, j) } else { (j, i) };
                    tr!("按「{0}」（{1}）时也会触发按键说话（{2}）", "0" => tr(hk::ACTIONS[t].0), "1" => keys[t].label(), "2" => keys[p].label())
                }
                hk::Problem::System(name) => tr!("「{0}」用的 {1} 是系统的「{name}」，建议换一个", "0" => tr(hk::ACTIONS[i].0), "1" => keys[i].label(), "name" => name),
                hk::Problem::Typing => tr!("「{0}」用的 {1} 打字时也会触发，建议加上 Ctrl 或 Alt", "0" => tr(hk::ACTIONS[i].0), "1" => keys[i].label()),
                hk::Problem::Win => continue,
            };
            th::warn_text(ui, &msg, th::YELLOW());
        }
        for i in 1..keys.len() {
            if hk::risky_global(&keys[i]) {
                th::hint(ui, &tr!("「{0}」用的 {1} 在浏览器、编辑器等很多软件里也有用途，在那些软件里按也会触发；建议加上 Shift，或改成「仅 VOC 前台」", "0" => tr(hk::ACTIONS[i].0), "1" => keys[i].label()));
            }
        }
        if let Some(n) = &self.key_note {
            th::warn_text(ui, n, th::YELLOW());
        }
        th::hint(ui, tr("「全局」的键在游戏里也有效：VOC 只是查按键状态，不会吃掉按键，游戏照样收得到。切换类快捷键按下时响一声（低音 = 闭麦 / 静音 / 停止共享，高音 = 恢复 / 开始共享）。"));
        ui.add_space(8.0);
        if th::soft_button(ui, tr("快捷键全部恢复默认"), 0.0).on_hover_text(tr("闭麦、静音、共享、弹出窗口的键和范围恢复默认，拖尾恢复 200 ms；按键说话的键不动")).clicked() {
            let ptt = self.cfg.ptt_key;
            for i in 1..hk::ACTIONS.len() {
                *self.cfg.key_mut(i) = hk::default_key(i);
            }
            // 默认的闭麦 / 静音键和说话键撞了：说话键优先，撞的那个清掉
            for i in 1..hk::ACTIONS.len() {
                let keys = self.cfg.keys();
                if self.cfg.ptt_on && matches!(hk::check(i, &keys[i], &keys, false), Some(hk::Problem::Dup(hk::PTT) | hk::Problem::Overlap(hk::PTT))) {
                    *self.cfg.key_mut(i) = Hotkey::default();
                }
            }
            self.cfg.ptt_key = ptt;
            self.cfg.ptt_tail_ms = 200;
            self.key_note = None;
            self.apply_hotkeys();
        }
    }

    /// 打开录键框：所有全局按键（含按键说话）暂停
    pub(crate) fn begin_key_edit(&mut self, action: usize) {
        self.key_edit = Some(crate::app::KeyEdit { action, cap: crate::hotkey::Capture::new(action == crate::hotkey::PTT), got: None });
        self.key_note = None;
        self.hotkeys.paused.store(true, Ordering::Relaxed);
        self.settings.keys_paused.store(true, Ordering::Relaxed);
    }

    /// 关掉录键框。`set` = 要设的键（`swap` 时把原来的键换给撞上的那个动作）
    pub(crate) fn end_key_edit(&mut self, set: Option<(crate::hotkey::Hotkey, Option<usize>)>) {
        use crate::hotkey as hk;
        let Some(ed) = self.key_edit.take() else { return };
        if let Some((k, swap)) = set {
            let old = *self.cfg.key_mut(ed.action);
            if let Some(j) = swap {
                let fo = self.cfg.key_mut(j).focus_only;
                *self.cfg.key_mut(j) = hk::Hotkey { focus_only: fo, ..old };
                if j == hk::PTT && !old.is_set() {
                    self.cfg.ptt_on = false;
                }
            }
            *self.cfg.key_mut(ed.action) = hk::Hotkey { focus_only: old.focus_only, ..k };
            if ed.action == hk::PTT {
                self.cfg.ptt_on = true;
            }
        }
        self.hotkeys.paused.store(false, Ordering::Relaxed);
        self.settings.keys_paused.store(false, Ordering::Relaxed);
        self.apply_hotkeys();
    }

    /// 录键框：实时显示正按着的组合，全部松开才确定；冲突时问「换过来 / 仍然使用 / 重新录」
    pub(crate) fn ui_key_edit(&mut self, ctx: &egui::Context) {
        use crate::hotkey::{self as hk, Problem, Step};
        let Some(ed) = self.key_edit.as_mut() else { return };
        let action = ed.action;
        let mut live = String::new();
        let mut done: Option<hk::Hotkey> = None;
        let mut cancel = false;
        if ed.got.is_none() {
            ctx.request_repaint();
            match ed.cap.poll() {
                Step::Waiting => {}
                Step::Live(t) => live = t,
                Step::Done(k) => done = Some(k),
                Step::Cancel => cancel = true,
            }
        }
        if let Some(k) = done {
            let keys = self.cfg.keys();
            match hk::check(action, &k, &keys, ed.cap.win) {
                None => {
                    self.end_key_edit(Some((k, None)));
                    return;
                }
                Some(p) => ed.got = Some((k, p)),
            }
        }
        let ed = self.key_edit.as_ref().unwrap();
        let got = ed.got;
        let mut act: Option<u8> = None; // 0 取消，1 重新录，2 换过来，3 仍然使用
        th::dialog(ctx, "key-edit", &tr!("设置按键：{0}", "0" => tr(hk::ACTIONS[action].0)), 380.0, th::Shut::Never, |ui| {
            match got {
                None => {
                    ui.label(if action == hk::PTT {
                        tr("按下要用来说话的键：键盘键、鼠标中键或侧键，可以带 Ctrl / Shift / Alt，也可以只用一个 Ctrl / Shift / Alt。")
                    } else {
                        tr("按下快捷键组合（建议带 Ctrl / Alt，例如 Ctrl+Shift+M、F8、鼠标侧键），全部松开后确定。")
                    });
                    ui.add_space(10.0);
                    let shown = if live.is_empty() { tr("等你按键…").to_string() } else { live.clone() };
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(shown).b().size(th::H1).color(if live.is_empty() { th::TEXT_FAINT() } else { th::ACCENT_TEXT() }));
                    });
                    ui.add_space(10.0);
                    th::hint(ui, tr("录键时所有快捷键和按键说话都暂停。Esc 或「取消」不改。"));
                    ui.add_space(8.0);
                    if th::soft_button(ui, tr("取消"), 0.0).clicked() {
                        act = Some(0);
                    }
                }
                Some((k, p)) => {
                    let msg = match p {
                        Problem::Win => tr("带 Win 键的组合是 Windows 的系统快捷键，不能用。").to_string(),
                        Problem::System(name) => tr!("{0} 是常用的「{name}」快捷键，不能用。", "0" => k.label(), "name" => name),
                        Problem::Typing => tr!("{0} 打字时也会触发（聊天、在别的软件里打字都会），请加上 Ctrl 或 Alt。", "0" => k.label()),
                        Problem::Dup(j) => tr!("{0} 已经用于「{1}」。要换过来吗？（「{2}」会改用原来的 {3}）", "0" => k.label(), "1" => tr(hk::ACTIONS[j].0), "2" => tr(hk::ACTIONS[j].0), "3" => self.cfg.keys()[action].label()),
                        Problem::Overlap(j) => {
                            let other = self.cfg.keys()[j];
                            if action == hk::PTT {
                                tr!("按「{0}」（{1}）时也会让你说话。仍然使用 {2} 吗？", "0" => tr(hk::ACTIONS[j].0), "1" => other.label(), "2" => k.label())
                            } else {
                                tr!("按 {0} 时也会触发按键说话（{1}）。仍然使用吗？", "0" => k.label(), "1" => other.label())
                            }
                        }
                    };
                    ui.label(RichText::new(msg).color(if p.blocking() { th::RED() } else { th::YELLOW() }));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if let Problem::Dup(_) = p {
                            if th::primary_button(ui, tr("换过来"), 0.0, true).clicked() {
                                act = Some(2);
                            }
                        }
                        if let Problem::Overlap(_) = p {
                            if th::primary_button(ui, tr("仍然使用"), 0.0, true).clicked() {
                                act = Some(3);
                            }
                        }
                        if th::soft_button(ui, tr("重新录"), 0.0).clicked() {
                            act = Some(1);
                        }
                        if th::soft_button(ui, tr("取消"), 0.0).clicked() {
                            act = Some(0);
                        }
                    });
                }
            }
        });
        if cancel {
            act = Some(0);
        }
        match act {
            Some(0) => self.end_key_edit(None),
            Some(1) => {
                let ed = self.key_edit.as_mut().unwrap();
                ed.cap = hk::Capture::new(action == hk::PTT);
                ed.got = None;
            }
            Some(2) => {
                if let Some((k, Problem::Dup(j))) = got {
                    self.end_key_edit(Some((k, Some(j))));
                }
            }
            Some(3) => {
                if let Some((k, _)) = got {
                    self.end_key_edit(Some((k, None)));
                }
            }
            _ => {}
        }
    }
}
