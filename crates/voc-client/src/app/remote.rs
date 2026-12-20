//! 远程控制（第 98-62 项）。按最严的来：
//! - 共享者先在共享窗口里打开「允许别人请求控制」（默认关）；
//! - 观看者请求后，共享者这边弹窗问，默认拒绝，30 秒没人点自动拒绝；
//! - 控制中：屏幕边缘红框、顶上提示条；共享者自己一动鼠标就暂停；Ctrl+Alt+Esc 立即收回；同一时间只一个人；
//! - 指令端到端加密、带序号（只增不减），只认被批准的那个人；
//! - 本地日志只记「#编号 控制了 N 分钟」。

use super::*;
use crate::rcinject::Injector;
use crate::theme as th;
use eframe::egui::RichText;
use std::time::Instant;
use voc_i18n::tr;
use voc_proto::e2e::{Rc, RcEv, BLOB_RC, FEATURE_RC};

/// 请求多久没人点就自动拒绝
const ASK_TIMEOUT: Duration = Duration::from_secs(30);
/// 控制者这边多久发一批输入
const FLUSH: Duration = Duration::from_millis(33);

/// 共享者这边
#[derive(Default)]
pub(crate) struct RcHost {
    /// 等我点「允许 / 拒绝」：(谁, 要不要键盘, 什么时候请求的)
    pub ask: Option<(u32, bool, Instant)>,
    pub active: Option<RcActive>,
}

pub(crate) struct RcActive {
    pub by: u32,
    pub keyboard: bool,
    pub since: Instant,
    last_seq: u64,
    /// 先到的、序号跳了的输入（直连和服务器两条路一起发，第 104 项）：等缺的那批经服务器到了再按顺序执行
    held: std::collections::BTreeMap<u64, (Vec<RcEv>, Instant)>,
    inj: Injector,
}

/// 缺的那批最多等多久（服务器那条比直连慢；等不到就跳过，免得后面的都卡住）
const RC_GAP_WAIT: Duration = Duration::from_millis(250);

/// 观看者这边（每个观看窗口一份）
#[derive(Default)]
pub(crate) struct RcView {
    /// 0 没有、1 已请求、2 正在控制、3 被拒绝（显示几秒）
    pub state: u8,
    pub keyboard: bool,
    pub at: Option<Instant>,
    seq: u64,
    pending: Vec<RcEv>,
    last_flush: Option<Instant>,
    last_move: Option<(u16, u16)>,
    mods: (bool, bool, bool),
}

impl App {
    fn send_rc(&self, to: u32, rc: &Rc) {
        if let Screen::Main(s) = &self.screen {
            if let Some(e2e) = &s.e2e {
                e2e.lock().unwrap().send_blob(&[to], BLOB_RC, FEATURE_RC, &serde_json::to_vec(rc).unwrap_or_default());
            }
        }
    }

    /// 收到远程控制的消息
    pub(crate) fn on_rc(&mut self, from: u32, rc: Rc) {
        match rc {
            // ---- 我是共享者
            Rc::Request { keyboard } => {
                let allowed = self.sharer.as_ref().is_some_and(|s| s.cfg.allow_rc);
                let busy = self.rc.active.is_some() || self.rc.ask.is_some_and(|(id, _, _)| id != from);
                if !allowed || busy {
                    self.send_rc(from, &Rc::Deny);
                } else {
                    self.rc.ask = Some((from, keyboard, Instant::now()));
                    self.egui_ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Critical));
                }
            }
            Rc::Input { seq, ev } => {
                if let Some(a) = self.rc.active.as_mut() {
                    if from == a.by {
                        for batch in order_input(&mut a.last_seq, &mut a.held, seq, ev, Instant::now()) {
                            a.inj.send(batch);
                        }
                    }
                }
            }
            Rc::Stop => {
                if self.rc.active.as_ref().is_some_and(|a| a.by == from) {
                    self.end_rc(false);
                }
                if self.rc.ask.is_some_and(|(id, _, _)| id == from) {
                    self.rc.ask = None;
                }
                if let Some(v) = self.views.get(&from) {
                    v.lock().unwrap().rc = RcView::default();
                }
            }
            // ---- 我是观看者
            Rc::Grant { keyboard } => {
                if let Some(v) = self.views.get(&from) {
                    let mut v = v.lock().unwrap();
                    if v.rc.state == 1 {
                        v.rc = RcView { state: 2, keyboard, at: Some(Instant::now()), ..Default::default() };
                        v.annot_tool = None;
                    }
                }
            }
            Rc::Deny => {
                if let Some(v) = self.views.get(&from) {
                    let mut v = v.lock().unwrap();
                    if v.rc.state == 1 {
                        v.rc = RcView { state: 3, at: Some(Instant::now()), ..Default::default() };
                    }
                }
            }
        }
    }

    /// 共享者点了「允许」/「拒绝」
    fn answer_rc(&mut self, allow: bool) {
        let Some((by, keyboard, _)) = self.rc.ask.take() else { return };
        let area = self.sharer.as_ref().map(|s| s.area.clone());
        match (allow, area) {
            (true, Some(area)) => {
                self.rc.active = Some(RcActive { by, keyboard, since: Instant::now(), last_seq: 0, held: Default::default(), inj: Injector::start(area, keyboard) });
                self.sharex.overlay_scene_dirty = true;
                crate::applog::log(format!("远程控制：允许 #{by} 控制{}", if keyboard { "鼠标和键盘" } else { "鼠标" }));
                self.send_rc(by, &Rc::Grant { keyboard });
            }
            _ => self.send_rc(by, &Rc::Deny),
        }
    }

    /// 结束控制（我收回，或对方停了）
    pub(crate) fn end_rc(&mut self, tell: bool) {
        if let Some(a) = self.rc.active.take() {
            let mins = a.since.elapsed().as_secs_f32() / 60.0;
            crate::applog::log(format!("远程控制：#{} 控制了 {mins:.1} 分钟", a.by));
            if tell {
                self.send_rc(a.by, &Rc::Stop);
            }
            self.sharex.overlay_scene_dirty = true;
        }
    }

    /// 后台每帧
    pub(crate) fn rc_tick(&mut self) {
        if self.rc.ask.is_some_and(|(_, _, at)| at.elapsed() >= ASK_TIMEOUT) {
            self.answer_rc(false);
        }
        // 直连收到的输入（第 104 项）：和经服务器的一样处理（按序号排序、去重）
        for (from, payload) in self.voice.take_rc() {
            if let Ok(rc @ Rc::Input { .. }) = serde_json::from_slice::<Rc>(&payload) {
                self.on_rc(from, rc);
            }
        }
        // 缺的那批等太久：跳过，把扣着的按顺序执行
        if let Some(a) = self.rc.active.as_mut() {
            for batch in flush_held(&mut a.last_seq, &mut a.held, Instant::now()) {
                a.inj.send(batch);
            }
        }
        let Some(a) = &self.rc.active else { return };
        let gone = match &self.screen {
            Screen::Main(s) => !s.users.iter().any(|u| u.id == a.by),
            _ => true,
        };
        if a.inj.revoked.load(Ordering::Relaxed) || self.sharer.is_none() || gone {
            self.end_rc(true);
        } else if a.inj.paused() {
            self.sharex.overlay_scene_dirty = true;
        }
    }

    /// 共享者这边现在要不要显示覆盖层（远程控制中要红框和提示条）
    pub(crate) fn rc_overlay_needed(&self) -> bool {
        self.rc.active.is_some()
    }

    /// 远程控制中：给覆盖层加红框、提示条
    pub(crate) fn rc_decorate(&self, sc: &mut crate::overlay::Scene) {
        let Some(a) = &self.rc.active else { return };
        let name = match &self.screen {
            Screen::Main(s) => s.name_of(a.by),
            _ => String::new(),
        };
        sc.border = Some([230, 40, 40]);
        sc.banner = Some(if a.inj.paused() {
            tr!("你动了鼠标，{0} 的控制暂停一下 · Ctrl+Alt+Esc 立即收回", "0" => name)
        } else {
            tr!("{0} 正在控制你的电脑 · Ctrl+Alt+Esc 立即收回", "0" => name)
        });
    }

    /// 共享者：有人请求控制时的确认窗口；控制中顶上的状态条
    pub(crate) fn ui_rc_host(&mut self, ctx: &egui::Context) {
        let name_of = |s: &Screen, id: u32| match s {
            Screen::Main(s) => s.name_of(id),
            _ => String::new(),
        };
        if let Some((by, keyboard, at)) = self.rc.ask {
            let name = name_of(&self.screen, by);
            let left = ASK_TIMEOUT.saturating_sub(at.elapsed()).as_secs();
            let mut answer = None;
            egui::Window::new(RichText::new(tr("远程控制请求")).strong())
                .id(egui::Id::unique("rc_ask"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.set_width(400.0);
                    let what = if keyboard { tr("鼠标和键盘") } else { tr("鼠标") };
                    ui.label(RichText::new(tr!("允许 {0} 控制你的{1}吗？", "0" => name, "1" => what)).size(16.0));
                    ui.label(RichText::new(tr("他能像坐在你电脑前一样点、拖、打字（只在你共享的范围里）。你随时可以按 Ctrl+Alt+Esc 收回；你自己一动鼠标，他的控制就暂停。只允许你信任的人。")).size(12.0).color(th::YELLOW()));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let deny = ui.add(egui::Button::new(RichText::new(tr!("拒绝（{0} 秒后自动拒绝）", "0" => left)).strong()));
                        deny.request_focus();
                        if deny.clicked() {
                            answer = Some(false);
                        }
                        if ui.button(RichText::new(tr("允许")).color(th::RED())).clicked() {
                            answer = Some(true);
                        }
                    });
                });
            if let Some(a) = answer {
                self.answer_rc(a);
            }
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        if let Some(a) = &self.rc.active {
            let name = name_of(&self.screen, a.by);
            let mut stop = false;
            egui::Area::new(egui::Id::unique("rc_bar")).anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 6.0)).order(egui::Order::Foreground).show(ctx, |ui| {
                egui::Frame::new().fill(th::RED()).corner_radius(egui::CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let what = if a.keyboard { tr("鼠标和键盘") } else { tr("鼠标") };
                        crate::icons::show(ui, crate::icons::Icon::Remote, 18.0, egui::Color32::WHITE);
                        ui.label(RichText::new(tr!("{0} 正在控制你的{1}", "0" => name, "1" => what)).color(egui::Color32::WHITE).strong());
                        if ui.button(tr("收回（Ctrl+Alt+Esc）")).clicked() {
                            stop = true;
                        }
                    });
                });
            });
            if stop {
                self.end_rc(true);
            }
        }
    }
}

/// 观看窗口标题栏上的「控制」按钮
pub(crate) fn rc_menu(ui: &mut egui::Ui, v: &mut Viewer) {
    if v.rc.state == 3 && v.rc.at.is_some_and(|t| t.elapsed() > Duration::from_secs(4)) {
        v.rc = RcView::default();
    }
    match v.rc.state {
        1 => {
            th::pill(ui, tr("等对方同意…"), th::YELLOW(), th::BG_ELEVATED());
            if ui.small_button(tr("取消")).clicked() {
                v.out.rc.push(Rc::Stop);
                v.rc = RcView::default();
            }
        }
        2 => {
            if ui.button(RichText::new(tr("结束控制")).color(th::RED())).clicked() {
                v.out.rc.push(Rc::Stop);
                v.rc = RcView::default();
            }
            th::pill_icon(ui, crate::icons::Icon::Remote, if v.rc.keyboard { tr("正在控制（鼠标和键盘）") } else { tr("正在控制（鼠标）") }, th::RED(), th::RED_SOFT())
                .on_hover_text(tr("在画面上点、拖、滚动就是在对方电脑上操作；要打字先点一下画面。对方一动鼠标就会暂停，对方随时能收回。"));
        }
        3 => {
            th::pill(ui, tr("对方拒绝了（或没开远程控制）"), th::TEXT_DIM(), th::BG_ELEVATED());
        }
        _ => {
            ui.menu_button(crate::icons::image(ui.ctx(), crate::icons::Icon::Remote, 18.0, th::TEXT_DIM()), |ui| {
                ui.set_min_width(220.0);
                ui.label(RichText::new(tr("请求控制对方的电脑（对方同意才行）")).size(12.0).color(th::TEXT_DIM()));
                for (kb, label) in [(false, tr("请求控制鼠标")), (true, tr("请求控制鼠标和键盘"))] {
                    if ui.button(label).clicked() {
                        v.out.rc.push(Rc::Request { keyboard: kb });
                        v.rc = RcView { state: 1, keyboard: kb, at: Some(Instant::now()), ..Default::default() };
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text(tr("远程控制"));
        }
    }
}

/// 正在控制：把画面上的鼠标、滚轮、键盘变成输入事件（按 33 ms 一批放进 v.out.rc）
pub(crate) fn rc_layer(ui: &mut egui::Ui, img: egui::Rect, v: &mut Viewer, id: u32) {
    if v.rc.state != 2 {
        return;
    }
    let r = ui.interact(img, ui.scope_id().with(("rc", id)), egui::Sense::click_and_drag());
    if r.clicked() || r.drag_started() {
        r.request_focus();
    }
    let norm = |p: egui::Pos2| (((p.x - img.min.x) / img.width()).clamp(0.0, 1.0) * 65535.0) as u16;
    let normy = |p: egui::Pos2| (((p.y - img.min.y) / img.height()).clamp(0.0, 1.0) * 65535.0) as u16;
    let focused = r.has_focus();
    let keyboard = v.rc.keyboard;
    let mut evs: Vec<RcEv> = Vec::new();
    let mut mods = v.rc.mods;
    ui.input(|i| {
        if let Some(p) = i.pointer.hover_pos().filter(|p| img.contains(*p)) {
            let m = (norm(p), normy(p));
            if v.rc.last_move != Some(m) {
                evs.retain(|e| !matches!(e, RcEv::Move { .. }));
                evs.push(RcEv::Move { x: m.0, y: m.1 });
            }
        }
        for e in &i.events {
            match e {
                egui::Event::PointerButton { pos, button, pressed, .. } if img.contains(*pos) || !*pressed => {
                    let b = match button {
                        egui::PointerButton::Primary => 0,
                        egui::PointerButton::Secondary => 1,
                        egui::PointerButton::Middle => 2,
                        _ => continue,
                    };
                    evs.push(RcEv::Move { x: norm(*pos), y: normy(*pos) });
                    evs.push(RcEv::Button { b, down: *pressed });
                }
                egui::Event::MouseWheel { unit, delta, .. } if r.hovered() => {
                    let k = match unit {
                        egui::MouseWheelUnit::Line => 120.0,
                        egui::MouseWheelUnit::Page => 360.0,
                        egui::MouseWheelUnit::Point => 2.4,
                    };
                    evs.push(RcEv::Wheel { dx: (delta.x * k) as i16, dy: (delta.y * k) as i16 });
                }
                egui::Event::Key { key, pressed, repeat, .. } if keyboard && focused => {
                    if let Some(vk) = crate::rcinject::vk_of(*key) {
                        if !(*repeat && !*pressed) {
                            evs.push(RcEv::Key { vk, down: *pressed });
                        }
                    }
                }
                _ => {}
            }
        }
        if keyboard && focused {
            let now = (i.modifiers.shift, i.modifiers.ctrl, i.modifiers.alt);
            for (was, is, vk) in [(mods.0, now.0, 0x10u16), (mods.1, now.1, 0x11), (mods.2, now.2, 0x12)] {
                if was != is {
                    evs.insert(0, RcEv::Key { vk, down: is });
                }
            }
            mods = now;
        }
    });
    v.rc.mods = mods;
    if let Some(RcEv::Move { x, y }) = evs.iter().rev().find(|e| matches!(e, RcEv::Move { .. })) {
        v.rc.last_move = Some((*x, *y));
    }
    // 连续的移动只留最后一个，别的按顺序
    for e in evs {
        if matches!(e, RcEv::Move { .. }) {
            if let Some(last) = v.rc.pending.last_mut().filter(|l| matches!(l, RcEv::Move { .. })) {
                *last = e;
                continue;
            }
        }
        v.rc.pending.push(e);
    }
    let due = v.rc.last_flush.is_none_or(|t| t.elapsed() >= FLUSH);
    if !v.rc.pending.is_empty() && (due || v.rc.pending.len() >= voc_proto::e2e::RC_MAX_EVENTS) {
        v.rc.seq += 1;
        let ev: Vec<RcEv> = v.rc.pending.drain(..).take(voc_proto::e2e::RC_MAX_EVENTS).collect();
        v.out.rc.push(Rc::Input { seq: v.rc.seq, ev });
        v.rc.last_flush = Some(Instant::now());
    }
    ui.ctx().request_repaint_after(FLUSH);
}

/// 只认被允许的那个人、序号只增不减（重放的旧包不执行）
#[cfg(test)]
fn input_ok(by: u32, last: &mut u64, from: u32, seq: u64) -> bool {
    if from != by || seq <= *last {
        return false;
    }
    *last = seq;
    true
}

/// 一批输入到了（第 104 项：直连和服务器各来一份）：执行过的、重复的不要；正好接上的执行，再把扣着的接着执行；
/// 跳了号的先扣住，等缺的那批（一般经服务器晚一点到）
fn order_input(last: &mut u64, held: &mut std::collections::BTreeMap<u64, (Vec<RcEv>, Instant)>, seq: u64, ev: Vec<RcEv>, now: Instant) -> Vec<Vec<RcEv>> {
    let mut out = Vec::new();
    if seq <= *last {
        return out;
    }
    if seq == *last + 1 {
        *last = seq;
        out.push(ev);
        while let Some(next) = held.remove(&(*last + 1)) {
            *last += 1;
            out.push(next.0);
        }
    } else if held.len() < 64 {
        held.entry(seq).or_insert((ev, now));
    }
    out
}

/// 扣着的最早那批等够了：放弃缺的，按顺序执行扣着的
fn flush_held(last: &mut u64, held: &mut std::collections::BTreeMap<u64, (Vec<RcEv>, Instant)>, now: Instant) -> Vec<Vec<RcEv>> {
    let mut out = Vec::new();
    let waited = held.values().map(|(_, t)| *t).min().is_some_and(|t| now.duration_since(t) >= RC_GAP_WAIT);
    if waited {
        while let Some((&s, _)) = held.iter().next() {
            let (ev, _) = held.remove(&s).unwrap();
            if s > *last {
                *last = s;
                out.push(ev);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    /// 第 104 项：直连先到 3、服务器再到 2 → 按 1、2、3 执行；重复的不执行；缺的一直不到就等够了跳过
    #[test]
    fn input_batches_run_in_order_once() {
        use super::*;
        let ev = |n: u16| vec![RcEv::Move { x: n, y: n }];
        let t0 = Instant::now();
        let (mut last, mut held) = (0u64, std::collections::BTreeMap::new());
        assert_eq!(order_input(&mut last, &mut held, 1, ev(1), t0), vec![ev(1)]);
        assert!(order_input(&mut last, &mut held, 3, ev(3), t0).is_empty(), "gap: hold 3");
        assert_eq!(order_input(&mut last, &mut held, 2, ev(2), t0), vec![ev(2), ev(3)]);
        assert!(order_input(&mut last, &mut held, 2, ev(2), t0).is_empty(), "duplicate from the other path");
        assert!(order_input(&mut last, &mut held, 3, ev(3), t0).is_empty());
        // 5 到了、4 一直没到
        assert!(order_input(&mut last, &mut held, 5, ev(5), t0).is_empty());
        assert!(flush_held(&mut last, &mut held, t0 + Duration::from_millis(100)).is_empty(), "still waiting");
        assert_eq!(flush_held(&mut last, &mut held, t0 + RC_GAP_WAIT), vec![ev(5)]);
        assert_eq!(last, 5);
        assert!(order_input(&mut last, &mut held, 4, ev(4), t0).is_empty(), "too late, skipped");
    }

    #[test]
    fn only_granted_user_and_fresh_seq() {
        let mut last = 0;
        assert!(super::input_ok(5, &mut last, 5, 1));
        assert!(!super::input_ok(5, &mut last, 6, 2), "someone else");
        assert!(!super::input_ok(5, &mut last, 5, 1), "replayed");
        assert!(super::input_ok(5, &mut last, 5, 9));
        assert!(!super::input_ok(5, &mut last, 5, 3), "older");
    }
}
