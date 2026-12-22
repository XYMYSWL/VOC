//! 主界面骨架（第 110 项，布局甲第三稿）：左栏、中间、右栏，和底部横跨整个窗口的一条按钮。
//! 中间的房间在 room.rs，右栏聊天在 talk.rs，从按钮旁弹出的面板在 pops.rs。
//!
//! 画的时候先把会话从 `self.screen` 里拿出来，画完再放回去：这样各部分能同时用 `&mut self` 和 `&mut Session`。
//! **画的过程里 `self.screen` 不是 Main**，所以要看它的那些函数（重启声音、伴奏、断开……）先记在 `Acts` 里，放回去以后再做。

use super::*;
use crate::icons::Icon;
use crate::theme::{self as th, BoldText, Btn};
use eframe::egui::{pos2, vec2, Align2, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, UiBuilder, Vec2};
use std::collections::HashSet;
use voc_i18n::{tr, trc};

/// 左栏、聊天栏能拖到多宽
pub(crate) const SIDE_RANGE: (f32, f32) = (210.0, 360.0);
pub(crate) const CHAT_RANGE: (f32, f32) = (280.0, 560.0);
/// 左栏收成窄条时的宽度；抽屉的宽度
const STRIP_W: f32 = 68.0;
const DRAWER_W: f32 = 268.0;

// ---------------------------------------------------------------- 各栏多宽

/// 各栏多宽、按钮多大，都在这里算（第 110-C-13、110-D-23～27 条）
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Geo {
    /// 窗口窄于 640：左栏收进抽屉，成员变列表
    pub narrow: bool,
    /// 窄于 900：底部按钮窄一点
    pub mid: bool,
    /// 左栏是窄条
    pub strip: bool,
    /// 左栏宽度（窄窗口里没有左栏，是 0）
    pub side: f32,
    /// 聊天栏宽度（收起、或放不下时是 0）
    pub chat: f32,
    /// 底部一条的高度
    pub bar: f32,
}

/// size = 窗口里面的大小（不含标题栏）
pub(crate) fn geo(size: Vec2, chat_open: bool, strip: bool, side_w: Option<f32>, chat_w: Option<f32>) -> Geo {
    let (w, h) = (size.x, size.y);
    let narrow = w < 640.0;
    let strip = !narrow && (w < 1120.0 || strip);
    let side = if narrow {
        0.0
    } else if strip {
        STRIP_W
    } else {
        side_w.unwrap_or(if w >= 1800.0 { 288.0 } else { 248.0 }).clamp(SIDE_RANGE.0, SIDE_RANGE.1)
    };
    let chat = if chat_open && w >= 880.0 {
        let auto = if w >= 1800.0 {
            (w * 0.2).round().min(440.0)
        } else if w >= 1440.0 {
            360.0
        } else {
            326.0
        };
        // 拖得再宽，中间至少留 400
        chat_w.unwrap_or(auto).clamp(CHAT_RANGE.0, CHAT_RANGE.1).min(w - side - 400.0)
    } else {
        0.0
    };
    Geo { narrow, mid: w < 900.0, strip, side, chat, bar: if narrow || h < 566.0 { 58.0 } else { 68.0 } }
}

// ---------------------------------------------------------------- 一帧里要用的数据、要做的事

/// 画一帧要用的数据：先取好，画的时候不用再去锁
pub(crate) struct Cx {
    pub faces: profile::Faces,
    /// 每个在共享的人的缩略图
    pub thumbs: HashMap<u32, egui::TextureHandle>,
    /// 名字旁的信号格：(丢包 %, 抖动 ms)
    pub signals: HashMap<u32, (f32, f32)>,
    pub me: u32,
    pub ch: Option<u32>,
    pub my_name: String,
    pub direct: HashMap<u32, PeerQuality>,
    pub alloc_voice: Vec<u32>,
    pub alloc_video: Vec<u32>,
    pub punch: HashMap<u32, voice::PunchState>,
    pub my_p2p: bool,
    pub relays: Vec<voc_proto::RelayRoute>,
    /// 语音线路里我的编号（没连上时没有）
    pub relay_me: Option<u32>,
    pub e2e: HashMap<u32, (Trust, String, bool)>,
    /// 手动线路，按昵称
    pub routes: HashMap<String, voice::PeerRoute>,
    /// 认识文件传输的人（新版本）
    pub file_ok: HashSet<u32>,
    pub speaking: HashSet<u32>,
    pub names: HashMap<u32, String>,
    pub transport: Option<bool>,
    pub ping: u32,
    pub mic_silent: bool,
    pub latency: LatencyInputs,
    /// 断线了：正在第几次重连、还要等几秒（None = 正在连）
    pub dc: Option<Dc>,
}

/// 断线时上面那条提示要写的
pub(crate) struct Dc {
    pub attempt: u32,
    pub wait: Option<u64>,
    pub restart: bool,
    pub reason: String,
}

impl Cx {
    pub fn name_of(&self, id: u32) -> String {
        self.names.get(&id).cloned().unwrap_or_else(|| format!("#{id}"))
    }
    /// 我和他之间的语音经哪个成员中转
    pub fn via(&self, id: u32) -> Option<voc_proto::RelayRoute> {
        let me = self.relay_me?;
        self.relays.iter().find(|r| (r.from == id && r.to == me) || (r.from == me && r.to == id)).copied()
    }
    /// 身份变了、还没核对
    pub fn changed(&self, id: u32) -> bool {
        matches!(self.e2e.get(&id), Some((Trust::Changed, _, _)))
    }
    pub fn live(&self) -> bool {
        self.dc.is_none()
    }
}

/// 会话放回去以后才能做的事
#[derive(Default)]
pub(crate) struct Acts {
    pub disconnect: bool,
    /// 闭麦 / 静音变了
    pub toggled: bool,
    pub restart_audio: bool,
    pub refresh_devices: bool,
    pub look_changed: bool,
    pub trust: Option<u32>,
    pub switch_server: Option<usize>,
    pub music_start: Option<(u32, String)>,
    pub music_stop: bool,
    pub music_gain: Option<f32>,
    pub stop_share: bool,
    /// 断线时点了「马上重试」
    pub retry: bool,
}

/// 从按钮旁边弹出的面板（pops.rs）
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Pop {
    /// 某个人的名片
    Card(u32),
    Mic,
    Speaker,
    Music,
    /// 正在共享：预览、停止
    Share,
    Server,
    Status,
}

/// 左栏底色是深的（墨松、钴蓝的浅色版也是），黄色要用亮一点的
fn side_warn() -> Color32 {
    let c = th::p().side;
    if (c.r() as u32 * 3 + c.g() as u32 * 6 + c.b() as u32) / 10 < 140 {
        Color32::from_rgb(0xFF, 0xC9, 0x5C)
    } else {
        th::YELLOW()
    }
}

/// 频道名的缩写（窄条里用）：中日韩写最后两个字，英文写前三个字母
fn short_name(n: &str) -> String {
    let cs: Vec<char> = n.trim().chars().collect();
    if cs.iter().any(|c| (*c as u32) >= 0x3040) {
        cs[cs.len().saturating_sub(2)..].iter().collect()
    } else {
        cs.iter().take(3).collect()
    }
}

/// 一排小头像，从右往左画；人多写「+n」。返回占了多宽
pub(crate) fn paint_stack(p: &egui::Painter, right: Pos2, people: &[(u32, &str)], keep: usize, size: f32, faces: &profile::Faces, more: Color32) -> f32 {
    let mut x = right.x;
    if people.len() > keep {
        let g = p.layout_no_wrap(format!("+{}", people.len() - keep), th::num(th::SMALL), more);
        x -= g.size().x;
        p.galley(pos2(x, right.y - g.size().y / 2.0), g, more);
        x -= 6.0;
    }
    let gap = if size > 28.0 { 5.0 } else { 3.0 };
    for (id, name) in people.iter().take(keep).rev() {
        let r = Rect::from_center_size(pos2(x - size / 2.0, right.y), Vec2::splat(size));
        th::paint_avatar(p, r, name, &faces.face(*id), false);
        x -= size + gap;
    }
    right.x - x
}

impl App {
    // ============================================================ 主界面

    pub(crate) fn ui_main(&mut self, ui: &mut egui::Ui) {
        let (mut s, mut dc) = match std::mem::replace(&mut self.screen, Screen::Login { error: None }) {
            Screen::Main(s) => (s, None),
            // 断线重连时界面留着变淡（第 110-C-15 条）
            Screen::Reconnecting(mut r) => match r.old.take() {
                Some(s) => (s, Some(r)),
                None => {
                    self.screen = Screen::Reconnecting(r);
                    return self.ui_reconnecting(ui);
                }
            },
            other => {
                self.screen = other;
                return;
            }
        };
        let cx = self.make_cx(&mut s, dc.as_deref());
        let mut a = Acts::default();
        self.drops(ui, &mut s);
        let settings = self.shell(ui, &mut s, &cx, &mut a);
        self.dialogs(ui, &mut s, &cx, &mut a);
        // ---------------- 放回去，再做那些要看 self.screen 的事
        self.screen = match dc.take() {
            Some(mut r) => {
                if a.retry {
                    r.next_at = std::time::Instant::now();
                }
                r.old = Some(s);
                Screen::Reconnecting(r)
            }
            None => Screen::Main(s),
        };
        if let Some(rect) = settings {
            let mut c = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("settings_page"));
            c.set_clip_rect(rect.intersect(ui.clip_rect()));
            self.ui_settings_page(&mut c);
        }
        self.finish_acts(a);
    }

    fn finish_acts(&mut self, a: Acts) {
        if a.toggled {
            self.sync_voice_state();
        }
        if a.refresh_devices {
            self.refresh_devices();
        }
        if a.restart_audio {
            self.restart_audio();
        }
        if a.look_changed {
            self.push_look();
        }
        if a.music_stop {
            self.stop_music();
        }
        if let Some((pid, name)) = a.music_start {
            self.start_music(pid, name);
        }
        if let Some(v) = a.music_gain {
            self.set_music_gain(v);
        }
        if a.stop_share {
            self.stop_share();
        }
        if a.disconnect {
            self.go_login(None);
        }
        // 切换服务器：断开现在的，用保存的地址 / 昵称 / 授权码重新连接（第 59 项）
        if let Some(sv) = a.switch_server.and_then(|i| self.cfg.servers.get(i).cloned()) {
            self.go_login(None);
            self.cfg.server = sv.addr.clone();
            self.cfg.name = sv.name.clone();
            self.code_input = sv.code.clone();
            self.server_label = sv.label.clone();
            let ctx = self.egui_ctx.clone();
            self.start_connect(&ctx);
        }
    }

    fn make_cx(&mut self, s: &mut Session, dc: Option<&Reconnect>) -> Cx {
        let ctx = self.egui_ctx.clone();
        // 有人的真名刚到（第 60-6 项）：重新套一次名字
        if s.e2e.as_ref().is_some_and(|e| e.lock().unwrap().profiles_dirty) {
            crate::app::apply_real_names(s, self.cfg.name.trim());
        }
        let faces = self.faces_now(s, &ctx);
        let thumbs = self.thumbs_now(s, &ctx);
        let live = dc.is_none();
        let signals = s.users.iter().filter(|u| u.id != s.user_id && live).filter_map(|u| self.signal_of(u.id).map(|v| (u.id, v))).collect();
        let me = s.me().cloned();
        let link = self.voice.current_link();
        // 演示模式（截图）没有真的连接，用假数据
        let (direct, alloc_voice, alloc_video) = match &link {
            Some(l) => {
                let (v, d) = l.allocation();
                (l.direct_peers(), v, d)
            }
            None => (
                self.demo.quality.iter().map(|(id, (q, _, _))| (*id, *q)).collect(),
                self.demo.quality.iter().filter(|(_, x)| x.1).map(|(id, _)| *id).collect(),
                self.demo.quality.iter().filter(|(_, x)| x.2).map(|(id, _)| *id).collect(),
            ),
        };
        let (punch, my_p2p) = match &link {
            Some(l) => (l.punch_states(), l.p2p_on()),
            None => (self.demo.punch.clone(), true),
        };
        let (relays, relay_me) = match &link {
            Some(l) => (l.relays(), Some(l.my_id())),
            None => (self.demo.relays.clone(), Some(s.user_id)),
        };
        let (e2e, file_ok) = match &s.e2e {
            Some(e) => {
                let e = e.lock().unwrap();
                (
                    e.members.iter().map(|(id, m)| (*id, (m.trust, m.safety.clone(), e.has_pair(*id)))).collect(),
                    s.users.iter().map(|u| u.id).filter(|id| e.member_has(*id, voc_proto::e2e::FEATURE_FILE)).collect(),
                )
            }
            None => (self.demo.e2e.clone(), HashSet::new()),
        };
        let speaking = s
            .users
            .iter()
            .map(|u| u.id)
            .filter(|id| {
                live && (self.demo.speaking.contains(id)
                    || if *id == s.user_id { self.settings.transmitting.load(Ordering::Relaxed) } else { self.voice.is_speaking(*id) })
            })
            .collect();
        let ch = me.as_ref().and_then(|u| u.channel_id);
        // 进了一个新的语音频道：回到房间（正在看的共享、没进频道时的页面都不留）
        if ch != self.room_seen_ch {
            if ch.is_some() {
                self.swap_chat = false;
                self.show_settings = false;
            }
            self.stage = None;
            self.room_seen_ch = ch;
        }
        Cx {
            faces,
            thumbs,
            signals,
            me: s.user_id,
            ch,
            my_name: me.map(|u| u.name).unwrap_or_else(|| self.cfg.name.trim().to_string()),
            direct,
            alloc_voice,
            alloc_video,
            punch,
            my_p2p,
            relays,
            relay_me,
            e2e,
            routes: self.cfg.peer_routes.get(&s.server_key).cloned().unwrap_or_default(),
            file_ok,
            speaking,
            names: s.users.iter().map(|u| (u.id, u.name.clone())).collect(),
            transport: self.voice.transport_udp().or(self.demo.transport),
            ping: match self.voice.ping_ms.load(Ordering::Relaxed) {
                0 => self.demo.ping,
                p => p,
            },
            mic_silent: self.settings.mic_silent.load(Ordering::Relaxed) && ch.is_some() && live,
            latency: self.latency_inputs(),
            dc: dc.map(|r| Dc {
                attempt: r.attempt,
                wait: r.pending.is_none().then(|| r.next_at.saturating_duration_since(std::time::Instant::now()).as_secs() + 1),
                restart: r.server_restart,
                reason: r.reason.clone(),
            }),
        }
    }

    /// 画三栏和底部一条。开着设置时返回中间那块的位置（会话放回去以后再画设置）
    fn shell(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, a: &mut Acts) -> Option<Rect> {
        let full = ui.max_rect();
        let float = th::shape().float;
        self.fix_stage(s, cx);
        let watching = self.stage.is_some() && !self.show_settings;
        // 看共享时左栏自动收窄，画面更大（第 110-D-24 条）；用户点开过就听用户的
        let strip = if watching { !self.side_open_watch } else { self.cfg.side_strip };
        let g = geo(full.size(), self.cfg.chat_open, strip, self.cfg.side_w, self.cfg.chat_w);
        if !g.narrow && !g.strip {
            self.drawer = false;
        }
        let swap = self.swap_chat && full.width() < 880.0 && !self.show_settings;
        let m = if float { 10.0 } else { 0.0 };
        ui.painter().rect_filled(full, CornerRadius::ZERO, if float { th::PAGE() } else { th::BG() });
        let bar = Rect::from_min_max(pos2(full.left() + m, full.bottom() - m - g.bar), pos2(full.right() - m, full.bottom() - m));
        let row = Rect::from_min_max(pos2(full.left() + m, full.top()), pos2(full.right() - m, bar.top() - m));
        // 聊天看得见吗：看得见的那个列表不算未读
        let chat_seen = !self.show_settings && (g.chat > 0.0 || swap);
        // 窗口在后台时来的消息算没看到，切回来才清
        let front = self.demo.active || self.test_mode || (!self.hidden && ui.input(|i| i.focused && !i.viewport().minimized.unwrap_or(false)));
        s.look_at(chat_seen && front);

        let col = |ui: &mut egui::Ui, r: Rect, fill: Color32, name: &str| -> egui::Ui {
            ui.painter().rect_filled(r, if float { th::r_card() } else { CornerRadius::ZERO }, fill);
            let mut c = ui.new_child(UiBuilder::new().max_rect(r).id_salt(name.to_string()));
            c.set_clip_rect(r.intersect(ui.clip_rect()));
            c
        };
        let mut settings = None;
        let room_seen;
        if self.show_settings {
            col(ui, row, th::BG(), "settings_bg");
            settings = Some(row);
            room_seen = false;
        } else {
            let mut left = row.left();
            if g.side > 0.0 {
                let r = Rect::from_min_max(row.min, pos2(left + g.side, row.bottom()));
                let mut c = col(ui, r, th::SIDE(), "side");
                if g.strip {
                    self.side_strip(&mut c, s, cx, full.width() < 1120.0);
                } else {
                    self.side(&mut c, s, cx, false);
                }
                if !float {
                    ui.painter().vline(r.right() - 0.5, r.y_range(), Stroke::new(1.0, th::SIDE_LINE()));
                }
                left = r.right() + m;
            }
            let mut right = row.right();
            if g.chat > 0.0 {
                let r = Rect::from_min_max(pos2(right - g.chat, row.top()), row.max);
                let mut c = col(ui, r, th::BG(), "talk");
                self.talk(&mut c, s, cx, &g);
                if !float {
                    ui.painter().vline(r.left() + 0.5, r.y_range(), Stroke::new(1.0, th::BORDER()));
                }
                right = r.left() - m;
            }
            let r = Rect::from_min_max(pos2(left, row.top()), pos2(right, row.bottom()));
            let mut c = col(ui, r, th::BG(), "stage");
            room_seen = !swap;
            if swap {
                self.talk(&mut c, s, cx, &g);
            } else {
                self.stage(&mut c, s, cx, a, &g);
            }
            self.grips(ui, row, &g);
        }
        {
            let p = ui.painter();
            if float {
                p.rect_filled(bar, th::r_card(), th::PANEL());
            } else {
                p.rect_filled(bar, CornerRadius::ZERO, th::PANEL());
                p.hline(bar.x_range(), bar.top() + 0.5, Stroke::new(1.0, th::BORDER()));
            }
            let mut c = ui.new_child(UiBuilder::new().max_rect(bar).id_salt("bottom_bar"));
            self.dock(&mut c, s, cx, a, &g, room_seen, chat_seen);
        }
        if self.drawer {
            self.side_drawer(ui.ctx(), full, s, cx);
        }
        self.popovers(ui.ctx(), full, s, cx, a);
        settings
    }

    /// 两条能拖的分隔线：双击恢复自动宽度（第 110-D-27 条）
    fn grips(&mut self, ui: &mut egui::Ui, row: Rect, g: &Geo) {
        let grip = |x: f32, name: &str| -> (egui::Response, Option<f32>) {
            let r = Rect::from_min_max(pos2(x - 4.0, row.top()), pos2(x + 5.0, row.bottom()));
            let resp = ui.interact(r, ui.scope_id().with(name), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            if resp.hovered() || resp.dragged() {
                ui.painter().vline(x, row.y_range(), Stroke::new(3.0, th::ACCENT()));
            }
            let at = if resp.dragged() { resp.interact_pointer_pos().map(|p| p.x) } else { None };
            (resp, at)
        };
        if g.side > STRIP_W {
            let (r, at) = grip(row.left() + g.side, "grip_side");
            if let Some(x) = at {
                self.cfg.side_w = Some((x - row.left()).clamp(SIDE_RANGE.0, SIDE_RANGE.1));
            }
            if r.double_clicked() {
                self.cfg.side_w = None;
            }
        }
        if g.chat > 0.0 {
            let (r, at) = grip(row.right() - g.chat, "grip_chat");
            if let Some(x) = at {
                self.cfg.chat_w = Some((row.right() - x).clamp(CHAT_RANGE.0, CHAT_RANGE.1));
            }
            if r.double_clicked() {
                self.cfg.chat_w = None;
            }
        }
    }

    // ============================================================ 左栏

    /// 服务器名下面那行小字：图标、字、图标颜色、详细说明
    fn conn_line(&self, cx: &Cx) -> (Icon, String, Color32, String) {
        let ok = th::p().side_speak;
        if let Some(d) = &cx.dc {
            return (Icon::Warn, tr("正在重新连接").into(), side_warn(), d.reason.clone());
        }
        let ping = cx.ping;
        let ms = tr!("延迟 {ping} ms", "ping" => ping);
        let (t, tip, warn) = match cx.transport {
            Some(true) => (if ping > 0 { ms } else { tr("已连接").into() }, tr("ML-KEM-768 抗量子加密 + 端到端加密，流量随机化"), false),
            Some(false) => (if ping > 0 { tr!("{ms}，走 TCP", "ms" => ms) } else { "TCP".into() }, tr("UDP 不通或被限速，语音暂时走加密 TCP；UDP 恢复后自动切回"), true),
            None => (tr("连接中").into(), tr("正在连接服务器"), false),
        };
        let bad = warn || ping >= 80;
        (if bad { Icon::Warn } else { Icon::Signal }, t, if bad { side_warn() } else { ok }, format!("{tip}\n{}", tr("延迟 = 你到服务器来回一趟的时间")))
    }

    /// 完整的左栏：服务器、频道和里面的人、在线但没进频道的人（第 110-D-30 条）
    fn side(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, drawer: bool) {
        let r = ui.max_rect();
        // ---- 服务器：点开是菜单（切换、添加、断开）
        let sr = Rect::from_min_size(r.min, vec2(r.width(), 66.0));
        let resp = ui.interact(sr, ui.scope_id().with("server"), Sense::click());
        {
            let p = ui.painter();
            if resp.hovered() || self.pop.is_some_and(|x| x.0 == Pop::Server) {
                p.rect_filled(sr.shrink2(vec2(6.0, 6.0)), th::r_ctl(), th::mix(th::p().side, th::SIDE_SEL(), 0.45));
            }
            let lg = Rect::from_center_size(pos2(sr.left() + 33.0, sr.center().y), Vec2::splat(38.0));
            p.rect_filled(lg, th::r_ctl(), th::RAIL_ON());
            p.text(lg.center(), Align2::CENTER_CENTER, th::server_letter(&s.server_name), th::bold(th::H3), th::RAIL_ON_TEXT());
            let x = lg.right() + 11.0;
            let w = sr.right() - 34.0 - x;
            let g = th::truncated(p, &s.server_name, th::bold(th::H3), th::SIDE_TEXT(), w);
            p.galley(pos2(x, sr.center().y - g.size().y + 2.0), g, th::SIDE_TEXT());
            let (icon, text, col, _) = self.conn_line(cx);
            crate::icons::paint(p, Rect::from_center_size(pos2(x + 7.0, sr.center().y + 13.0), Vec2::splat(14.0)), icon, col);
            let mut tw = w - 19.0;
            if self.game_mode {
                tw -= 20.0;
                crate::icons::paint(p, Rect::from_center_size(pos2(x + w - 8.0, sr.center().y + 13.0), Vec2::splat(15.0)), Icon::Gamepad, th::SIDE_DIM());
            }
            let g = th::truncated(p, &text, th::num(th::SMALL), th::SIDE_DIM(), tw);
            p.galley(pos2(x + 19.0, sr.center().y + 13.0 - g.size().y / 2.0), g, th::SIDE_DIM());
            crate::icons::paint(p, Rect::from_center_size(pos2(sr.right() - 22.0, sr.center().y), Vec2::splat(16.0)), Icon::ChevronDown, th::SIDE_FAINT());
        }
        th::focus_ring(ui, &resp, sr.shrink(6.0), th::r_ctl());
        let tip = self.conn_line(cx).3;
        let game = self.game_mode;
        let resp = resp.on_hover_ui(|ui| {
            ui.label(tip);
            if game {
                ui.label(tr("前台是全屏游戏：VOC 界面少刷新、不做毛玻璃，把显卡和 CPU 留给游戏。语音照常。可以在 设置 → 外观 里关掉。"));
            }
        });
        if resp.clicked() {
            self.toggle_pop(Pop::Server, sr.shrink2(vec2(8.0, 4.0)));
        }
        // ---- 列表
        let foldable = !drawer;
        let list = Rect::from_min_max(pos2(r.left() + 8.0, sr.bottom()), pos2(r.right() - 8.0, r.bottom() - if foldable { 6.0 } else { 4.0 }));
        let mut c = ui.new_child(UiBuilder::new().max_rect(list).id_salt("side_list"));
        c.set_clip_rect(list.expand2(vec2(6.0, 0.0)).intersect(ui.clip_rect()));
        egui::ScrollArea::vertical().auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded).show(&mut c, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.update_row(ui);
            self.channel_list(ui, s, cx, list.height());
            ui.add_space(if foldable { 36.0 } else { 8.0 });
        });
        if foldable {
            let f = Rect::from_min_size(pos2(r.right() - 42.0, r.bottom() - 40.0), Vec2::splat(34.0));
            if self.fold_button(ui, f, Icon::Back, tr("收起频道栏")).clicked() {
                if self.stage.is_some() {
                    self.side_open_watch = false;
                } else {
                    self.cfg.side_strip = true;
                }
            }
        }
    }

    fn fold_button(&self, ui: &mut egui::Ui, r: Rect, icon: Icon, tip: &str) -> egui::Response {
        let resp = ui.interact(r, ui.scope_id().with(("fold", icon as u8)), Sense::click());
        let p = ui.painter();
        p.rect_filled(r, th::r_ctl(), if resp.hovered() { th::SIDE_SEL() } else { th::p().side });
        crate::icons::paint(p, r.shrink(9.0), icon, if resp.hovered() { th::SIDE_SEL_TEXT() } else { th::SIDE_FAINT() });
        th::focus_ring(ui, &resp, r, th::r_ctl());
        resp.on_hover_text(tip)
    }

    /// 有新版本 / 正在下载：左栏最上面一行（第 110-C-20 条）
    pub(crate) fn update_row(&mut self, ui: &mut egui::Ui) {
        use crate::update::UpdateState as U;
        let (text, frac, tip, act) = match self.updater.get() {
            U::Available { version, url, .. } => {
                let auto = self.updater.can_auto_install();
                let tip = if auto { tr("下载并安装，装好后自动重新打开（会断开当前语音）") } else { tr("打开下载页") };
                (tr!("更新到 {version}", "version" => version), None, tip.to_string(), Some((auto, url)))
            }
            U::Downloading { percent, .. } => (tr!("正在下载更新 {percent}%", "percent" => percent), Some(percent as f32 / 100.0), String::new(), None),
            _ => return,
        };
        ui.add_space(4.0);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), if act.is_some() { Sense::click() } else { Sense::hover() });
        let p = ui.painter();
        p.rect_filled(r, th::r_ctl(), if resp.hovered() { th::mix(th::ACCENT_SOFT(), th::ACCENT(), 0.12) } else { th::ACCENT_SOFT() });
        if let Some(f) = frac {
            let b = Rect::from_min_max(pos2(r.left() + 10.0, r.bottom() - 6.0), pos2(r.left() + 10.0 + (r.width() - 20.0) * f.clamp(0.0, 1.0), r.bottom() - 3.0));
            p.rect_filled(b, CornerRadius::same(2), th::ACCENT_TEXT());
        }
        crate::icons::paint(p, Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), Vec2::splat(18.0)), Icon::Download, th::ACCENT_TEXT());
        let g = th::truncated(p, &text, th::bold(th::BODY), th::ACCENT_TEXT(), r.width() - 48.0);
        p.galley(pos2(r.left() + 38.0, r.center().y - g.size().y / 2.0), g, th::ACCENT_TEXT());
        th::focus_ring(ui, &resp, r, th::r_ctl());
        let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
        if resp.clicked() {
            match act {
                Some((true, _)) => self.updater.install(ui.ctx().clone()),
                Some((false, url)) => ui.ctx().open_url(egui::OpenUrl::new_tab(url)),
                None => {}
            }
        }
    }

    fn channel_list(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, height: f32) {
        let live = cx.live();
        // ---- 「语音频道」+ 新建
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        ui.painter().text(pos2(r.left() + 10.0, r.bottom() - 13.0), Align2::LEFT_CENTER, tr("语音频道"), th::regular(th::SMALL), th::SIDE_FAINT());
        let plus = Rect::from_center_size(pos2(r.right() - 16.0, r.bottom() - 14.0), Vec2::splat(26.0));
        let pr = ui.interact(plus, ui.scope_id().with("new_channel"), if live { Sense::click() } else { Sense::hover() });
        if pr.hovered() && live {
            ui.painter().rect_filled(plus, th::r_ctl(), th::SIDE_SEL());
        }
        crate::icons::paint(ui.painter(), plus.shrink(5.0), Icon::Plus, if pr.hovered() { th::SIDE_SEL_TEXT() } else { th::SIDE_FAINT() });
        th::focus_ring(ui, &pr, plus, th::r_ctl());
        if pr.on_hover_text(tr("新建语音频道")).clicked() {
            self.adding_channel = !self.adding_channel;
        }
        if self.adding_channel && live {
            let r = ui.add_sized(
                vec2(ui.available_width(), 36.0),
                egui::TextEdit::singleline(&mut s.new_channel).hint_text(tr("新频道名，回车创建")).char_limit(32).align(Align2::LEFT_CENTER),
            );
            if !r.has_focus() && !r.lost_focus() && s.new_channel.is_empty() {
                r.request_focus();
            }
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
            if r.lost_focus() {
                if !esc && !s.new_channel.trim().is_empty() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    let name = std::mem::take(&mut s.new_channel);
                    s.send(ClientMsg::CreateChannel { name });
                }
                s.new_channel.clear();
                self.adding_channel = false;
            }
            ui.add_space(4.0);
        }
        // ---- 频道。高度够就把名字写出来，不够就只放小头像；没进频道时中间那页已经写了名字，这里只写人数
        let mut by_ch: HashMap<u32, Vec<(u32, String)>> = HashMap::new();
        for u in &s.users {
            if let Some(c) = u.channel_id {
                by_ch.entry(c).or_default().push((u.id, u.name.clone()));
            }
        }
        let idle: Vec<(u32, String)> = s.users.iter().filter(|u| u.channel_id.is_none()).map(|u| (u.id, u.name.clone())).collect();
        let half = |n: usize| n.div_ceil(2) as f32 * 30.0;
        let need: f32 = s.channels.iter().map(|c| 44.0 + by_ch.get(&c.id).filter(|_| cx.ch != Some(c.id)).map_or(0.0, |l| half(l.len()) + 8.0)).sum();
        let full = cx.ch.is_some() && need <= height - 36.0 - (36.0 + half(idle.len()));
        let channels = s.channels.clone();
        for (index, ch) in channels.iter().enumerate() {
            let here = cx.ch == Some(ch.id);
            let list = by_ch.get(&ch.id).map(Vec::as_slice).unwrap_or(&[]);
            let crowded = list.len() >= voc_proto::MAX_CHANNEL_USERS && !here;
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
            th::side_row_bg(ui, r, here, resp.hovered() && !crowded);
            {
                let p = ui.painter();
                let (fg, dim) = if here { (th::SIDE_SEL_TEXT(), th::SIDE_SEL_TEXT()) } else { (th::SIDE_DIM(), th::SIDE_FAINT()) };
                crate::icons::paint_nav(p, Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), Vec2::splat(20.0)), Icon::Speaker, if here { fg } else { th::SIDE_FAINT() });
                let mut rx = r.right() - 12.0;
                if crowded {
                    let g = p.layout_no_wrap(tr("满了").to_string(), th::regular(th::SMALL), dim);
                    rx -= g.size().x;
                    p.galley(pos2(rx, r.center().y - g.size().y / 2.0), g, dim);
                } else if here || full || cx.ch.is_none() {
                    if !list.is_empty() {
                        let g = p.layout_no_wrap(list.len().to_string(), th::num(th::SMALL), dim);
                        rx -= g.size().x;
                        p.galley(pos2(rx, r.center().y - g.size().y / 2.0), g, dim);
                    }
                    if here && list.iter().any(|(id, _)| cx.speaking.contains(id)) {
                        rx -= th::BARS_W + 8.0;
                        th::paint_bars(p, pos2(rx, r.center().y), fg, true);
                    }
                } else if !list.is_empty() {
                    let people: Vec<(u32, &str)> = list.iter().map(|(id, n)| (*id, n.as_str())).collect();
                    rx -= paint_stack(p, pos2(rx, r.center().y), &people, 3, 22.0, &cx.faces, dim);
                }
                let g = th::truncated(p, &ch.name, if here { th::bold(th::BODY) } else { th::regular(th::BODY) }, fg, rx - 8.0 - r.left() - 40.0);
                p.galley(pos2(r.left() + 40.0, r.center().y - g.size().y / 2.0), g, fg);
            }
            th::focus_ring(ui, &resp, r, th::r_ctl());
            if resp.clicked() && live {
                self.drawer = false;
                if here {
                    // 已经在这个频道：回到房间
                    self.swap_chat = false;
                    self.stage_off(s);
                } else if !crowded {
                    s.send(ClientMsg::JoinChannel { channel_id: ch.id });
                }
            }
            // 右键频道：改名 / 删除 / 排序（第 98-30 项，服务器认识才有）
            if chanadmin::chan2(s) && live {
                let mut act = None;
                resp.context_menu(|ui| act = chanadmin::channel_menu(ui, s, ch, index));
                match act {
                    Some(chanadmin::ChanAct::Rename(id, n)) => self.rename_channel = Some((id, n)),
                    Some(chanadmin::ChanAct::Delete(id, n)) => self.delete_channel = Some((id, n)),
                    Some(chanadmin::ChanAct::Move(id, i)) => s.send(ClientMsg::MoveChannel { channel_id: id, index: i }),
                    None => {}
                }
            }
            ui.add_space(2.0);
            if full && !here && !list.is_empty() {
                self.name_grid(ui, list, cx, 34.0);
                ui.add_space(6.0);
            }
        }
        // ---- 在线但没进频道的人（没进频道时自己也在里面）
        if !idle.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
            ui.painter().text(pos2(r.left() + 10.0, r.bottom() - 13.0), Align2::LEFT_CENTER, tr("在线，没进频道"), th::regular(th::SMALL), th::SIDE_FAINT());
            self.name_grid(ui, &idle, cx, 10.0);
        }
    }

    /// 两列「小头像 + 名字」，点一下出名片
    fn name_grid(&mut self, ui: &mut egui::Ui, list: &[(u32, String)], cx: &Cx, left: f32) {
        let w = ui.available_width();
        let cw = ((w - left - 6.0 - 6.0) / 2.0).max(40.0);
        for pair in list.chunks(2) {
            let (row, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
            for (k, (id, name)) in pair.iter().enumerate() {
                let r = Rect::from_min_size(pos2(row.left() + left + k as f32 * (cw + 6.0), row.top() + 1.0), vec2(cw, 28.0));
                let resp = ui.interact(r, ui.scope_id().with(("who", *id)), Sense::click());
                let open = self.pop.is_some_and(|x| x.0 == Pop::Card(*id));
                let p = ui.painter();
                if resp.hovered() || open {
                    p.rect_filled(r.expand2(vec2(4.0, 0.0)), th::r_ctl(), th::mix(th::p().side, th::SIDE_SEL(), 0.45));
                }
                let ar = Rect::from_center_size(pos2(r.left() + 11.0, r.center().y), Vec2::splat(22.0));
                let face = cx.faces.face(*id);
                th::paint_avatar(p, ar, name, &face, false);
                th::paint_badge(p, ar, face.status, th::p().side);
                let col = if resp.hovered() || open { th::SIDE_TEXT() } else { th::SIDE_DIM() };
                let g = th::truncated(p, name, th::regular(th::BODY), col, r.right() - ar.right() - 8.0);
                p.galley(pos2(ar.right() + 8.0, r.center().y - g.size().y / 2.0), g, col);
                th::focus_ring(ui, &resp, r, th::r_ctl());
                let shown = cx.faces.shown(*id);
                let clicked = resp.clicked() || resp.secondary_clicked();
                if let Some(t) = App::status_hover(&shown) {
                    resp.on_hover_text(t);
                }
                if clicked {
                    self.toggle_pop(Pop::Card(*id), r);
                }
            }
        }
    }

    /// 左栏收成的窄条：频道缩写 + 人数
    fn side_strip(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, drawer: bool) {
        let r = ui.max_rect();
        let lg = Rect::from_center_size(pos2(r.center().x, r.top() + 32.0), Vec2::splat(40.0));
        let resp = ui.interact(lg, ui.scope_id().with("server"), Sense::click());
        ui.painter().rect_filled(lg, th::r_ctl(), th::RAIL_ON());
        ui.painter().text(lg.center(), Align2::CENTER_CENTER, th::server_letter(&s.server_name), th::bold(th::H3), th::RAIL_ON_TEXT());
        let (_, text, col, tip) = self.conn_line(cx);
        if !cx.live() || col == side_warn() {
            // 连接有问题时右下角一个点，不用展开也看得见
            ui.painter().circle(lg.right_bottom() - vec2(2.0, 2.0), 5.0, col, Stroke::new(2.0, th::p().side));
        }
        th::focus_ring(ui, &resp, lg, th::r_ctl());
        if resp.on_hover_text(format!("{}\n{text}\n{tip}", s.server_name)).clicked() {
            self.toggle_pop(Pop::Server, lg);
        }
        let foot = r.bottom() - 46.0;
        // 有新版本：窄条里也看得到
        let mut list_bottom = foot;
        if let crate::update::UpdateState::Available { version, url, .. } = self.updater.get() {
            let b = Rect::from_center_size(pos2(r.center().x, foot - 24.0), Vec2::splat(40.0));
            let resp = ui.interact(b, ui.scope_id().with("update"), Sense::click());
            ui.painter().rect_filled(b, th::r_ctl(), th::ACCENT_SOFT());
            crate::icons::paint(ui.painter(), b.shrink(10.0), Icon::Download, th::ACCENT_TEXT());
            if resp.on_hover_text(tr!("更新到 {version}", "version" => version)).clicked() {
                if self.updater.can_auto_install() {
                    self.updater.install(ui.ctx().clone());
                } else {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            }
            list_bottom -= 50.0;
        }
        let list = Rect::from_min_max(pos2(r.left(), lg.bottom() + 12.0), pos2(r.right(), list_bottom));
        let mut c = ui.new_child(UiBuilder::new().max_rect(list).id_salt("strip_list"));
        c.set_clip_rect(list.intersect(ui.clip_rect()));
        let channels = s.channels.clone();
        egui::ScrollArea::vertical().auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut c, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for ch in &channels {
                let here = cx.ch == Some(ch.id);
                let people: Vec<&str> = s.users.iter().filter(|u| u.channel_id == Some(ch.id)).map(|u| u.name.as_str()).collect();
                let crowded = people.len() >= voc_proto::MAX_CHANNEL_USERS && !here;
                let (cell, resp) = ui.allocate_exact_size(vec2(list.width(), 50.0), Sense::click());
                let b = Rect::from_center_size(cell.center(), Vec2::splat(50.0));
                th::side_row_bg(ui, b, here, resp.hovered() && !crowded);
                let p = ui.painter();
                let fg = if here { th::SIDE_SEL_TEXT() } else { th::SIDE_DIM() };
                p.text(pos2(b.center().x, b.center().y - 8.0), Align2::CENTER_CENTER, short_name(&ch.name), th::bold(th::BODY), fg);
                let n = if people.is_empty() { tr("空").to_string() } else { people.len().to_string() };
                p.text(pos2(b.center().x, b.center().y + 11.0), Align2::CENTER_CENTER, n, th::num(th::SMALL), if here { fg } else { th::SIDE_FAINT() });
                th::focus_ring(ui, &resp, b, th::r_ctl());
                let tip = if people.is_empty() { ch.name.clone() } else { format!("{}\n{}", ch.name, people.join(tr("、"))) };
                if resp.on_hover_text(tip).clicked() && cx.live() {
                    if here {
                        self.swap_chat = false;
                        self.stage_off(s);
                    } else if !crowded {
                        s.send(ClientMsg::JoinChannel { channel_id: ch.id });
                    }
                }
            }
        });
        let f = Rect::from_center_size(pos2(r.center().x, r.bottom() - 24.0), Vec2::splat(34.0));
        if self.fold_button(ui, f, Icon::ChevronRight, tr("展开频道栏")).clicked() {
            if drawer {
                self.drawer = true;
            } else if self.stage.is_some() {
                self.side_open_watch = true;
            } else {
                self.cfg.side_strip = false;
            }
        }
    }

    /// 窄窗口里从左边滑出来的频道栏
    fn side_drawer(&mut self, ctx: &egui::Context, full: Rect, s: &mut Session, cx: &Cx) {
        let mut close = false;
        egui::Area::new(egui::Id::unique("side_drawer")).order(egui::Order::Middle).fixed_pos(full.min).show(ctx, |ui| {
            let scrim = ui.interact(full, ui.scope_id().with("scrim"), Sense::click());
            ui.painter().rect_filled(full, CornerRadius::ZERO, Color32::from_black_alpha(120));
            let r = Rect::from_min_size(full.min, vec2(DRAWER_W.min(full.width() - 48.0), full.height()));
            // 抽屉自己接住点击，不让它落到后面的遮罩上
            ui.interact(r, ui.scope_id().with("drawer_bg"), Sense::click());
            ui.painter().rect_filled(r, CornerRadius::ZERO, th::p().side);
            let mut c = ui.new_child(UiBuilder::new().max_rect(r).id_salt("drawer"));
            c.set_clip_rect(r);
            self.side(&mut c, s, cx, true);
            close = scrim.clicked() && self.pop.is_none();
        });
        if close || (self.pop.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
            self.drawer = false;
        }
    }

    // ============================================================ 底部一条

    /// 按钮有多宽：现在的字和另一种状态的字里取宽的，变成「共享中」时位置不动
    fn dock(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, a: &mut Acts, g: &Geo, room_seen: bool, chat_seen: bool) {
        let bar = ui.max_rect();
        let cy = bar.center().y;
        let icons = g.narrow || g.bar < 60.0 || th::console_icons_only();
        let bh = if g.narrow || g.bar < 60.0 { 44.0 } else { 52.0 };
        let fit = |ui: &egui::Ui, min: f32, labels: &[&str]| -> f32 {
            if icons {
                return if g.narrow { 42.0 } else { min.min(56.0) };
            }
            let w = labels.iter().map(|l| ui.painter().layout_no_wrap(l.to_string(), th::bold(th::SMALL), Color32::PLACEHOLDER).size().x).fold(0.0, f32::max);
            (w + 14.0).clamp(min, 104.0)
        };
        let (big, small, gap, sep, off) = if g.narrow { (42.0, 42.0, 2.0, 6.0, 6.0) } else if g.mid { (62.0, 50.0, 3.0, 10.0, 10.0) } else { (78.0, 60.0, 6.0, 22.0, 18.0) };
        let arrow = if g.narrow { 0.0 } else { 22.0 };
        let wm = fit(ui, small, &[trc("闭麦@@按钮"), trc("已闭麦@@按钮")]);
        let wd = fit(ui, small, &[trc("静音@@按钮"), trc("已静音@@按钮")]);
        let ws = fit(ui, big, &[tr("共享屏幕"), tr("共享中")]);
        let wu = fit(ui, big, &[tr("伴奏"), tr("放伴奏中")]);
        let wc = fit(ui, big, &[tr("摄像头"), tr("开着摄像头")]);
        let wl = fit(ui, if g.narrow { 50.0 } else if g.mid { 60.0 } else { 80.0 }, &[tr("离开")]);
        let we = fit(ui, if g.mid { 50.0 } else { 62.0 }, &[tr("聊天")]);
        let wg = fit(ui, if g.mid { 50.0 } else { 62.0 }, &[tr("设置")]);
        let total = wm + arrow + gap + wd + arrow + sep + ws + gap + wu + gap + wc + off + wl;
        let pad = if g.narrow { 6.0 } else { 12.0 };
        let right_w = we + wg + 4.0;
        // 尽量放正中；窗口窄时往左让，给右边的聊天、设置留出位置
        let x0 = (bar.center().x - total / 2.0).min(bar.right() - pad - right_w - 8.0 - total).max(bar.left() + 2.0).round();
        let at = |x: f32, w: f32| Rect::from_min_size(pos2(x, (cy - bh / 2.0).round()), vec2(w, bh));

        // ---------------- 左边：自己和状态
        let left = Rect::from_min_max(pos2(bar.left() + pad, bar.top()), pos2(x0 - 10.0, bar.bottom()));
        if left.width() >= 38.0 {
            self.dock_me(ui, s, cx, left, g, room_seen);
        }

        // ---------------- 中间：语音按钮
        let muted = self.settings.muted.load(Ordering::Relaxed);
        let deaf = self.settings.deafened.load(Ordering::Relaxed);
        let mut x = x0;
        // 闭麦 + 选麦克风
        let off_m = muted || deaf;
        let mic_all = at(x, wm + arrow);
        if off_m && arrow > 0.0 {
            ui.painter().rect_filled(mic_all, th::r_btn(), th::RED_SOFT());
        }
        let mk = self.cfg.mute_key.label();
        let r = th::bar_button(ui, at(x, wm), if off_m { Icon::MicOff } else { Icon::Mic }, if muted { trc("已闭麦@@按钮") } else { trc("闭麦@@按钮") }, if off_m { Btn::Danger } else { Btn::Normal }, icons)
            .on_hover_text(if muted { tr!("打开麦克风（{mk}）", "mk" => mk) } else if deaf { tr("静音时麦克风也关着").to_string() } else { tr!("闭麦（{mk}）", "mk" => mk) });
        if r.clicked() {
            self.settings.muted.store(!muted, Ordering::Relaxed);
            a.toggled = true;
        }
        x += wm;
        if arrow > 0.0 && self.arrow_button(ui, at(x, arrow), off_m, "mic", tr("换麦克风、调音量")).clicked() {
            self.toggle_pop(Pop::Mic, mic_all);
            a.refresh_devices |= self.pop.is_some() && self.input_devices.is_empty();
        }
        if !off_m {
            // 自己的音量（第 110-C-7 条）
            let db = if self.demo.active { -28.0 } else { self.settings.input_level_db.get() };
            let lv = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
            let t = Rect::from_min_max(pos2(mic_all.left() + 12.0, mic_all.bottom() - 3.0), pos2(mic_all.right() - 10.0, mic_all.bottom()));
            ui.painter().rect_filled(t, CornerRadius::same(2), th::BORDER());
            ui.painter().rect_filled(Rect::from_min_size(t.min, vec2(t.width() * lv, 3.0)), CornerRadius::same(2), th::SPEAK());
        }
        x += arrow + gap;
        // 静音 + 选扬声器
        let spk_all = at(x, wd + arrow);
        if deaf && arrow > 0.0 {
            ui.painter().rect_filled(spk_all, th::r_btn(), th::RED_SOFT());
        }
        let dk = self.cfg.deafen_key.label();
        let r = th::bar_button(ui, at(x, wd), if deaf { Icon::HeadphonesOff } else { Icon::Headphones }, if deaf { trc("已静音@@按钮") } else { trc("静音@@按钮") }, if deaf { Btn::Danger } else { Btn::Normal }, icons)
            .on_hover_text(if deaf { tr!("取消静音（{dk}）", "dk" => dk) } else { tr!("静音：听不到别人（{dk}）", "dk" => dk) });
        if r.clicked() {
            self.settings.deafened.store(!deaf, Ordering::Relaxed);
            a.toggled = true;
        }
        x += wd;
        if arrow > 0.0 && self.arrow_button(ui, at(x, arrow), deaf, "spk", tr("换扬声器、调所有人的音量")).clicked() {
            self.toggle_pop(Pop::Speaker, spk_all);
            a.refresh_devices |= self.pop.is_some() && self.output_devices.is_empty();
        }
        if !g.narrow && !g.mid {
            let lx = (x + arrow + sep / 2.0).round();
            ui.painter().vline(lx, cy - 14.0..=cy + 14.0, Stroke::new(1.0, th::BORDER()));
        }
        x += arrow + sep;
        // 没进频道：这三个用不了，变淡；「离开」不显示但位置留着
        let room = cx.ch.is_some() && cx.live();
        let st = |on: bool| if !room { Btn::Off } else if on { Btn::On } else { Btn::Normal };
        let cam_on = self.sharer.as_ref().is_some_and(|x| x.cfg.camera.is_some());
        let screen_on = self.sharer.is_some() && !cam_on;
        let rs = at(x, ws);
        let r = th::bar_button(ui, rs, Icon::Screen, if screen_on { tr("共享中") } else { tr("共享屏幕") }, st(screen_on), icons);
        if room && r.clicked() {
            if screen_on {
                self.toggle_pop(Pop::Share, rs);
            } else {
                if self.sharer.is_none() && self.share_pick_camera {
                    self.share_pick_camera = false;
                    self.cfg.share.camera = None;
                }
                self.pop = None;
                self.show_share = true;
            }
        }
        x += ws + gap;
        let ru = at(x, wu);
        let music_on = self.music.is_some();
        let r = th::bar_button(ui, ru, Icon::Music, if music_on { tr("放伴奏中") } else { tr("伴奏") }, st(music_on), icons);
        if room && r.on_hover_text(tr("把某个程序的声音放给频道里的人")).clicked() {
            self.toggle_pop(Pop::Music, ru);
            if self.pop.is_some() && !self.demo.active {
                self.music_apps = crate::loopback::audio_apps();
            }
        }
        x += wu + gap;
        let rc = at(x, wc);
        let r = th::bar_button(ui, rc, Icon::Camera, if cam_on { tr("开着摄像头") } else { tr("摄像头") }, st(cam_on), icons);
        if room && r.on_hover_text(tr("共享摄像头给频道里的人")).clicked() {
            if cam_on {
                self.toggle_pop(Pop::Share, rc);
            } else {
                if self.sharer.is_none() {
                    super::sharedlg::pick_camera_source(&mut self.share_pick_camera, &mut self.share_pick_window, &mut self.cameras, &mut self.cfg.share);
                }
                self.pop = None;
                self.show_share = true;
            }
        }
        x += wc + off;
        if room && th::bar_button(ui, at(x, wl), Icon::Leave, tr("离开"), Btn::Leave, icons).on_hover_text(tr("离开语音频道")).clicked() {
            s.send(ClientMsg::LeaveChannel);
        }

        // ---------------- 右边：聊天、设置
        let gear = at(bar.right() - pad - wg, wg);
        let r = th::bar_button(ui, gear, Icon::Settings, tr("设置"), if self.show_settings { Btn::On } else { Btn::Normal }, icons);
        if r.clicked() {
            self.pop = None;
            self.show_settings = !self.show_settings;
            // 截图、脚本里设过的页不变；手动打开时停在上次看的那一页
        }
        let cb = at(gear.left() - 4.0 - we, we);
        let unread = if chat_seen { 0 } else { s.unread_total() };
        let r = th::bar_button(ui, cb, Icon::Chat, tr("聊天"), if chat_seen { Btn::On } else { Btn::Normal }, icons);
        if unread > 0 {
            th::paint_count(ui.painter(), pos2(cb.center().x + 15.0, cb.top() + 9.0), unread);
        }
        if r.on_hover_text(if chat_seen { tr("收起聊天") } else { tr("打开聊天") }).clicked() {
            self.pop = None;
            if self.show_settings {
                self.show_settings = false;
            } else if bar.width() + 20.0 < 880.0 {
                self.swap_chat = !self.swap_chat;
            } else {
                self.cfg.chat_open = !self.cfg.chat_open;
            }
        }
        // 聊天收起来时：最后一句是谁说的什么（第 110-C-19 条）
        let room_for = cb.left() - 14.0 - (x0 + total);
        if unread > 0 && !g.mid && room_for > 120.0 {
            if let Some((who, text, tab)) = s.last_unread() {
                let w = room_for.min(280.0);
                let r = Rect::from_center_size(pos2(cb.left() - 10.0 - w / 2.0, cy), vec2(w, 32.0));
                let resp = ui.interact(r, ui.scope_id().with("last_msg"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let p = ui.painter();
                let av = Rect::from_center_size(pos2(r.left() + 17.0, r.center().y), Vec2::splat(22.0));
                let line = th::truncated(p, &tr!("{who}：{text}", "who" => who, "text" => text), th::regular(th::SMALL), th::TEXT(), w - 44.0);
                // 只占字那么宽，靠右
                let used = 44.0 + line.size().x;
                let r = Rect::from_min_max(pos2(r.right() - used, r.top()), r.max);
                let av = av.translate(vec2(r.left() - (av.left() - 6.0), 0.0));
                p.rect_filled(r, CornerRadius::same(16), if resp.hovered() { th::HOVER() } else { th::RAISED() });
                th::paint_avatar(p, av, &who, &cx.faces.face_of(&who), false);
                p.galley(pos2(av.right() + 7.0, r.center().y - line.size().y / 2.0), line, th::TEXT());
                if resp.clicked() {
                    s.tab = tab;
                    self.show_settings = false;
                    self.open_chat(bar.width() + 20.0);
                }
            }
        }

        // ---------------- 闭着麦说话（第 110-C-6 条）：在闭麦按钮上方提醒
        if muted && !deaf && room && self.muted_talking() {
            self.muted_bubble(ui, mic_all, bar, a);
        }
    }

    /// 打开聊天（宽窗口开右栏，窄窗口换成聊天）
    pub(crate) fn open_chat(&mut self, width: f32) {
        self.drawer = false;
        if width < 880.0 {
            self.swap_chat = true;
        } else {
            self.cfg.chat_open = true;
        }
    }

    fn arrow_button(&self, ui: &mut egui::Ui, r: Rect, off: bool, id: &str, tip: &str) -> egui::Response {
        let resp = ui.interact(r, ui.scope_id().with(("arrow", id)), Sense::click());
        let p = ui.painter();
        if resp.hovered() && !off {
            p.rect_filled(r, th::r_btn(), th::RAISED());
        }
        crate::icons::paint(p, Rect::from_center_size(r.center(), Vec2::splat(14.0)), Icon::ChevronUp, if off { th::RED() } else if resp.hovered() { th::TEXT() } else { th::TEXT_FAINT() });
        th::focus_ring(ui, &resp, r, th::r_btn());
        resp.on_hover_text(tip)
    }

    fn dock_me(&mut self, ui: &mut egui::Ui, s: &Session, cx: &Cx, r: Rect, g: &Geo, room_seen: bool) {
        let cy = r.center().y;
        let face = cx.faces.face(cx.me);
        let ava = Rect::from_center_size(pos2(r.left() + 19.0, cy), Vec2::splat(38.0));
        let wide = !g.mid && r.width() > 110.0;
        // 名字、状态各多宽（最多 150），后面还要放「谁正在说话」
        let (name_g, st_g) = {
            let p = ui.painter();
            let st = voc_i18n::trc(profile::STATUS_NAMES[self.my_status().min(2) as usize]);
            let st = if self.cfg.status_text.trim().is_empty() { st.to_string() } else { self.cfg.status_text.trim().to_string() };
            let w = (r.width() - 58.0).clamp(20.0, 150.0);
            (th::truncated(p, &cx.my_name, th::bold(th::BODY), th::TEXT(), w), th::truncated(p, &st, th::regular(th::SMALL), th::TEXT_DIM(), w - 18.0))
        };
        let text_w = name_g.size().x.max(st_g.size().x + 18.0);
        let hit = if wide { Rect::from_min_max(pos2(r.left() - 4.0, cy - 24.0), pos2(ava.right() + 16.0 + text_w, cy + 24.0)) } else { ava.expand(3.0) };
        let resp = ui.interact(hit, ui.scope_id().with("me"), Sense::click());
        let p = ui.painter();
        if resp.hovered() || self.pop.is_some_and(|x| x.0 == Pop::Status) {
            p.rect_filled(hit, th::r_btn(), th::RAISED());
        }
        th::paint_avatar(p, ava, &cx.my_name, &face, false);
        th::paint_badge(p, ava, face.status, th::p().panel);
        if cx.speaking.contains(&cx.me) {
            th::paint_ring(p, ava, 2.0, 2.0, th::SPEAK());
        }
        if wide {
            let x = ava.right() + 11.0;
            p.galley(pos2(x, cy - name_g.size().y + 1.0), name_g, th::TEXT());
            let sw = st_g.size().x;
            p.galley(pos2(x, cy + 2.0), st_g, th::TEXT_DIM());
            crate::icons::paint(p, Rect::from_center_size(pos2(x + sw + 10.0, cy + 11.0), Vec2::splat(12.0)), Icon::ChevronDown, th::TEXT_FAINT());
        }
        th::focus_ring(ui, &resp, hit, th::r_btn());
        let clicked = resp.clicked() || resp.secondary_clicked();
        resp.on_hover_text(tr!("切换在线状态（你的编号 #{0}）", "0" => s.user_id));
        if clicked {
            self.toggle_pop(Pop::Status, hit);
        }
        // 看不到房间时（设置、窄窗口里看聊天）：谁在说话
        if room_seen || cx.ch.is_none() {
            return;
        }
        let Some(u) = s.users.iter().find(|u| u.id != cx.me && u.channel_id == cx.ch && cx.speaking.contains(&u.id)) else { return };
        let x = hit.right() + 14.0;
        let left = r.right() - x;
        if left < 30.0 {
            return;
        }
        let p = ui.painter();
        let ar = Rect::from_center_size(pos2(x + 14.0, cy), Vec2::splat(28.0));
        th::paint_avatar(p, ar, &u.name, &cx.faces.face(u.id), false);
        th::paint_ring(p, ar, 2.0, 2.0, th::SPEAK());
        if left > 90.0 {
            let g = th::truncated(p, &tr!("{0} 正在说话", "0" => u.name), th::regular(th::SMALL), th::TEXT_DIM(), left - 38.0);
            p.galley(pos2(ar.right() + 9.0, cy - g.size().y / 2.0), g, th::TEXT_DIM());
        }
    }

    /// 刚才几秒里闭着麦在说话（只在本机判断，不发出去）
    fn muted_talking(&self) -> bool {
        self.demo.active && std::env::var_os("VOC_DEMO_MUTED").is_some() || voice::muted_talking()
    }

    fn muted_bubble(&mut self, ui: &mut egui::Ui, mic: Rect, bar: Rect, a: &mut Acts) {
        let ctx = ui.ctx().clone();
        let mut open = false;
        let anchor = pos2(mic.center().x.max(bar.left() + 190.0), mic.top() - 12.0);
        egui::Area::new(egui::Id::unique("muted_bubble")).order(egui::Order::Middle).pivot(Align2::CENTER_BOTTOM).fixed_pos(anchor).constrain(true).show(&ctx, |ui| {
            egui::Frame::new().fill(th::BAD_FILL()).corner_radius(th::r_card()).inner_margin(egui::Margin { left: 15, right: 9, top: 8, bottom: 8 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    crate::icons::show(ui, Icon::MicOff, 18.0, Color32::WHITE);
                    ui.label(RichText::new(tr("你闭着麦，大家听不到你")).b().color(Color32::WHITE));
                    let b = egui::Button::new(RichText::new(tr("打开麦克风")).b().color(th::BAD_FILL())).fill(Color32::WHITE).stroke(Stroke::NONE).corner_radius(th::r_ctl()).min_size(vec2(0.0, 30.0));
                    open = ui.add(b).clicked();
                });
            });
        });
        if open {
            self.settings.muted.store(false, Ordering::Relaxed);
            a.toggled = true;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    // ============================================================ 小工具

    /// 打开一个从按钮旁弹出的面板；已经开着就关掉
    pub(crate) fn toggle_pop(&mut self, p: Pop, anchor: Rect) {
        self.pop = if self.pop.is_some_and(|x| x.0 == p) { None } else { Some((p, anchor)) };
    }

    /// 开始 / 停止看某人的共享
    pub(crate) fn watch(&mut self, s: &Session, id: u32, on: bool) {
        // 低带宽模式下默认看低画质层
        let low = on && self.cfg.low_bandwidth;
        s.send(ClientMsg::Watch { target: id, on, low, route: 0, cursor: true });
        if on {
            if let Some(view) = self.voice.video.watch(id, true) {
                self.views.insert(id, crate::app::Viewer::new_ref(view, low, 0));
            }
        } else {
            self.views.remove(&id);
            self.voice.video.watch(id, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_follow_window_width() {
        let at = |w: f32, h: f32| geo(vec2(w, h), true, false, None, None);
        // 普通窗口：三栏都在
        let g = at(1280.0, 766.0);
        assert_eq!((g.side, g.chat, g.bar, g.strip), (248.0, 326.0, 68.0, false));
        // 大屏：聊天更宽
        assert_eq!(at(1440.0, 866.0).chat, 360.0);
        assert_eq!((at(1920.0, 1006.0).side, at(1920.0, 1006.0).chat), (288.0, 384.0));
        assert_eq!(at(2560.0, 1406.0).chat, 440.0);
        // 变窄：左栏收成窄条 → 聊天和房间换着看 → 左栏进抽屉
        assert_eq!((at(1000.0, 700.0).side, at(1000.0, 700.0).chat), (68.0, 326.0));
        assert_eq!((at(820.0, 700.0).side, at(820.0, 700.0).chat), (68.0, 0.0));
        let g = at(420.0, 700.0);
        assert!(g.narrow && g.side == 0.0 && g.chat == 0.0 && g.bar == 58.0);
        // 矮窗口：底部一条矮一点
        assert_eq!(at(1280.0, 520.0).bar, 58.0);
        // 拖过的宽度有上下限，中间至少留 400
        let g = geo(vec2(1280.0, 766.0), true, false, Some(999.0), Some(999.0));
        assert_eq!((g.side, g.chat), (360.0, 520.0));
        let g = geo(vec2(1280.0, 766.0), true, false, Some(10.0), Some(10.0));
        assert_eq!((g.side, g.chat), (SIDE_RANGE.0, CHAT_RANGE.0));
        // 聊天收起
        assert_eq!(geo(vec2(1280.0, 766.0), false, false, None, None).chat, 0.0);
    }

    #[test]
    fn short_channel_names() {
        assert_eq!(short_name("开黑一号"), "一号");
        assert_eq!(short_name("大厅"), "大厅");
        assert_eq!(short_name("Ranked"), "Ran");
        assert_eq!(short_name("空"), "空");
    }
}
