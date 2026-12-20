//! 屏幕共享的扩展（第 98 项）：缩略图（98-59）、画笔标注（98-61）。
//! 缩略图：共享者每 3 秒（摄像头每秒）拍一张小图，端到端加密发给同频道里没在看的人；卡片上显示，鼠标放上去放大。

use super::*;
use std::time::Instant;
use voc_proto::e2e::{BLOB_THUMB, FEATURE_THUMB};

/// 收到的缩略图多久没更新就不显示（共享者可能关了缩略图或断了）
const THUMB_STALE: Duration = Duration::from_secs(12);

#[derive(Default)]
pub(crate) struct ShareX {
    /// 别人的缩略图贴图：id → (收到的时刻, 贴图)
    thumb_tex: HashMap<u32, (Instant, egui::TextureHandle)>,
    /// 我自己最近发出的缩略图（自己的共享卡片上显示）
    my_thumb: Option<(Instant, egui::TextureHandle)>,
    /// 我共享的画面上别人画的标注、显示它们的覆盖层（第 98-61 项）
    pub my_board: Board,
    pub overlay: Option<crate::overlay::Overlay>,
    pub overlay_scene_dirty: bool,
}

impl App {
    /// 后台每帧：共享者把新拍的缩略图发出去
    pub(crate) fn thumbs_tick(&mut self) {
        let Some(sh) = &self.sharer else {
            self.sharex.my_thumb = None;
            return;
        };
        let Some(jpeg) = sh.thumb.lock().unwrap().take() else { return };
        let Screen::Main(s) = &self.screen else { return };
        let my_ch = s.me().and_then(|u| u.channel_id);
        let watching: Vec<u32> = self.voice.current_link().map(|l| l.watcher_ids()).unwrap_or_default();
        let to: Vec<u32> = s.users.iter().filter(|u| u.id != s.user_id && my_ch.is_some() && u.channel_id == my_ch && !watching.contains(&u.id)).map(|u| u.id).collect();
        if !to.is_empty() {
            if let Some(e2e) = &s.e2e {
                e2e.lock().unwrap().send_blob(&to, BLOB_THUMB, FEATURE_THUMB, &jpeg);
            }
        }
        if let Some(img) = crate::images::decode_thumb(&jpeg) {
            let t = self.egui_ctx.load_texture("thumb-me", img, egui::TextureOptions::LINEAR);
            self.sharex.my_thumb = Some((Instant::now(), t));
        }
    }

    /// 画界面前：每个在共享的人的缩略图贴图（收到新的就重新解码）
    pub(crate) fn thumbs_now(&mut self, ctx: &egui::Context) -> HashMap<u32, egui::TextureHandle> {
        let mut out = HashMap::new();
        let Screen::Main(s) = &self.screen else { return out };
        if self.demo.active {
            if let Some(t) = demo_thumb(ctx, &mut self.sharex) {
                out.insert(2, t);
            }
            return out;
        }
        if let Some((_, t)) = &self.sharex.my_thumb {
            out.insert(s.user_id, t.clone());
        }
        let Some(e2e) = &s.e2e else { return out };
        let fresh: Vec<(u32, Instant, Vec<u8>)> = {
            let e = e2e.lock().unwrap();
            e.thumbs.iter().filter(|(_, (_, at))| at.elapsed() < THUMB_STALE).map(|(id, (b, at))| (*id, *at, b.clone())).collect()
        };
        let sharing: std::collections::HashSet<u32> = s.users.iter().filter(|u| u.sharing.is_some()).map(|u| u.id).collect();
        self.sharex.thumb_tex.retain(|id, (at, _)| sharing.contains(id) && at.elapsed() < THUMB_STALE);
        for (id, at, bytes) in fresh {
            if !sharing.contains(&id) {
                continue;
            }
            let stale = self.sharex.thumb_tex.get(&id).is_none_or(|(t, _)| *t < at);
            if stale {
                if let Some(img) = crate::images::decode_thumb(&bytes) {
                    let t = ctx.load_texture(format!("thumb-{id}"), img, egui::TextureOptions::LINEAR);
                    self.sharex.thumb_tex.insert(id, (at, t));
                }
            }
        }
        for (id, (_, t)) in &self.sharex.thumb_tex {
            out.insert(*id, t.clone());
        }
        out
    }
}

/// 演示模式（截图用）：一张假的游戏画面缩略图
fn demo_thumb(ctx: &egui::Context, x: &mut ShareX) -> Option<egui::TextureHandle> {
    if let Some((_, t)) = &x.my_thumb {
        return Some(t.clone());
    }
    let (w, h) = (320usize, 180usize);
    let bgra: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let (px, py) = (i % w, i / w);
            let sky = py < 110;
            let (r, g, b) = if sky {
                (40 + py / 3, 70 + py / 2, 140 + py / 2)
            } else if (px as i32 - 200).abs() < 30 && py < 150 {
                (90, 80, 70)
            } else {
                (50 + (px * 7 % 30), 90 + (py % 20), 40)
            };
            [b as u8, g as u8, r as u8, 255]
        })
        .collect();
    let jpeg = crate::video::make_thumb(w, h, &bgra)?;
    let t = ctx.load_texture("thumb-demo", crate::images::decode_thumb(&jpeg)?, egui::TextureOptions::LINEAR);
    x.my_thumb = Some((Instant::now(), t.clone()));
    Some(t)
}

/// 共享卡片左边的缩略图：小图，鼠标放上去显示大图；返回点了没有
pub(crate) fn thumb_widget(ui: &mut egui::Ui, tex: &egui::TextureHandle) -> egui::Response {
    let size = tex.size_vec2();
    let w = 160.0;
    let h = (w * size.y / size.x.max(1.0)).min(120.0);
    let r = ui.add(egui::Image::new((tex.id(), egui::vec2(w, h))).corner_radius(egui::CornerRadius::same(8)).sense(egui::Sense::click()));
    r.on_hover_ui(|ui| {
        let big = 480.0;
        ui.add(egui::Image::new((tex.id(), egui::vec2(big, big * size.y / size.x.max(1.0)))).corner_radius(egui::CornerRadius::same(6)));
    })
}

// ------------------------------------------------------------ 画笔标注（第 98-61 项）

/// 本机自己画的笔（别人的按他的编号）
pub(crate) const ANNOT_ME: u32 = u32::MAX;
const MAX_STROKES: usize = 300;
const MAX_POINTS: usize = 4000;
/// 多久把正在画的这一笔发一段出去
const ANNOT_FLUSH: Duration = Duration::from_millis(50);
pub(crate) const TOOL_NAMES: [&str; 3] = [voc_i18n::tn!("画笔"), voc_i18n::tn!("箭头"), voc_i18n::tn!("激光笔")];

pub(crate) struct Stroke {
    pub by: u32,
    pub id: u32,
    pub tool: u8,
    pub color: u8,
    pub pts: Vec<[u16; 2]>,
    pub last: Instant,
}

/// 一个共享上的全部标注
#[derive(Default)]
pub(crate) struct Board {
    pub strokes: Vec<Stroke>,
}

impl Board {
    /// by 画了 a；owner = 共享者（他发的「清除」清掉全部，别人的只清他自己画的）
    pub fn apply(&mut self, by: u32, a: &voc_proto::e2e::Annot, owner: u32) {
        let now = Instant::now();
        if a.clear {
            if by == owner {
                self.strokes.clear();
            } else {
                self.strokes.retain(|s| s.by != by);
            }
            return;
        }
        match self.strokes.iter_mut().find(|s| s.by == by && s.id == a.stroke) {
            Some(s) => {
                if s.pts.len() < MAX_POINTS {
                    s.pts.extend(a.points.iter().take(MAX_POINTS - s.pts.len()));
                }
                s.last = now;
            }
            None => {
                self.strokes.push(Stroke { by, id: a.stroke, tool: a.tool.min(2), color: a.color, pts: a.points.clone(), last: now });
                if self.strokes.len() > MAX_STROKES {
                    self.strokes.remove(0);
                }
            }
        }
    }

    /// 淡出完的激光笔扔掉
    pub fn prune(&mut self) {
        let now = Instant::now();
        self.strokes.retain(|s| s.tool != 2 || crate::overlay::laser_alpha(s.last, now) > 0.0);
    }

    pub fn animating(&self) -> bool {
        let now = Instant::now();
        self.strokes.iter().any(|s| s.tool == 2 && crate::overlay::laser_alpha(s.last, now) > 0.0)
    }

    /// 给共享者屏幕上的覆盖层用
    pub fn scene(&self) -> crate::overlay::Scene {
        let strokes = self
            .strokes
            .iter()
            .map(|s| {
                let c = crate::theme::chosen_name_color_dark(s.color);
                crate::overlay::OStroke { tool: s.tool, rgb: [c.r(), c.g(), c.b()], pts: s.pts.iter().map(|p| (p[0] as f32 / 65535.0, p[1] as f32 / 65535.0)).collect(), last: s.last }
            })
            .collect();
        crate::overlay::Scene { strokes, ..Default::default() }
    }
}

/// 在画面上画出标注（观看者这边）
pub(crate) fn paint_board(p: &egui::Painter, img: egui::Rect, board: &Board) {
    let now = Instant::now();
    let k = (img.height() / 1080.0).clamp(0.5, 2.0);
    let at = |q: [u16; 2]| img.min + egui::vec2(q[0] as f32 / 65535.0 * img.width(), q[1] as f32 / 65535.0 * img.height());
    for s in &board.strokes {
        let alpha = if s.tool == 2 { crate::overlay::laser_alpha(s.last, now) } else { 0.9 };
        if alpha <= 0.0 || s.pts.is_empty() {
            continue;
        }
        let c = crate::theme::chosen_name_color_dark(s.color).gamma_multiply(alpha);
        let w = if s.tool == 2 { 8.0 } else { 6.0 } * k;
        let stroke = egui::Stroke::new(w, c);
        match s.tool {
            1 => {
                let (a, b) = (at(s.pts[0]), at(*s.pts.last().unwrap()));
                p.line_segment([a, b], stroke);
                let d = b - a;
                if d.length() > 1.0 {
                    let u = d.normalized();
                    let head = (36.0 * k).min(d.length() * 0.5);
                    for sgn in [1.0f32, -1.0] {
                        let h = egui::vec2(-u.x * 0.866 - sgn * u.y * 0.5, -u.y * 0.866 + sgn * u.x * 0.5) * head;
                        p.line_segment([b, b + h], stroke);
                    }
                }
            }
            _ => {
                let pts: Vec<egui::Pos2> = s.pts.iter().map(|q| at(*q)).collect();
                if pts.len() == 1 {
                    p.circle_filled(pts[0], w / 2.0, c);
                } else {
                    p.add(egui::Shape::line(pts.clone(), stroke));
                }
                if s.tool == 2 {
                    p.circle_filled(*pts.last().unwrap(), w * 1.2, egui::Color32::WHITE.gamma_multiply(alpha * 0.9));
                }
            }
        }
    }
}

/// 观看画面上的标注层：画出已有的标注；开着画笔时接住拖动、按 50 ms 一段发出去（放进 v.out.annots）
pub(crate) fn annot_layer(ui: &mut egui::Ui, img: egui::Rect, v: &mut Viewer, owner: u32) {
    v.annot.prune();
    paint_board(ui.painter(), img, &v.annot);
    if let Some(tool) = v.annot_tool {
        let r = ui.interact(img, ui.scope_id().with(("annot", owner)), egui::Sense::drag()).on_hover_cursor(egui::CursorIcon::Crosshair);
        let now = Instant::now();
        let norm = |p: egui::Pos2| [((p.x - img.min.x) / img.width()).clamp(0.0, 1.0), ((p.y - img.min.y) / img.height()).clamp(0.0, 1.0)].map(|f| (f * 65535.0) as u16);
        if r.drag_started() {
            v.annot_next = v.annot_next.wrapping_add(1);
            v.annot_cur = Some((v.annot_next, Vec::new(), now));
        }
        if let (Some(pos), Some((id, pend, _))) = (r.interact_pointer_pos(), v.annot_cur.as_mut()) {
            let q = norm(pos);
            if pend.last() != Some(&q) {
                pend.push(q);
                let a = voc_proto::e2e::Annot { share: owner, stroke: *id, tool, color: v.info.my_color, points: vec![q], clear: false };
                v.annot.apply(ANNOT_ME, &a, owner);
            }
        }
        let stopped = r.drag_stopped();
        if let Some((id, pend, at)) = v.annot_cur.as_mut() {
            if !pend.is_empty() && (stopped || at.elapsed() >= ANNOT_FLUSH) {
                let points = std::mem::take(pend);
                v.out.annots.push(voc_proto::e2e::Annot { share: owner, stroke: *id, tool, color: v.info.my_color, points, clear: false });
                *at = now;
            }
        }
        if stopped {
            v.annot_cur = None;
        }
    }
    if v.annot.animating() {
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }
}

/// 观看窗口标题栏上的标注菜单
pub(crate) fn annot_menu(ui: &mut egui::Ui, v: &mut Viewer, owner: u32) {
    let on = v.annot_tool.is_some();
    let label = crate::icons::image(ui.ctx(), crate::icons::Icon::Pen, 18.0, if on { crate::theme::ACCENT_HOVER() } else { crate::theme::TEXT_DIM() });
    ui.menu_button(label, |ui| {
        ui.set_min_width(200.0);
        ui.label(egui::RichText::new(voc_i18n::tr("在画面上画标注（大家都看得到）")).size(12.0).color(crate::theme::TEXT_DIM()));
        if ui.selectable_label(!on, voc_i18n::tr("不画")).clicked() {
            v.annot_tool = None;
            ui.close();
        }
        for (i, n) in TOOL_NAMES.iter().enumerate() {
            if ui.selectable_label(v.annot_tool == Some(i as u8), voc_i18n::tr(n)).clicked() {
                v.annot_tool = Some(i as u8);
                ui.close();
            }
        }
        ui.separator();
        if ui.button(voc_i18n::tr("清除我画的")).clicked() {
            let a = voc_proto::e2e::Annot { share: owner, clear: true, ..Default::default() };
            v.annot.apply(ANNOT_ME, &a, owner);
            v.out.annots.push(a);
            ui.close();
        }
    })
    .response
    .on_hover_text(voc_i18n::tr("画标注：画笔、箭头、激光笔"));
}

impl App {
    /// 共享者：收到的标注画到自己屏幕的覆盖层上（不会录进共享画面）
    pub(crate) fn annot_tick(&mut self) {
        let Some(sh) = &self.sharer else {
            self.sharex.overlay = None;
            self.sharex.my_board = Board::default();
            self.sharex.overlay_scene_dirty = false;
            return;
        };
        if sh.cfg.camera.is_some() {
            self.sharex.overlay = None;
            return;
        }
        let area = sh.area.clone();
        if !sh.cfg.annot && !self.sharex.my_board.strokes.is_empty() {
            self.sharex.my_board = Board::default();
            self.sharex.overlay_scene_dirty = true;
        }
        self.sharex.my_board.prune();
        let has = !self.sharex.my_board.strokes.is_empty() || self.rc_overlay_needed();
        if has && self.sharex.overlay.is_none() {
            self.sharex.overlay = Some(crate::overlay::Overlay::start(area));
            self.sharex.overlay_scene_dirty = true;
        }
        if let Some(o) = &self.sharex.overlay {
            if self.sharex.overlay_scene_dirty || self.sharex.my_board.animating() {
                let mut sc = self.sharex.my_board.scene();
                self.rc_decorate(&mut sc);
                o.set(sc);
                self.sharex.overlay_scene_dirty = false;
            }
        }
    }

    /// 收到别人画的一段：画在我的共享上，或我在看的那个共享上
    pub(crate) fn on_annot(&mut self, from: u32, a: voc_proto::e2e::Annot, me: u32) {
        if a.share == me {
            if self.sharer.as_ref().is_some_and(|s| s.cfg.annot) {
                self.sharex.my_board.apply(from, &a, me);
                self.sharex.overlay_scene_dirty = true;
            }
        } else if let Some(v) = self.views.get(&a.share) {
            v.lock().unwrap().annot.apply(from, &a, a.share);
        }
    }

    /// 共享者一键清除自己屏幕上的全部标注（也告诉观看者）
    pub(crate) fn clear_my_annots(&mut self) {
        self.sharex.my_board.strokes.clear();
        self.sharex.overlay_scene_dirty = true;
        let Screen::Main(s) = &self.screen else { return };
        let a = voc_proto::e2e::Annot { share: s.user_id, clear: true, ..Default::default() };
        let to: Vec<u32> = s.users.iter().map(|u| u.id).filter(|i| *i != s.user_id).collect();
        if let Some(e2e) = &s.e2e {
            e2e.lock().unwrap().send_blob(&to, voc_proto::e2e::BLOB_ANNOT, voc_proto::e2e::FEATURE_ANNOT, &serde_json::to_vec(&a).unwrap_or_default());
        }
    }
}

#[cfg(test)]
mod annot_tests {
    use super::*;
    use voc_proto::e2e::Annot;

    #[test]
    fn board_strokes_and_clears() {
        let mut b = Board::default();
        let seg = |by_stroke: u32, pts: Vec<[u16; 2]>| Annot { share: 1, stroke: by_stroke, tool: 0, color: 3, points: pts, clear: false };
        b.apply(2, &seg(1, vec![[0, 0], [10, 10]]), 1);
        b.apply(2, &seg(1, vec![[20, 20]]), 1);
        b.apply(3, &seg(1, vec![[5, 5]]), 1);
        assert_eq!(b.strokes.len(), 2);
        assert_eq!(b.strokes[0].pts.len(), 3, "segments of one stroke are joined");
        // 观看者只能清自己的
        b.apply(3, &Annot { share: 1, clear: true, ..Default::default() }, 1);
        assert_eq!(b.strokes.len(), 1);
        // 共享者清全部
        b.apply(1, &Annot { share: 1, clear: true, ..Default::default() }, 1);
        assert!(b.strokes.is_empty());
        // 上限
        for i in 0..(MAX_STROKES as u32 + 5) {
            b.apply(2, &seg(i, vec![[1, 1]]), 1);
        }
        assert_eq!(b.strokes.len(), MAX_STROKES);
    }
}
