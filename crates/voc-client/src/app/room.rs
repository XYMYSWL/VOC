//! 中间那一块（第 110 项，布局甲第三稿）：频道里的人（卡片 / 列表）、看共享的大画面、没进频道时的页面、
//! 断线和麦克风没声音的提示。

use super::shell::{paint_stack, Cx, Geo, Pop};
use super::*;
use crate::icons::{Icon, Slot, Tint};
use crate::theme::{self as th, BoldText, Speak};
use eframe::egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Rect, RichText, Sense, Stroke, UiBuilder, Vec2};
use voc_i18n::tr;

/// 缩略图上那条字的底色
const COVER: Color32 = Color32::from_rgba_premultiplied(10, 11, 14, 210);

/// 卡片排成几列、每格多大
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fit {
    pub cols: usize,
    pub w: f32,
    pub h: f32,
}

/// n 个格子放进 w×h（第 110-D-25 条）：试每种列数，取格子最大的；最大 460×360，不会太扁也不会太高。
/// 放不下（小于 100×76）返回 None，改用列表
pub(crate) fn fit(n: usize, w: f32, h: f32, gap: f32, min_cols: usize) -> Option<Fit> {
    if n == 0 {
        return None;
    }
    let one = (w - gap * (n as f32 - 1.0)) / n as f32;
    // 两三个人时排成一行
    let from = if n == 2 && one >= 190.0 || n == 3 && one >= 270.0 { n } else { min_cols.max(1) };
    let mut best: Option<(f32, Fit)> = None;
    for c in from..=n.max(from) {
        let rows = n.div_ceil(c) as f32;
        let mut tw = ((w - gap * (c as f32 - 1.0)) / c as f32).min(460.0);
        let th = ((h - gap * (rows - 1.0)) / rows).min(360.0).min(tw * 1.15);
        tw = tw.min(th * 1.8);
        if tw < 100.0 || th < 76.0 {
            continue;
        }
        // 有共享画面时格子要接近方的（两格拼起来才是 16:9）
        let score = tw.min(th * if min_cols > 1 { 0.95 } else { 1.15 }) + c as f32 * 1e-3;
        if best.is_none_or(|(b, _)| score > b) {
            best = Some((score, Fit { cols: c, w: tw.floor(), h: th.floor() }));
        }
    }
    best.map(|(_, f)| f)
}

/// 排成一行一行：共享画面占两格，先放共享、再用人补满，免得行尾留洞。wide = 占两格的，single = 占一格的
pub(crate) fn arrange(wide: usize, single: usize, cols: usize) -> Vec<Vec<(bool, usize)>> {
    let (mut wi, mut si) = (0, 0);
    let mut rows = Vec::new();
    while wi < wide || si < single {
        let mut left = cols.max(1);
        let mut row = Vec::new();
        while left > 0 {
            if wi < wide && left >= 2 {
                row.push((true, wi));
                wi += 1;
                left -= 2;
            } else if si < single {
                row.push((false, si));
                si += 1;
                left -= 1;
            } else {
                break;
            }
        }
        if row.is_empty() {
            // 只有一列又全是共享：各占一行
            row.push((true, wi));
            wi += 1;
        }
        rows.push(row);
    }
    rows
}

/// 频道里的一个人，画卡片要用的
#[derive(Clone)]
struct Person {
    id: u32,
    name: String,
    me: bool,
    speaking: bool,
    muted: bool,
    deaf: bool,
    /// 在共享什么：「屏幕 / 窗口 / 摄像头」那句说明；None = 没在共享
    share: Option<String>,
    camera: bool,
    share_audio: bool,
    music: Option<String>,
    commander: bool,
    changed: bool,
    shown: profile::Shown,
    /// 信号：几格、差的时候写的延迟
    signal: Option<(u8, Option<String>)>,
}

impl App {
    /// 正在看的共享还在不在：人停了、弹成独立窗口了就回到房间；刚开始看的放上来
    pub(crate) fn fix_stage(&mut self, _s: &Session, cx: &Cx) {
        let usable = |id: u32| self.views.get(&id).is_some_and(|v| v.try_lock().map_or(true, |v| !v.popped));
        if !self.stage.is_some_and(usable) {
            let mut ids: Vec<u32> = self.views.keys().copied().filter(|id| usable(*id)).collect();
            ids.sort();
            self.stage = ids.last().copied().filter(|_| cx.ch.is_some());
        }
        if self.stage.is_none() {
            self.side_open_watch = false;
        }
    }

    /// 不看中间这个共享了，回到房间
    pub(crate) fn stage_off(&mut self, _s: &Session) {
        if let Some(v) = self.stage.take().and_then(|id| self.views.get(&id)) {
            v.lock().unwrap().out.close = true;
        }
    }

    /// 看某人的共享（原来中间在看别人的就换掉；独立窗口里的不受影响）
    pub(crate) fn watch_on(&mut self, s: &Session, id: u32) {
        for (other, v) in &self.views {
            let mut v = v.lock().unwrap();
            if *other != id && !v.popped {
                v.out.close = true;
            }
        }
        if !self.views.contains_key(&id) {
            self.watch(s, id, true);
        }
        self.stage = Some(id);
        self.pop = None;
    }

    // ============================================================ 中间

    pub(crate) fn stage(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, a: &mut super::shell::Acts, g: &Geo) {
        let Some(ch) = cx.ch.and_then(|c| s.channels.iter().find(|x| x.id == c).cloned()) else {
            return self.no_room(ui, s, cx, a, g);
        };
        let people = self.people(s, cx, &ch);
        if let Some(id) = self.stage {
            if self.fullscreen != Some(id) {
                self.stage_share(ui, s, cx, a, g, id, &people);
            }
            return;
        }
        let r = ui.max_rect();
        let mut y = r.top();
        // ---- 标题行：频道名、人数、卡片 / 列表
        let head = Rect::from_min_size(r.min, vec2(r.width(), if g.narrow { 50.0 } else { 56.0 }));
        let mut c = ui.new_child(UiBuilder::new().max_rect(head.shrink2(vec2(if g.narrow { 6.0 } else { 20.0 }, 0.0))).id_salt("room_head").layout(Layout::left_to_right(Align::Center)));
        if g.narrow && th::icon_button_sized(&mut c, Icon::Menu, tr("频道"), th::Tone::Normal, 40.0, 20.0).clicked() {
            self.drawer = true;
        }
        let room = c.available_width() - 130.0;
        let tg = th::truncated(c.painter(), &ch.name, th::bold(th::H3), th::TEXT(), room);
        c.add(egui::Label::new(tg).selectable(false));
        c.add_space(4.0);
        c.label(RichText::new(tr!("{0} 人", "0" => people.len())).size(th::SMALL).color(th::TEXT_FAINT()));
        // 窄窗口只有列表，不用换
        c.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if g.narrow {
                return;
            }
            let list = self.cfg.room_list;
            let (icon, tip) = if list { (Icon::Grid, tr("换成卡片")) } else { (Icon::List, tr("换成列表：一行一个人，还能直接调音量")) };
            if th::icon_button_sized(ui, icon, tip, th::Tone::Normal, 36.0, 19.0).clicked() {
                self.cfg.room_list = !list;
            }
        });
        y += head.height();
        y = self.banners(ui, cx, a, r, y, g);
        // ---- 人
        let pad = if g.narrow { 12.0 } else { 20.0 };
        let gap = if g.narrow { 8.0 } else { 12.0 };
        let area = Rect::from_min_max(pos2(r.left() + pad, y), pos2(r.right() - pad, r.bottom() - if g.narrow { 12.0 } else { 16.0 }));
        let wide: Vec<&Person> = people.iter().filter(|p| p.share.is_some() && !p.me).collect();
        let single: Vec<&Person> = people.iter().filter(|p| p.share.is_none() || p.me).collect();
        let cells = people.len() + wide.len();
        let f = if self.cfg.room_list || g.narrow && people.len() > 1 { None } else { fit(cells, area.width(), area.height(), gap, if wide.is_empty() { 1 } else { 2 }) };
        let mut c = ui.new_child(UiBuilder::new().max_rect(area).id_salt("room_body"));
        c.set_clip_rect(area.expand(8.0).intersect(ui.clip_rect()));
        if !cx.live() {
            c.disable();
            c.multiply_opacity(0.7);
        }
        match f {
            Some(f) => {
                let rows = arrange(wide.len(), single.len(), f.cols);
                let total = rows.len() as f32 * (f.h + gap) - gap;
                let mut ty = area.top() + ((area.height() - total) / 2.0).max(0.0);
                for row in &rows {
                    let used: f32 = row.iter().map(|(w, _)| if *w { f.w * 2.0 + gap } else { f.w }).sum::<f32>() + gap * (row.len() as f32 - 1.0);
                    let mut x = area.center().x - used / 2.0;
                    for (w, i) in row {
                        let p = if *w { wide[*i] } else { single[*i] };
                        let tw = if *w { (f.w * 2.0 + gap).min(area.width()) } else { f.w };
                        let r = Rect::from_min_size(pos2(x.max(area.left()).round(), ty.round()), vec2(tw, f.h));
                        if *w {
                            self.share_tile(&mut c, s, cx, p, r);
                        } else {
                            self.tile(&mut c, cx, p, r);
                        }
                        x += tw + gap;
                    }
                    ty += f.h + gap;
                }
            }
            None => self.room_list(&mut c, s, cx, &people, g),
        }
        if people.iter().any(|p| p.speaking) {
            // 游戏模式（第 98-22 项）：说话动画降到每秒约 3 帧，少占显卡
            ui.ctx().request_repaint_after(Duration::from_millis(if self.game_mode { 300 } else { 80 }));
        }
    }

    /// 频道里的人，自己排最后（第 110-D-32 条）
    fn people(&self, s: &Session, cx: &Cx, ch: &ChannelInfo) -> Vec<Person> {
        let mut v: Vec<Person> = s
            .users
            .iter()
            .filter(|u| u.channel_id == Some(ch.id))
            .map(|u| {
                let me = u.id == cx.me;
                let desc = u.sharing.as_deref().map(video::localize_desc);
                // 伴奏名是端到端发来的（服务器只知道在放伴奏）；自己的直接用本地的；旧版本是占位的「伴奏」
                let music = u.music.as_ref().map(|m| {
                    let real = if me {
                        self.music.as_ref().map(|m| m.name.clone())
                    } else {
                        s.e2e.as_ref().and_then(|e| e.lock().unwrap().profiles.get(&u.id).and_then(|p| p.music.clone()))
                    };
                    real.unwrap_or_else(|| voc_i18n::tr_dyn(m).to_string())
                });
                Person {
                    id: u.id,
                    name: u.name.clone(),
                    me,
                    speaking: cx.speaking.contains(&u.id),
                    muted: if me { self.settings.muted.load(Ordering::Relaxed) } else { u.muted },
                    deaf: if me { self.settings.deafened.load(Ordering::Relaxed) } else { u.deafened },
                    camera: desc.as_deref().is_some_and(video::is_camera),
                    share: desc,
                    share_audio: u.share_audio,
                    music,
                    commander: ch.commander == Some(u.id),
                    changed: !me && cx.changed(u.id),
                    shown: cx.faces.shown(u.id),
                    signal: (!me).then(|| self.signal(cx, u.id)).flatten(),
                }
            })
            .collect();
        v.sort_by_key(|p| p.me);
        v
    }

    /// 这个人的信号：几格；差的时候写出延迟（平时不写数字，鼠标放上去和名片里才有）
    fn signal(&self, cx: &Cx, id: u32) -> Option<(u8, Option<String>)> {
        let q = cx.direct.get(&id);
        let via = cx.via(id);
        let rtt = match (via, q) {
            (Some(r), _) => r.ms,
            (None, Some(q)) if cx.alloc_voice.contains(&id) => q.rtt_ms,
            _ => cx.ping,
        };
        let (loss, jitter) = cx.signals.get(&id).copied().unwrap_or((q.map_or(0.0, |q| q.loss_pct as f32), 0.0));
        let unstable = jitter >= 60.0 || via.is_none() && cx.alloc_voice.contains(&id) && q.is_some_and(|q| q.unstable);
        let lv = th::signal_level(rtt, loss, unstable);
        Some((lv, (lv < 2 && rtt > 0).then(|| if loss >= 3.0 { tr!("丢包 {0}%", "0" => loss.round() as u32) } else { format!("{rtt} ms") })))
    }

    /// 人的悬停提示：状态、在做什么、线路
    fn person_tip(&self, cx: &Cx, p: &Person) -> String {
        let mut t = Vec::new();
        if let Some(h) = App::status_hover(&p.shown) {
            t.push(h);
        }
        if p.deaf {
            t.push(tr("静音中（听不到别人）").into());
        } else if p.muted {
            t.push(tr("闭麦中").into());
        }
        if p.commander {
            t.push(tr("指挥：他说话时，其他人的声音会自动变小（每个人可以在 设置 → 音频 里调或关掉）").into());
        }
        if let Some(d) = &p.share {
            t.push(tr!("共享中 {desc}", "desc" => d));
        }
        if !p.me {
            t.push(self.route_line(cx, p.id).1);
            t.push(tr("点一下看名片：调音量、私聊、线路；滚轮也能调他的音量").into());
        } else {
            t.push(tr!("到服务器 {ping} ms", "ping" => cx.ping));
        }
        t.join("\n")
    }

    /// 和他之间的语音走哪条线路：图标、一句话
    pub(crate) fn route_line(&self, cx: &Cx, id: u32) -> (Icon, String) {
        match (cx.via(id), cx.direct.get(&id)) {
            (Some(r), _) => (Icon::Relay, tr!("经 {0} 中转，{1} ms", "0" => cx.name_of(r.via), "1" => r.ms)),
            (None, Some(q)) if cx.alloc_voice.contains(&id) && !q.unstable => (Icon::Direct, tr!("直连，{0} ms，丢包 {1}%", "0" => q.rtt_ms, "1" => q.loss_pct)),
            _ => (Icon::Server, if cx.ping > 0 { tr!("经服务器，到服务器 {0} ms", "0" => cx.ping) } else { tr("经服务器").to_string() }),
        }
    }

    /// 滚轮在某人身上：调他的音量（第 80 项），调完一会儿在卡片上写出百分比
    fn wheel_volume(&mut self, ui: &egui::Ui, rect: Rect, p: &Person) -> Option<f32> {
        if p.me {
            return None;
        }
        let now = ui.input(|i| i.time);
        let key = egui::Id::unique(("wheel_vol", p.id));
        if ui.rect_contains_pointer(rect) {
            let scroll: f32 = ui.input(|i| i.events.iter().filter_map(|e| if let egui::Event::MouseWheel { delta, .. } = e { Some(delta.y) } else { None }).sum());
            if scroll != 0.0 {
                let mut m = self.mixer.lock().unwrap();
                let mut v = th::pos_to_gain(th::gain_to_pos(m.volume(p.id)) + if scroll > 0.0 { 0.025 } else { -0.025 });
                if (v - 1.0).abs() < 0.04 {
                    v = 1.0;
                }
                m.set_volume(p.id, v);
                ui.ctx().data_mut(|d| d.insert_temp(key, now));
                ui.ctx().request_repaint_after(Duration::from_millis(1300));
            }
            // 滚轮在卡片上用来调音量，不再滚动整个列表
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
        }
        let at: Option<f64> = ui.ctx().data(|d| d.get_temp(key));
        at.filter(|t| now - t < 1.2).map(|_| self.mixer.lock().unwrap().volume(p.id))
    }

    // ============================================================ 卡片

    /// 一个人的卡片。说话的样子跟主题走：头像外一圈、光晕、反白、整块变色、名牌变色、电平灯
    fn tile(&mut self, ui: &mut egui::Ui, cx: &Cx, q: &Person, r: Rect) {
        let resp = ui.interact(r, ui.scope_id().with(("tile", q.id)), Sense::click());
        let vol = self.wheel_volume(ui, r, q);
        let open = self.pop.is_some_and(|x| x.0 == Pop::Card(q.id));
        let sh = th::shape();
        let speak = sh.speak;
        let small = r.height() < 152.0;
        let on = q.speaking;
        let flood = on && speak == Speak::Flood;
        let p = ui.painter().clone();
        let p = &p;
        let mut fill = if flood { th::SPEAK() } else { th::PANEL() };
        if (resp.hovered() || open) && !flood {
            fill = th::mix(fill, th::RAISED(), 0.45);
        }
        th::paint_card(p, r, fill);
        if on && matches!(speak, Speak::Invert | Speak::Plate) {
            p.rect_stroke(r, th::r_card(), Stroke::new(2.0, th::SPEAK()), egui::StrokeKind::Inside);
        }
        let (fg, dim) = if flood { (Color32::WHITE, Color32::WHITE) } else { (th::TEXT(), th::TEXT_FAINT()) };
        // ---- 下面留多高：名牌 / 电平灯 / 「在放 XX」
        let plate_h = if speak == Speak::Plate { if small { 28.0 } else { 36.0 } } else { 0.0 };
        let vu = speak == Speak::Vu && !small;
        let line = (!small).then(|| {
            if q.me && q.share.is_some() {
                let n = self.voice.current_link().map_or(if self.demo.active { 2 } else { 0 }, |l| l.watcher_ids().len());
                let t = if q.camera { tr!("开着摄像头，{0} 人看", "0" => n) } else { tr!("在共享，{0} 人看", "0" => n) };
                Some((Icon::Screen, t, th::ACCENT_TEXT()))
            } else {
                q.music.as_ref().map(|m| (Icon::Music, if q.me { tr!("你在放 {0}", "0" => m) } else { tr!("在放 {0}", "0" => m) }, th::TEXT_DIM()))
            }
        });
        let line = line.flatten();
        let mut foot = plate_h + if vu { 22.0 } else { 0.0 };
        if line.is_some() {
            foot += 24.0;
        }
        // ---- 头像 + 名字，在剩下的地方居中
        let size = (r.width() * 0.56).min(r.height() * if small { 0.45 } else { 0.4 }).clamp(34.0, 128.0).round();
        let name_h = if plate_h > 0.0 { 0.0 } else { 22.0 };
        let gap = if plate_h > 0.0 { 0.0 } else if small { 8.0 } else { 14.0 };
        let body = r.height() - foot;
        let top = r.top() + ((body - size - gap - name_h) / 2.0).max(8.0);
        let ava = Rect::from_min_size(pos2((r.center().x - size / 2.0).round(), top.round()), Vec2::splat(size));
        if on {
            match speak {
                Speak::Ring => th::paint_ring(p, ava, 4.0, 3.0, th::SPEAK()),
                Speak::Halo => {
                    th::paint_ring(p, ava, 7.0, 6.0, th::SPEAK_SOFT());
                    th::paint_ring(p, ava, 4.0, 3.0, th::SPEAK());
                }
                Speak::Vu => th::paint_ring(p, ava, 3.0, 2.5, th::SPEAK()),
                _ => {}
            }
        }
        let face = cx.faces.face(q.id);
        th::paint_avatar(p, ava, &q.name, &face, on && speak == Speak::Invert);
        th::paint_badge(p, ava, face.status, fill);
        // ---- 名字、称号、闭麦 / 静音
        let ny = if plate_h > 0.0 { r.bottom() - plate_h / 2.0 } else { ava.bottom() + gap + name_h / 2.0 };
        let plate_on = on && plate_h > 0.0;
        if plate_h > 0.0 {
            let pr = Rect::from_min_max(pos2(r.left(), r.bottom() - plate_h), r.max);
            let c = th::r_card();
            let inner = if plate_on { pr.shrink2(vec2(2.0, 0.0)).with_max_y(pr.bottom() - 2.0) } else { pr.shrink2(vec2(1.0, 0.0)).with_max_y(pr.bottom() - 1.0) };
            p.rect_filled(inner, CornerRadius { nw: 0, ne: 0, sw: c.sw.saturating_sub(1), se: c.se.saturating_sub(1) }, if plate_on { th::ACCENT() } else { th::PLATE() });
        }
        let name_col = if plate_on {
            th::ON()
        } else if flood {
            Color32::WHITE
        } else {
            q.shown.color.map(th::chosen_name_color).unwrap_or(fg)
        };
        let title = if small {
            None
        } else if q.commander {
            Some(tr("指挥").to_string())
        } else {
            q.shown.title.clone().or_else(|| q.me.then(|| tr("我").to_string()))
        };
        let title_col = if plate_on { th::ON() } else if flood { Color32::WHITE } else { th::TEXT_FAINT() };
        let mut icons: Vec<(Icon, Color32)> = Vec::new();
        let bad = if plate_on || flood { name_col } else { th::RED() };
        if small && q.music.is_some() {
            icons.push((Icon::Music, if plate_on || flood { name_col } else { th::TEXT_DIM() }));
        }
        if small && q.me && q.share.is_some() {
            icons.push((Icon::Screen, if plate_on || flood { name_col } else { th::TEXT_DIM() }));
        }
        if q.deaf {
            icons.push((Icon::HeadphonesOff, bad));
        } else if q.muted {
            icons.push((Icon::MicOff, bad));
        }
        let iw = icons.len() as f32 * 21.0;
        let room = r.width() - 20.0 - iw;
        let tg = title.map(|t| th::truncated(p, &t, th::regular(th::SMALL), title_col, room * 0.45));
        let tw = tg.as_ref().map_or(0.0, |g| g.size().x + 6.0);
        let ng = th::truncated(p, &q.name, th::bold(if small { th::BODY } else { th::H3 }), name_col, (room - tw).max(24.0));
        let mut x = r.center().x - (ng.size().x + tw + iw) / 2.0;
        p.galley(pos2(x, ny - ng.size().y / 2.0), ng.clone(), name_col);
        x += ng.size().x;
        if let Some(g) = tg {
            p.galley(pos2(x + 6.0, ny - g.size().y / 2.0 + 1.0), g, title_col);
            x += tw;
        }
        for (i, c) in icons {
            crate::icons::paint(p, Rect::from_center_size(pos2(x + 12.0, ny), Vec2::splat(16.0)), i, c);
            x += 21.0;
        }
        // ---- 「在放 XX」「在共享，2 人看」
        if let Some((icon, t, col)) = line {
            let col = if flood { Color32::WHITE } else { col };
            let g = th::truncated(p, &t, th::regular(th::SMALL), col, r.width() - 44.0);
            let ly = r.bottom() - plate_h - if vu { 34.0 } else { 20.0 };
            let x = r.center().x - (g.size().x + 20.0) / 2.0;
            crate::icons::paint(p, Rect::from_center_size(pos2(x + 7.0, ly), Vec2::splat(15.0)), icon, col);
            p.galley(pos2(x + 20.0, ly - g.size().y / 2.0), g, col);
        }
        if vu {
            th::paint_vu(p, Rect::from_min_max(pos2(r.left() + 12.0, r.bottom() - 20.0), pos2(r.right() - 12.0, r.bottom() - 12.0)), on);
        }
        // ---- 左上角：正在说话的音浪；身份变了的警告
        if q.changed {
            self.changed_mark(ui, p, r.left_top() + vec2(20.0, 19.0), q);
        } else if on && !vu {
            th::paint_bars(p, r.left_top() + vec2(12.0, 19.0), if flood { Color32::WHITE } else { th::SPEAK() }, true);
        }
        // ---- 右上角：信号；刚用滚轮调过音量时写百分比
        if let Some(v) = vol {
            let g = p.layout_no_wrap(tr!("音量 {0}%", "0" => (v * 100.0).round() as u32), th::bold(th::SMALL), fg);
            p.galley(pos2(r.right() - 12.0 - g.size().x, r.top() + 19.0 - g.size().y / 2.0), g, fg);
        } else if let Some((lv, t)) = &q.signal {
            let warn = *lv < 2;
            let col = if flood { Color32::WHITE } else if warn { th::YELLOW() } else { dim };
            th::paint_sig(p, pos2(r.right() - 12.0, r.top() + 19.0), *lv, col);
            if let (Some(t), false) = (t, small) {
                let g = p.layout_no_wrap(t.clone(), th::num(th::SMALL), col);
                p.galley(pos2(r.right() - 12.0 - th::SIG_W - 7.0 - g.size().x, r.top() + 19.0 - g.size().y / 2.0), g, col);
            }
        }
        th::focus_ring(ui, &resp, r, th::r_card());
        self.person_click(ui, cx, q, r, resp);
    }

    /// 点卡片 / 名字：弹出名片；悬停看详情
    fn person_click(&mut self, ui: &mut egui::Ui, cx: &Cx, q: &Person, r: Rect, resp: egui::Response) {
        let clicked = resp.clicked() || resp.secondary_clicked();
        if self.pop.is_none() && ui.is_enabled() {
            resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(self.person_tip(cx, q));
        }
        if clicked {
            self.toggle_pop(Pop::Card(q.id), r);
        }
    }

    /// 身份变了（第 103 项）：点一下核对安全码
    fn changed_mark(&mut self, ui: &mut egui::Ui, p: &egui::Painter, c: egui::Pos2, q: &Person) {
        let r = Rect::from_center_size(c, Vec2::splat(26.0));
        let resp = ui.interact(r, ui.scope_id().with(("changed", q.id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        p.circle_filled(c, 13.0, if resp.hovered() { th::mix(th::RED_SOFT(), th::RED(), 0.2) } else { th::RED_SOFT() });
        crate::icons::paint(p, r.shrink(5.0), Icon::Warn, th::RED());
        if resp.on_hover_text(tr("加密身份变了（可能换了设备，也可能有人冒充），已暂停加密通信。点这里核对安全码。")).clicked() {
            self.verify_id = Some(q.id);
        }
    }

    /// 别人在共享：缩略图占两格，下面一条写是谁、「观看」
    fn share_tile(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, q: &Person, r: Rect) {
        let resp = ui.interact(r, ui.scope_id().with(("share_tile", q.id)), Sense::click());
        let p = ui.painter().clone();
        let p = &p;
        let rad = th::r_card();
        p.rect_filled(r, rad, Color32::BLACK);
        let bar_h = 58.0;
        match cx.thumbs.get(&q.id) {
            Some(t) => cover(p, t, r, rad),
            None => {
                // 还没收到缩略图：一个大图标
                let c = pos2(r.center().x, r.top() + (r.height() - bar_h) / 2.0);
                crate::icons::paint_with(p, Rect::from_center_size(c, Vec2::splat(44.0)), if q.camera { Icon::Camera } else { Icon::Screen }, Tint::Fixed(Color32::from_white_alpha(110)), Slot::Inline);
            }
        }
        let b = Rect::from_min_max(pos2(r.left(), r.bottom() - bar_h), r.max);
        p.rect_filled(b, CornerRadius { nw: 0, ne: 0, ..rad }, COVER);
        if q.speaking {
            p.rect_stroke(r, rad, Stroke::new(3.0, th::SPEAK()), egui::StrokeKind::Inside);
        }
        let a = Rect::from_center_size(pos2(b.left() + 30.0, b.center().y), Vec2::splat(36.0));
        let face = cx.faces.face(q.id);
        th::paint_avatar(p, a, &q.name, &face, false);
        th::paint_badge(p, a, face.status, Color32::from_rgb(0x1A, 0x1C, 0x20));
        // 右边「观看」
        let blocked = q.share.as_deref().is_some_and(video::av1_only) && !video::can_decode_av1();
        let label = tr("观看");
        let lg = p.layout_no_wrap(label.to_string(), th::bold(th::BODY), Color32::PLACEHOLDER);
        let bw = lg.size().x + 34.0;
        let btn = Rect::from_center_size(pos2(b.right() - 12.0 - bw / 2.0, b.center().y), vec2(bw, 36.0));
        let mut watch = false;
        if !blocked {
            let br = ui.interact(btn, ui.scope_id().with(("watch", q.id)), Sense::click());
            p.rect_filled(btn, th::r_btn(), if br.hovered() { th::mix(th::ACCENT(), Color32::WHITE, 0.12) } else { th::ACCENT() });
            p.text(btn.center(), Align2::CENTER_CENTER, label, th::bold(th::BODY), th::ON());
            th::focus_ring(ui, &br, btn, th::r_btn());
            watch = br.clicked();
        }
        let x = a.right() + 11.0;
        let w = if blocked { b.right() - 12.0 } else { btn.left() - 10.0 } - x;
        let mic = if q.deaf { Some(Icon::HeadphonesOff) } else if q.muted { Some(Icon::MicOff) } else { None };
        let ng = th::truncated(p, &q.name, th::bold(th::BODY), Color32::WHITE, w - if mic.is_some() { 22.0 } else { 0.0 });
        let nw = ng.size().x;
        let nh = ng.size().y;
        p.galley(pos2(x, b.center().y - nh - 0.5), ng, Color32::WHITE);
        if let Some(i) = mic {
            crate::icons::paint_with(p, Rect::from_center_size(pos2(x + nw + 13.0, b.center().y - nh / 2.0), Vec2::splat(15.0)), i, Tint::Fixed(Color32::from_rgb(0xFF, 0x9C, 0x98)), Slot::Inline);
        }
        let kind = if blocked {
            tr("你看不了：对方强制 AV1，这台电脑解不了").to_string()
        } else {
            match (q.camera, q.share_audio) {
                (true, _) => tr("开着摄像头").to_string(),
                (false, true) => tr("在共享屏幕，带声音").to_string(),
                (false, false) => tr("在共享屏幕").to_string(),
            }
        };
        let col = if blocked { Color32::from_rgb(0xFF, 0xC9, 0x5C) } else { Color32::from_rgb(0xD3, 0xD7, 0xDC) };
        let kg = th::truncated(p, &kind, th::regular(th::SMALL), col, w);
        p.galley(pos2(x, b.center().y + 1.5), kg, col);
        if q.changed {
            self.changed_mark(ui, p, r.left_top() + vec2(20.0, 20.0), q);
        } else if q.speaking {
            let pill = Rect::from_min_size(r.left_top() + vec2(10.0, 10.0), vec2(40.0, 24.0));
            p.rect_filled(pill, CornerRadius::same(12), COVER);
            th::paint_bars(p, pos2(pill.left() + 8.0, pill.center().y), Color32::WHITE, true);
        }
        // 右上角信号（只在差的时候写）
        if let Some((lv, Some(t))) = &q.signal {
            let g = p.layout_no_wrap(t.clone(), th::num(th::SMALL), Color32::from_rgb(0xFF, 0xC9, 0x5C));
            let pill = Rect::from_min_max(pos2(r.right() - 10.0 - g.size().x - 36.0, r.top() + 10.0), pos2(r.right() - 10.0, r.top() + 34.0));
            p.rect_filled(pill, CornerRadius::same(12), COVER);
            th::paint_sig(p, pos2(pill.right() - 9.0, pill.center().y), *lv, Color32::from_rgb(0xFF, 0xC9, 0x5C));
            p.galley(pos2(pill.left() + 10.0, pill.center().y - g.size().y / 2.0), g, Color32::from_rgb(0xFF, 0xC9, 0x5C));
        }
        th::focus_ring(ui, &resp, r, rad);
        // 点画面就开始看；点下面那条、右键出名片
        let on_bar = ui.input(|i| i.pointer.interact_pos()).is_some_and(|pos| b.contains(pos));
        let right = resp.secondary_clicked();
        let hit = resp.clicked();
        if self.pop.is_none() && ui.is_enabled() {
            resp.on_hover_text(if blocked {
                tr("共享者设置了「强制 AV1 编码」，你这台电脑解不了 AV1。\n\
                 能解 AV1 需要支持 AV1 解码的显卡（NVIDIA RTX 30 系、AMD RX 6000、Intel Arc / 11 代酷睿核显及以后），\n\
                 并装好 Windows 的「AV1 视频扩展」。也可以请共享者关掉「强制 AV1」。")
                .to_string()
            } else {
                q.share.clone().unwrap_or_default()
            });
        }
        if watch || hit && !on_bar && !blocked {
            self.watch_on(s, q.id);
        } else if right || hit {
            self.toggle_pop(Pop::Card(q.id), r);
        }
    }

    // ============================================================ 列表

    /// 一行一个人（人多、窗口窄时；也可以手动切）
    fn room_list(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, people: &[Person], g: &Geo) {
        let w = ui.available_width();
        let cols = if w >= 620.0 { 2 } else { 1 };
        let gap = if g.narrow { 6.0 } else { 8.0 };
        let cw = (w - 12.0 * (cols as f32 - 1.0)) / cols as f32;
        let rh = if g.narrow || th::compact() { 50.0 } else { 58.0 };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = gap;
            for pair in people.chunks(cols) {
                let (line, _) = ui.allocate_exact_size(vec2(w, rh), Sense::hover());
                for (k, q) in pair.iter().enumerate() {
                    let r = Rect::from_min_size(pos2(line.left() + k as f32 * (cw + 12.0), line.top()), vec2(cw, rh));
                    self.list_row(ui, s, cx, q, r);
                }
            }
            ui.add_space(4.0);
        });
    }

    fn list_row(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, q: &Person, r: Rect) {
        let resp = ui.interact(r, ui.scope_id().with(("row", q.id)), Sense::click());
        let vol = self.wheel_volume(ui, r, q);
        let open = self.pop.is_some_and(|x| x.0 == Pop::Card(q.id));
        let p = ui.painter().clone();
        let p = &p;
        let mut fill = if q.speaking { th::ACCENT_SOFT() } else { th::PANEL() };
        if resp.hovered() || open {
            fill = th::mix(fill, th::RAISED(), 0.45);
        }
        th::paint_card(p, r, fill);
        if q.speaking {
            p.rect_stroke(r, th::r_card(), Stroke::new(2.0, th::SPEAK()), egui::StrokeKind::Inside);
        }
        let d = if r.height() < 54.0 { 32.0 } else { 36.0 };
        let a = Rect::from_center_size(pos2(r.left() + 12.0 + d / 2.0, r.center().y), Vec2::splat(d));
        let face = cx.faces.face(q.id);
        th::paint_avatar(p, a, &q.name, &face, false);
        th::paint_badge(p, a, face.status, fill);
        // ---- 右边从右往左：信号、闭麦 / 静音、伴奏、看共享、音浪
        let mut x = r.right() - 14.0;
        let cy = r.center().y;
        let icon = |x: &mut f32, i: Icon, c: Color32| {
            crate::icons::paint(p, Rect::from_center_size(pos2(*x - 8.5, cy), Vec2::splat(17.0)), i, c);
            *x -= 26.0;
        };
        if let Some(v) = vol {
            let g = p.layout_no_wrap(format!("{}%", (v * 100.0).round() as u32), th::bold(th::SMALL), th::TEXT());
            x -= g.size().x;
            p.galley(pos2(x, cy - g.size().y / 2.0), g, th::TEXT());
            x -= 9.0;
        } else if let Some((lv, t)) = &q.signal {
            let col = if *lv < 2 { th::YELLOW() } else { th::TEXT_FAINT() };
            th::paint_sig(p, pos2(x, cy), *lv, col);
            x -= th::SIG_W + 9.0;
            if let Some(t) = t {
                let g = p.layout_no_wrap(t.clone(), th::num(th::SMALL), col);
                if x - g.size().x > a.right() + 90.0 {
                    x -= g.size().x;
                    p.galley(pos2(x, cy - g.size().y / 2.0), g, col);
                    x -= 9.0;
                }
            }
        }
        if q.deaf {
            icon(&mut x, Icon::HeadphonesOff, th::RED());
        } else if q.muted {
            icon(&mut x, Icon::MicOff, th::RED());
        }
        if q.music.is_some() {
            icon(&mut x, Icon::Music, th::TEXT_DIM());
        }
        let mut watch = false;
        if q.share.is_some() {
            if q.me {
                icon(&mut x, if q.camera { Icon::Camera } else { Icon::Screen }, th::ACCENT_TEXT());
            } else {
                let watching = self.views.contains_key(&q.id);
                let t = if watching { tr("观看中") } else if q.camera { tr("看摄像头") } else { tr("看屏幕") };
                let g = p.layout_no_wrap(t.to_string(), th::bold(th::SMALL), th::TEXT());
                let b = Rect::from_min_max(pos2(x - g.size().x - 38.0, cy - 14.0), pos2(x, cy + 14.0));
                let br = ui.interact(b, ui.scope_id().with(("row_watch", q.id)), Sense::click());
                p.rect_filled(b, CornerRadius::same(14), if br.hovered() { th::HOVER() } else { th::RAISED() });
                crate::icons::paint(p, Rect::from_center_size(pos2(b.left() + 18.0, cy), Vec2::splat(15.0)), Icon::Eye, th::TEXT());
                p.galley(pos2(b.left() + 29.0, cy - g.size().y / 2.0), g, th::TEXT());
                watch = br.clicked();
                x = b.left() - 9.0;
            }
        }
        if q.speaking {
            x -= th::BARS_W;
            th::paint_bars(p, pos2(x, cy), th::SPEAK(), true);
            x -= 9.0;
        }
        // ---- 名字 + 称号
        let mut nx = a.right() + 11.0;
        if q.changed {
            self.changed_mark(ui, p, pos2(nx + 13.0, cy), q);
            nx += 32.0;
        }
        let title = if q.commander { Some(tr("指挥").to_string()) } else { q.shown.title.clone().or_else(|| q.me.then(|| tr("我").to_string())) };
        let room = (x - nx - 6.0).max(20.0);
        let col = q.shown.color.map(th::chosen_name_color).unwrap_or(th::TEXT());
        let ng = th::truncated(p, &q.name, if q.speaking { th::bold(th::BODY) } else { th::regular(th::BODY) }, col, room);
        let nw = ng.size().x;
        p.galley(pos2(nx, cy - ng.size().y / 2.0), ng, col);
        if let Some(t) = title {
            let left = room - nw - 8.0;
            if left > 24.0 {
                let g = th::truncated(p, &t, th::regular(th::SMALL), th::TEXT_FAINT(), left);
                p.galley(pos2(nx + nw + 8.0, cy - g.size().y / 2.0), g, th::TEXT_FAINT());
            }
        }
        th::focus_ring(ui, &resp, r, th::r_card());
        if watch {
            self.watch_on(s, q.id);
            return;
        }
        self.person_click(ui, cx, q, r, resp);
    }

    // ============================================================ 看共享

    /// 画面尽量大，人排成下面一行（第 110-D-24 条）
    #[allow(clippy::too_many_arguments)]
    fn stage_share(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, a: &mut super::shell::Acts, g: &Geo, id: u32, people: &[Person]) {
        let full = ui.max_rect();
        let y = self.banners(ui, cx, a, full, full.top() + 6.0, g) - 6.0;
        let r = Rect::from_min_max(pos2(full.left(), y), full.max);
        let aw = r.width() - 24.0;
        // 高度够就写名字
        let names = (r.height() - 24.0 - 98.0) * 16.0 / 9.0 >= aw;
        let strip = if names { 98.0 } else { 62.0 };
        let Some(va) = self.views.get(&id).cloned() else { return };
        let mut v = va.lock().unwrap();
        // 按画面自己的比例（竖屏的手机画面不会只剩中间一条）
        let ratio = if v.size.0 > 0 { v.size.0 as f32 / v.size.1.max(1) as f32 } else { 16.0 / 9.0 };
        let ah = r.height() - 14.0 - strip;
        let pw = aw.min(ah * ratio).max(aw.min(420.0)).floor();
        let ph = ah.min(pw / ratio).max(120.0).round();
        let top = r.top() + ((r.height() - ph - strip) / 2.0).max(6.0);
        let pic = Rect::from_min_size(pos2((r.center().x - pw / 2.0).round(), top.round()), vec2(pw, ph));
        *v.view.repaint_target.lock().unwrap() = None;
        viewer::refresh_viewer(ui.ctx(), id, &mut v);
        viewer::view(ui, pic, id, &mut v, &self.voice, &self.mixer, viewer::Place::Stage);
        drop(v);
        // ---------------- 下面一行：别的共享（小图）、人、「回到房间」
        let sw = pw.max(aw.min(640.0));
        let row = Rect::from_min_size(pos2(r.center().x - sw / 2.0, pic.bottom()), vec2(sw, strip));
        let cy = row.center().y;
        // 右：回到房间
        let label = if sw >= 760.0 { tr("回到房间") } else { "" };
        let lg = ui.painter().layout_no_wrap(label.to_string(), th::bold(th::BODY), th::TEXT());
        let bw = if label.is_empty() { 40.0 } else { lg.size().x + 48.0 };
        let b = Rect::from_center_size(pos2(row.right() - bw / 2.0, cy), vec2(bw, 36.0));
        let br = ui.interact(b, ui.scope_id().with("back_to_room"), Sense::click());
        ui.painter().rect_filled(b, th::r_btn(), if br.hovered() { th::HOVER() } else { th::RAISED() });
        crate::icons::paint(ui.painter(), Rect::from_center_size(pos2(b.left() + 20.0, cy), Vec2::splat(18.0)), Icon::Grid, th::TEXT());
        ui.painter().galley(pos2(b.left() + 34.0, cy - lg.size().y / 2.0), lg, th::TEXT());
        th::focus_ring(ui, &br, b, th::r_btn());
        if br.on_hover_text(tr("不看了，回到房间")).clicked() {
            self.stage_off(s);
        }
        // 左：同时还有别人在共享，点小图切换
        let mut left = row.left();
        let sharers: Vec<&Person> = people.iter().filter(|p| p.share.is_some() && !p.me).collect();
        if sharers.len() > 1 {
            for q in &sharers {
                let t = Rect::from_center_size(pos2(left + 39.0, cy), vec2(78.0, 46.0));
                let tr_ = ui.interact(t, ui.scope_id().with(("other_share", q.id)), Sense::click());
                let p = ui.painter();
                p.rect_filled(t, th::r_ctl(), Color32::BLACK);
                match cx.thumbs.get(&q.id) {
                    Some(tex) => cover(p, tex, t, th::r_ctl()),
                    None => crate::icons::paint_with(p, Rect::from_center_size(t.center(), Vec2::splat(20.0)), if q.camera { Icon::Camera } else { Icon::Screen }, Tint::Fixed(Color32::from_white_alpha(150)), Slot::Inline),
                }
                if q.id == id || tr_.hovered() {
                    p.rect_stroke(t, th::r_ctl(), Stroke::new(2.5, if q.id == id { th::ACCENT() } else { th::TEXT_FAINT() }), egui::StrokeKind::Outside);
                }
                let tip = if q.camera { tr!("{0} 的摄像头", "0" => q.name) } else { tr!("{0} 的屏幕", "0" => q.name) };
                if tr_.on_hover_text(tip).clicked() && q.id != id {
                    self.watch_on(s, q.id);
                }
                left += 85.0;
            }
        }
        // 中：人
        let (cell, d) = if names { (74.0, 46.0) } else { (54.0, 40.0) };
        let room = Rect::from_min_max(pos2(left + 8.0, row.top()), pos2(b.left() - 12.0, row.bottom()));
        let fits = (room.width() / cell).floor().max(0.0) as usize;
        let show = if people.len() > fits { fits.saturating_sub(1) } else { people.len() };
        let total = cell * if show < people.len() { show + 1 } else { show } as f32;
        let mut x = (row.center().x - total / 2.0).clamp(room.left(), (room.right() - total).max(room.left()));
        // 放不下时先留说话的人
        let mut order: Vec<&Person> = people.iter().collect();
        if show < people.len() {
            order.sort_by_key(|p| !p.speaking);
        }
        for q in order.iter().take(show) {
            let c = Rect::from_min_size(pos2(x, row.top() + 4.0), vec2(cell, strip - 8.0));
            let resp = ui.interact(c, ui.scope_id().with(("strip", q.id)), Sense::click());
            self.wheel_volume(ui, c, q);
            let p = ui.painter().clone();
            let ay = if names { row.top() + 14.0 + d / 2.0 } else { cy };
            let av = Rect::from_center_size(pos2(c.center().x, ay), Vec2::splat(d));
            let face = cx.faces.face(q.id);
            th::paint_avatar(&p, av, &q.name, &face, q.speaking && th::shape().speak == Speak::Invert);
            th::paint_badge(&p, av, face.status, th::p().bg);
            if q.speaking {
                th::paint_ring(&p, av, 3.0, 2.5, th::SPEAK());
            }
            let mic = if q.deaf { Some(Icon::HeadphonesOff) } else if q.muted { Some(Icon::MicOff) } else { None };
            if names {
                let iw = if mic.is_some() { 17.0 } else { 0.0 };
                let col = if q.speaking { th::TEXT() } else { th::TEXT_DIM() };
                let g = th::truncated(&p, &q.name, if q.speaking { th::bold(th::SMALL) } else { th::regular(th::SMALL) }, col, cell - 6.0 - iw);
                let gx = c.center().x - (g.size().x + iw) / 2.0;
                let ny = av.bottom() + 15.0;
                let gw = g.size().x;
                p.galley(pos2(gx, ny - g.size().y / 2.0), g, col);
                if let Some(i) = mic {
                    crate::icons::paint(&p, Rect::from_center_size(pos2(gx + gw + 10.0, ny), Vec2::splat(14.0)), i, th::RED());
                }
            } else if let Some(i) = mic {
                let m = pos2(av.right() - 3.0, av.bottom() - 3.0);
                p.circle_filled(m, 9.0, th::p().bg);
                p.circle_filled(m, 8.0, th::RED_SOFT());
                crate::icons::paint(&p, Rect::from_center_size(m, Vec2::splat(11.0)), i, th::RED());
            }
            th::focus_ring(ui, &resp, c, th::r_ctl());
            self.person_click(ui, cx, q, c, resp);
            x += cell;
        }
        if show < people.len() {
            let c = pos2(x + cell / 2.0, if names { row.top() + 14.0 + d / 2.0 } else { cy });
            ui.painter().text(c, Align2::CENTER_CENTER, format!("+{}", people.len() - show), th::bold(th::BODY), th::TEXT_DIM());
        }
        if people.iter().any(|p| p.speaking) {
            ui.ctx().request_repaint_after(Duration::from_millis(if self.game_mode { 300 } else { 80 }));
        }
    }

    // ============================================================ 提示条

    /// 标题下面的提示：断线重连、麦克风没有声音。返回下面还能用的位置
    fn banners(&mut self, ui: &mut egui::Ui, cx: &Cx, a: &mut super::shell::Acts, r: Rect, y: f32, g: &Geo) -> f32 {
        let pad = if g.narrow { 12.0 } else { 20.0 };
        let w = r.width() - pad * 2.0;
        let mut y = y;
        let banner = |ui: &mut egui::Ui, y: &mut f32, icon: Icon, title: &str, sub: &str, buttons: &[&str]| -> Option<usize> {
            let bw: Vec<f32> = buttons.iter().map(|b| ui.painter().layout_no_wrap(b.to_string(), th::bold(th::BODY), Color32::PLACEHOLDER).size().x + 28.0).collect();
            let bt = bw.iter().sum::<f32>() + 7.0 * bw.len() as f32;
            let under = w - 60.0 - bt < 190.0; // 窄窗口：按钮放到下一行
            let tw = if under { w - 60.0 } else { w - 60.0 - bt };
            let tg = ui.painter().layout(title.to_string(), if sub.is_empty() { th::regular(th::BODY) } else { th::bold(th::BODY) }, th::TEXT(), tw);
            let sg = (!sub.is_empty()).then(|| ui.painter().layout(sub.to_string(), th::regular(th::SMALL), th::TEXT_DIM(), tw));
            let th_ = tg.size().y + sg.as_ref().map_or(0.0, |g| g.size().y + 2.0);
            let h = (th_ + 24.0).max(54.0) + if under { 42.0 } else { 0.0 };
            let b = Rect::from_min_size(pos2(r.left() + pad, *y), vec2(w, h));
            ui.painter().rect_filled(b, th::r_card(), th::YELLOW_SOFT());
            let ty = b.top() + if under { 12.0 } else { (h - th_) / 2.0 };
            crate::icons::paint(ui.painter(), Rect::from_center_size(pos2(b.left() + 25.0, ty + th_ / 2.0), Vec2::splat(20.0)), icon, th::WARN());
            let title_h = tg.size().y;
            ui.painter().galley(pos2(b.left() + 47.0, ty), tg, th::TEXT());
            if let Some(g) = sg {
                ui.painter().galley(pos2(b.left() + 47.0, ty + title_h + 2.0), g, th::TEXT_DIM());
            }
            let mut hit = None;
            let mut x = if under { b.left() + 47.0 } else { b.right() - bt - 4.0 };
            let by = if under { b.bottom() - 27.0 } else { b.center().y };
            for (i, t) in buttons.iter().enumerate() {
                let br = Rect::from_min_size(pos2(x, by - 16.0), vec2(bw[i], 32.0));
                let resp = ui.interact(br, ui.scope_id().with(("banner", title.len(), i)), Sense::click());
                ui.painter().rect_filled(br, th::r_ctl(), if resp.hovered() { th::HOVER() } else { th::RAISED() });
                ui.painter().text(br.center(), Align2::CENTER_CENTER, *t, th::bold(th::BODY), th::TEXT());
                th::focus_ring(ui, &resp, br, th::r_ctl());
                if resp.clicked() {
                    hit = Some(i);
                }
                x += bw[i] + 7.0;
            }
            *y = b.bottom() + 8.0;
            hit
        };
        if let Some(d) = &cx.dc {
            let title = match (d.restart, d.wait) {
                (true, None) => tr("服务器正在重启，正在重新连接").to_string(),
                (true, Some(w)) => tr!("服务器正在重启，{w} 秒后重新连接", "w" => w),
                (false, None) => tr!("连接断了，正在重新连接（第 {0} 次）", "0" => d.attempt + 1),
                (false, Some(w)) => tr!("连接断了，{w} 秒后再试（已试 {0} 次）", "w" => w, "0" => d.attempt),
            };
            let sub = format!("{}\n{}", tr("聊天记录还在，连上后自动回到这个频道。"), d.reason);
            if banner(ui, &mut y, Icon::Wifi, &title, sub.trim_end(), &[tr("马上重试")]) == Some(0) {
                a.retry = true;
            }
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        } else if cx.mic_silent {
            match banner(ui, &mut y, Icon::Warn, tr("你的麦克风一直没有声音，别人听不到你"), "", &[tr("换一个麦克风"), tr("检查权限")]) {
                Some(0) => {
                    self.settings_tab = 0;
                    self.show_settings = true;
                }
                Some(_) => {
                    #[cfg(windows)]
                    let _ = std::process::Command::new("explorer").arg("ms-settings:privacy-microphone").spawn();
                }
                None => {}
            }
        }
        y
    }

    // ============================================================ 没进频道

    /// 没进频道：中间直接列出频道、谁在里面、「加入」（第 110-C-14 条）
    fn no_room(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, a: &mut super::shell::Acts, g: &Geo) {
        let r = ui.max_rect();
        let mut y = r.top();
        if g.narrow {
            let head = Rect::from_min_size(r.min, vec2(r.width(), 50.0));
            let mut c = ui.new_child(UiBuilder::new().max_rect(head.shrink2(vec2(6.0, 0.0))).id_salt("room_head").layout(Layout::left_to_right(Align::Center)));
            if th::icon_button_sized(&mut c, Icon::Menu, tr("频道"), th::Tone::Normal, 40.0, 20.0).clicked() {
                self.drawer = true;
            }
            c.label(RichText::new(tr("语音频道")).b().size(th::H3));
            y = head.bottom();
        } else {
            y += 16.0;
        }
        y = self.banners(ui, cx, a, r, y, g);
        let pad = if g.narrow { 14.0 } else { 28.0 };
        let w = (r.width() - pad * 2.0).min(760.0);
        let area = Rect::from_min_max(pos2(r.center().x - w / 2.0, y), pos2(r.center().x + w / 2.0, r.bottom()));
        let channels = s.channels.clone();
        let row_h = 74.0;
        let need = 78.0 + channels.len() as f32 * (row_h + 12.0) + 20.0;
        let mut c = ui.new_child(UiBuilder::new().max_rect(area).id_salt("no_room"));
        c.set_clip_rect(area.expand2(vec2(10.0, 0.0)).intersect(ui.clip_rect()));
        if !cx.live() {
            c.disable();
            c.multiply_opacity(0.7);
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut c, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            ui.add_space(((area.height() - need) / 2.0).max(4.0));
            ui.label(RichText::new(tr("想去哪个频道？")).b().size(th::H1));
            ui.add_space(-6.0);
            ui.label(RichText::new(tr("点一下就进去说话。聊天和私聊不进频道也能用。")).color(th::TEXT_DIM()));
            for ch in &channels {
                let list: Vec<(u32, &str)> = s.users.iter().filter(|u| u.channel_id == Some(ch.id)).map(|u| (u.id, u.name.as_str())).collect();
                let crowded = list.len() >= voc_proto::MAX_CHANNEL_USERS;
                let (r, resp) = ui.allocate_exact_size(vec2(w, row_h), if crowded { Sense::hover() } else { Sense::click() });
                let p = ui.painter();
                th::paint_card(p, r, if resp.hovered() && !crowded { th::mix(th::PANEL(), th::RAISED(), 0.5) } else { th::PANEL() });
                let label = if crowded { tr("满了") } else { tr("加入") };
                let bg = p.layout_no_wrap(label.to_string(), th::bold(th::BODY), Color32::PLACEHOLDER);
                let bw = bg.size().x + 36.0;
                let b = Rect::from_center_size(pos2(r.right() - 16.0 - bw / 2.0, r.center().y), vec2(bw, 38.0));
                // 有人的频道按钮醒目一点
                let hot = list.len() > 1 && !crowded;
                p.rect_filled(b, th::r_btn(), if hot { th::ACCENT() } else { th::RAISED() });
                let bc = if hot { th::ON() } else if crowded { th::TEXT_FAINT() } else { th::TEXT() };
                p.text(b.center(), Align2::CENTER_CENTER, label, th::bold(th::BODY), bc);
                let mut right = b.left() - 14.0;
                if !list.is_empty() && w > 460.0 {
                    right -= paint_stack(p, pos2(right, r.center().y), &list, 5, 34.0, &cx.faces, th::TEXT_DIM()) + 10.0;
                }
                let x = r.left() + 18.0;
                let g = th::truncated(p, &ch.name, th::bold(th::H3), th::TEXT(), right - x);
                p.galley(pos2(x, r.center().y - g.size().y - 1.0), g, th::TEXT());
                let who = match list.len() {
                    0 => tr("没有人").to_string(),
                    n => {
                        let names = list.iter().take(3).map(|x| x.1).collect::<Vec<_>>().join(tr("、"));
                        if n > 3 { tr!("{names} 等 {n} 人", "names" => names, "n" => n) } else { names }
                    }
                };
                let g = th::truncated(p, &who, th::regular(th::SMALL), th::TEXT_DIM(), right - x);
                p.galley(pos2(x, r.center().y + 3.0), g, th::TEXT_DIM());
                th::focus_ring(ui, &resp, r, th::r_card());
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    s.send(ClientMsg::JoinChannel { channel_id: ch.id });
                }
            }
            if channels.is_empty() {
                ui.label(RichText::new(tr("还没有频道。点左栏「语音频道」旁边的 + 新建一个。")).color(th::TEXT_DIM()));
            }
            ui.add_space(16.0);
        });
    }
}

/// 把图铺满 r（多出来的裁掉）
pub(crate) fn cover(p: &egui::Painter, t: &egui::TextureHandle, r: Rect, rad: CornerRadius) {
    let s = t.size_vec2();
    let (a, b) = (s.x / s.y.max(1.0), r.width() / r.height().max(1.0));
    let uv = if a > b {
        let k = b / a;
        Rect::from_min_max(pos2(0.5 - k / 2.0, 0.0), pos2(0.5 + k / 2.0, 1.0))
    } else {
        let k = a / b;
        Rect::from_min_max(pos2(0.0, 0.5 - k / 2.0), pos2(1.0, 0.5 + k / 2.0))
    };
    p.add(egui::epaint::RectShape::filled(r, rad, Color32::WHITE).with_texture(t.id(), uv));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 人数、窗口怎么变，卡片都放得下、不会太小；放不下就用列表
    #[test]
    fn tiles_always_fit() {
        for (w, h) in [(666.0, 620.0), (900.0, 540.0), (1200.0, 860.0), (520.0, 420.0), (1700.0, 900.0)] {
            for n in 1..=30usize {
                if let Some(f) = fit(n, w, h, 12.0, 1) {
                    let rows = n.div_ceil(f.cols) as f32;
                    assert!(f.w * f.cols as f32 + 12.0 * (f.cols as f32 - 1.0) <= w + 0.5, "{n} {w} {h} {f:?}");
                    assert!(f.h * rows + 12.0 * (rows - 1.0) <= h + 0.5, "{n} {w} {h} {f:?}");
                    assert!(f.w >= 100.0 && f.h >= 76.0 && f.w <= 460.0 && f.h <= 360.0);
                }
            }
        }
        // 20 个人在普通窗口里一屏看得全
        assert!(fit(20, 666.0, 600.0, 12.0, 1).is_some());
        // 实在放不下
        assert!(fit(40, 300.0, 200.0, 12.0, 1).is_none());
    }

    /// 共享占两格，行尾不留洞，一个人都不少
    #[test]
    fn shares_take_two_cells() {
        for cols in 1..=6 {
            for wide in 0..=3 {
                for single in 0..=8 {
                    let rows = arrange(wide, single, cols);
                    let n: usize = rows.iter().map(Vec::len).sum();
                    assert_eq!(n, wide + single, "{cols} {wide} {single}");
                    for r in &rows {
                        let used: usize = r.iter().map(|(w, _)| if *w { 2 } else { 1 }).sum();
                        assert!(used <= cols.max(2));
                    }
                }
            }
        }
        assert_eq!(arrange(1, 6, 4)[0].len(), 3);
    }
}
