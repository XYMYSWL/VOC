//! 从按钮、头像旁边弹出的小窗（第 110-C-5 / 9 条）：名片、麦克风、扬声器、伴奏、正在共享、服务器、在线状态。
//! 贴着点的地方出来，点外面或按 Esc 收起。

use super::shell::{Acts, Cx, Pop};
use super::*;
use crate::icons::Icon;
use crate::theme::{self as th, BoldText};
use eframe::egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Rect, RichText, Sense, Vec2};
use voc_i18n::{tr, trc};

/// 标题一行：字 + 右边的关闭。返回点了关闭没有
fn head(ui: &mut egui::Ui, title: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).b().size(th::H3));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            close = th::icon_button_sized(ui, Icon::Close, tr("关闭"), th::Tone::Normal, 30.0, 16.0).clicked();
        });
    });
    close
}

/// 「说话 ———○—— 100%」一行
fn vol_row(ui: &mut egui::Ui, label: &str, gain: &mut f32, tip: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let p = ui.painter();
    let g = th::truncated(p, label, th::regular(th::BODY), th::TEXT(), 66.0);
    p.galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, th::TEXT());
    if !tip.is_empty() {
        resp.on_hover_text(tip);
    }
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.left() + 72.0, r.top()), r.max)).id_salt(("vol", label)).layout(Layout::left_to_right(Align::Center)));
    let w = c.available_width() - th::NUM_W;
    th::volume(&mut c, gain, w, true, false).changed()
}

/// 点得动的一行：图标、字、右边的小字
fn link_row(ui: &mut egui::Ui, icon: Icon, text: &str, right: &str, col: Color32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r.expand2(vec2(8.0, 0.0)), th::r_ctl(), th::HOVER());
    }
    crate::icons::paint(p, Rect::from_center_size(pos2(r.left() + 9.0, r.center().y), Vec2::splat(17.0)), icon, col);
    let rg = th::truncated(p, right, th::regular(th::SMALL), th::TEXT_FAINT(), r.width() * 0.5);
    let rw = rg.size().x;
    p.galley(pos2(r.right() - rw, r.center().y - rg.size().y / 2.0), rg, th::TEXT_FAINT());
    let g = th::truncated(p, text, th::regular(th::BODY), if col == th::RED() { col } else { th::TEXT() }, r.width() - 36.0 - rw);
    p.galley(pos2(r.left() + 27.0, r.center().y - g.size().y / 2.0), g, th::TEXT());
    th::focus_ring(ui, &resp, r, th::r_ctl());
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 名片上的大按钮：图标在上，字在下
fn tile_button(ui: &mut egui::Ui, w: f32, icon: Icon, text: &str, enabled: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 58.0), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    p.rect_filled(r, th::r_btn(), if resp.hovered() && enabled { th::HOVER() } else { th::RAISED() });
    let col = if enabled { th::TEXT() } else { th::TEXT_FAINT() };
    crate::icons::paint(p, Rect::from_center_size(pos2(r.center().x, r.top() + 20.0), Vec2::splat(19.0)), icon, col);
    let g = th::truncated(p, text, th::regular(th::SMALL), col, w - 8.0);
    p.galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() - 12.0 - g.size().y / 2.0 - 4.0), g, col);
    th::focus_ring(ui, &resp, r, th::r_btn());
    resp
}

/// 音量条：一格一格的；thr = 语音激活的门槛画一条竖线
pub(crate) fn meter(ui: &mut egui::Ui, level_db: f32, thr_db: Option<f32>, active: bool, n: usize) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
    let pos = |db: f32| ((db + 80.0) / 80.0).clamp(0.0, 1.0);
    let lit = (pos(level_db) * n as f32).round() as usize;
    let gap = 2.0;
    let w = (r.width() - gap * (n as f32 - 1.0)) / n as f32;
    let p = ui.painter();
    for i in 0..n {
        let c = Rect::from_min_size(pos2(r.left() + i as f32 * (w + gap), r.top() + 1.0), vec2(w, 14.0));
        let col = if i >= lit {
            th::RAISED()
        } else if i as f32 / n as f32 > 0.9 {
            th::RED()
        } else if active {
            th::SPEAK()
        } else {
            th::TEXT_FAINT()
        };
        p.rect_filled(c, CornerRadius::same(2), col);
    }
    if let Some(t) = thr_db {
        let x = r.left() + r.width() * pos(t);
        p.rect_filled(Rect::from_center_size(pos2(x, r.center().y), vec2(2.5, 20.0)), CornerRadius::same(1), th::TEXT());
    }
}

impl App {
    pub(crate) fn popovers(&mut self, ctx: &egui::Context, full: Rect, s: &mut Session, cx: &Cx, a: &mut Acts) {
        let Some((pop, anchor)) = self.pop else { return };
        // 人走了、不在共享了：收起
        let gone = match pop {
            Pop::Card(id) => !s.users.iter().any(|u| u.id == id),
            Pop::Share => self.sharer.is_none(),
            _ => false,
        };
        if gone || !cx.live() && !matches!(pop, Pop::Server | Pop::Mic | Pop::Speaker) {
            self.pop = None;
            return;
        }
        let w: f32 = if matches!(pop, Pop::Server | Pop::Status) { 272.0 } else { 324.0 };
        let safe = full.shrink(8.0);
        // 底下一条的按钮：往上弹、对着按钮居中；其他地方：在旁边，右边放不下就放左边，都放不下就盖在上面
        let (pivot, at) = if anchor.top() > full.bottom() - 110.0 {
            (Align2::CENTER_BOTTOM, pos2(anchor.center().x.clamp(safe.left() + w / 2.0, (safe.right() - w / 2.0).max(safe.left() + w / 2.0)), anchor.top() - 10.0))
        } else if anchor.right() + 10.0 + w <= safe.right() {
            (Align2::LEFT_TOP, pos2(anchor.right() + 10.0, anchor.top()))
        } else if anchor.left() - 10.0 - w >= safe.left() {
            (Align2::RIGHT_TOP, pos2(anchor.left() - 10.0, anchor.top()))
        } else {
            (Align2::CENTER_TOP, pos2(anchor.center().x, (anchor.top() + 44.0).min(safe.bottom() - 120.0)))
        };
        let mut close = false;
        let r = egui::Area::new(egui::Id::unique("popover"))
            .order(egui::Order::Middle)
            .pivot(pivot)
            .fixed_pos(at)
            .constrain_to(safe)
            .fade_in(true)
            .show(ctx, |ui| {
                th::pop_frame().show(ui, |ui| {
                    ui.set_width(w - 32.0);
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    egui::ScrollArea::vertical().max_height((safe.height() - 40.0).max(160.0)).auto_shrink([false, true]).show(ui, |ui| {
                        close = match pop {
                            Pop::Card(id) => self.pop_card(ui, s, cx, id),
                            Pop::Mic => self.pop_mic(ui, a),
                            Pop::Speaker => self.pop_speaker(ui, a),
                            Pop::Music => self.pop_music(ui, a),
                            Pop::Share => self.pop_share(ui, s, cx, a),
                            Pop::Server => self.pop_server(ui, s, cx, a),
                            Pop::Status => {
                                a.look_changed |= profile::status_menu(ui, &mut self.cfg, &mut self.auto_away);
                                th::row_line(ui);
                                let hit = link_row(ui, Icon::User, tr("头像、称号、名字颜色"), "", th::TEXT_DIM()).clicked();
                                if hit {
                                    self.open_settings(settings::PROFILE);
                                }
                                hit
                            }
                        };
                    });
                });
            })
            .response;
        // 点外面、按 Esc 收起。下拉框开着时先收下拉框；点的是弹出它的那个按钮，由按钮自己收
        let menu_open = egui::Popup::is_any_open(ctx);
        let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !r.rect.contains(p) && !anchor.contains(p)));
        if close || !menu_open && (outside || ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
            // 弹出它的动作里又开了别的（在线状态 → 设置）就不动
            if self.pop.is_some_and(|x| x.0 == pop) {
                self.pop = None;
            }
        }
    }

    /// 打开设置的某一页
    pub(crate) fn open_settings(&mut self, tab: u8) {
        self.settings_tab = tab;
        self.show_settings = true;
        self.pop = None;
        self.drawer = false;
    }

    // ============================================================ 名片

    /// 音量在最上面，然后私聊 / 发文件 / 设为指挥，线路、安全码折起来
    fn pop_card(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, id: u32) -> bool {
        let Some(u) = s.users.iter().find(|u| u.id == id).cloned() else { return true };
        let me = id == cx.me;
        let here = cx.ch.is_some() && u.channel_id == cx.ch;
        let shown = cx.faces.shown(id);
        let ch = s.channels.iter().find(|c| Some(c.id) == u.channel_id).cloned();
        let commander = ch.as_ref().is_some_and(|c| c.commander == Some(id));
        let mut close = false;
        // ---------------- 头像、名字、现在在做什么
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 13.0;
            let face = cx.faces.face(id);
            th::avatar(ui, &u.name, 58.0, cx.speaking.contains(&id), &face, th::p().panel);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    let tag = if commander { Some(tr("指挥").to_string()) } else { shown.title.clone() };
                    let room = ui.available_width() - 34.0 - if tag.is_some() { 66.0 } else { 0.0 };
                    let g = th::truncated(ui.painter(), &u.name, th::bold(th::H2), shown.color.map(th::chosen_name_color).unwrap_or(th::TEXT()), room);
                    ui.add(egui::Label::new(g).selectable(false));
                    if let Some(t) = tag {
                        th::pill(ui, t, th::TEXT_DIM(), th::RAISED());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close |= th::icon_button_sized(ui, Icon::Close, tr("关闭"), th::Tone::Normal, 28.0, 15.0).clicked();
                    });
                });
                let doing = if cx.speaking.contains(&id) {
                    tr("正在说话").to_string()
                } else if u.channel_id.is_none() {
                    tr("没进频道").to_string()
                } else if u.deafened {
                    tr("静音中，听不到大家").to_string()
                } else if u.muted {
                    tr("闭着麦").to_string()
                } else if here {
                    tr("在这个频道").to_string()
                } else {
                    tr!("在 {0}", "0" => ch.as_ref().map(|c| c.name.as_str()).unwrap_or("?"))
                };
                let st = App::status_hover(&shown);
                let line = match st {
                    Some(t) => format!("{doing} · {t}"),
                    None => doing,
                };
                let g = th::truncated(ui.painter(), &line, th::regular(th::SMALL), th::TEXT_DIM(), ui.available_width());
                ui.add(egui::Label::new(g).selectable(false));
            });
        });
        ui.add_space(6.0);
        if me {
            return self.card_me(ui, cx) || close;
        }
        // ---------------- 身份变了：先核对
        let e2e = cx.e2e.get(&id).cloned();
        if matches!(e2e, Some((Trust::Changed, _, _))) {
            egui::Frame::new().fill(th::YELLOW_SOFT()).corner_radius(th::r_ctl()).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                th::warn_text(ui, tr("加密身份变了：可能换了设备，也可能有人冒充。已暂停和他的加密通信。"), th::WARN());
                if th::soft_button(ui, tr("核对安全码"), 0.0).clicked() {
                    self.verify_id = Some(id);
                    close = true;
                }
            });
        }
        // ---------------- 音量
        if here {
            {
                let mut m = self.mixer.lock().unwrap();
                let mut v = m.volume(id);
                if vol_row(ui, tr("说话"), &mut v, tr("只影响你听到的大小，别人不受影响")) {
                    m.set_volume(id, v);
                }
            }
            if u.sharing.is_some() && u.share_audio {
                let sid = crate::audio::stream_mixer_id(voc_proto::udp::SHARE_AUDIO, id);
                let mut m = self.mixer.lock().unwrap();
                let mut v = m.volume(sid);
                if vol_row(ui, tr("共享声音"), &mut v, tr("他共享的游戏、视频的声音")) {
                    m.set_volume(sid, v);
                }
            }
            if u.music.is_some() {
                let mid = crate::audio::stream_mixer_id(voc_proto::udp::MUSIC, id);
                let mut m = self.mixer.lock().unwrap();
                let mut v = m.volume(mid);
                // 伴奏的播放情况（第 90 项）：卡的时候看是网络（补音 / 播空多）还是对方那边
                let st = m.stream_stats(mid).unwrap_or_default();
                let tip = tr!("只调你自己听到的伴奏大小\n\n缓冲 {0} ms（目标 {1}）· 丢了补出来 {2} 帧 · 播空 {3} 次 · 积压丢弃 {4} 次 · 播放速度 {5}%", "0" => st.buffered_ms, "1" => st.target_ms, "2" => st.concealed, "3" => st.underruns, "4" => st.drops, "5" => format!("{:+.1}", st.rate_permille as f32 / 10.0));
                if vol_row(ui, tr("伴奏"), &mut v, &tip) {
                    m.set_volume(mid, v);
                }
            }
            ui.add_space(4.0);
        }
        // ---------------- 私聊 / 发文件 / 设为指挥
        let cmd_ok = here && ch.as_ref().is_some_and(|c| chanadmin::chan2(s) && chanadmin::can_edit(s, c));
        let n = if cmd_ok { 3.0 } else { 2.0 };
        let bw = (ui.available_width() - 8.0 * (n - 1.0)) / n;
        ui.horizontal(|ui| {
            if tile_button(ui, bw, Icon::Chat, tr("私聊"), true).on_hover_text(tr("只有你们两个看得到，端到端加密，关闭标签或关掉 VOC 后清除")).clicked() {
                self.open_dm(s, &u.name);
                close = true;
            }
            let ok = cx.file_ok.contains(&id);
            let r = tile_button(ui, bw, Icon::File, tr("发文件"), ok).on_hover_text(if ok {
                tr("最大 500 MB，一次一个。只走你们之间的 P2P 直连（不经过服务器），对方点「接收」选好保存位置才开始传")
            } else {
                tr("对方的 VOC 版本太旧（或加密还没建立），要升级到新版本才能收文件")
            });
            if ok && r.clicked() {
                self.file_req = Some((id, u.name.clone(), None));
                close = true;
            }
            if cmd_ok {
                let cid = ch.as_ref().map(|c| c.id).unwrap_or_default();
                let r = tile_button(ui, bw, Icon::Megaphone, if commander { tr("取消指挥") } else { tr("设为指挥") }, true);
                if r.on_hover_text(tr("他说话时，频道里其他人的声音自动变小，打团时听得清指挥")).clicked() {
                    s.send(ClientMsg::SetCommander { channel_id: cid, user: (!commander).then_some(id) });
                    close = true;
                }
            }
        });
        if !here {
            return close;
        }
        ui.add_space(4.0);
        th::row_line(ui);
        // ---------------- 线路
        let info = self.link_info(cx, &u);
        let key = egui::Id::unique("card_routes");
        let mut open: bool = ui.ctx().data(|d| d.get_temp(key)).unwrap_or(false);
        if link_row(ui, info.icon, &info.text, if open { tr("收起") } else { tr("线路") }, info.color).on_hover_text(&info.tip).clicked() {
            open = !open;
            ui.ctx().data_mut(|d| d.insert_temp(key, open));
        }
        if open {
            close |= self.card_routes(ui, s, cx, &u);
        }
        // ---------------- 安全码
        if let Some((trust, _, ready)) = &e2e {
            if *trust != Trust::Changed {
                let t = if *ready { trc("端到端加密已建立@@名片") } else { trc("正在建立端到端加密…@@名片") };
                if link_row(ui, Icon::Shield, t, tr("核对安全码"), if *ready { th::GREEN() } else { th::TEXT_FAINT() }).clicked() {
                    self.verify_id = Some(id);
                    close = true;
                }
            }
        }
        close
    }

    fn card_me(&mut self, ui: &mut egui::Ui, cx: &Cx) -> bool {
        let mut close = false;
        let bw = (ui.available_width() - 8.0) / 2.0;
        ui.horizontal(|ui| {
            if tile_button(ui, bw, Icon::User, tr("头像和称号"), true).clicked() {
                self.open_settings(settings::PROFILE);
                close = true;
            }
            if tile_button(ui, bw, Icon::Moon, tr("在线状态"), true).clicked() {
                if let Some(p) = &mut self.pop {
                    p.0 = Pop::Status;
                }
            }
        });
        ui.add_space(4.0);
        th::row_line(ui);
        let (t, col) = match cx.transport {
            Some(true) => (tr!("到服务器 {0} ms，UDP", "0" => cx.ping), th::GREEN()),
            Some(false) => (tr!("到服务器 {0} ms，TCP", "0" => cx.ping), th::YELLOW()),
            None => (tr("正在连接服务器").to_string(), th::TEXT_DIM()),
        };
        if link_row(ui, Icon::Server, &t, tr("网络设置"), col).clicked() {
            self.open_settings(settings::NET);
            close = true;
        }
        if link_row(ui, Icon::Shield, tr("我的安全码"), tr("加密设置"), th::TEXT_DIM()).clicked() {
            self.open_settings(settings::CRYPTO);
            close = true;
        }
        close
    }

    /// 和他之间现在走哪条线路（手动选的优先写）
    fn link_info(&self, cx: &Cx, u: &UserInfo) -> th::LinkInfo {
        let pref = cx.routes.get(&u.name).cloned().unwrap_or_default();
        let info = |icon: Icon, text: String, color: Color32, tip: &str| th::LinkInfo { icon, text, color, tip: tip.to_string() };
        let link = self.voice.current_link();
        if pref.hide_ip {
            return info(Icon::Lock, tr("不透露 IP").into(), th::TEXT_DIM(), tr("你选了不和他直连、互相不透露 IP：语音、画面都经服务器（语音可以经队友中转）"));
        }
        if pref.voice == voice::VoiceRoute::Server {
            return info(Icon::Server, tr("走服务器（手动）").into(), th::TEXT_DIM(), tr("你选了和他之间的语音走服务器（画面照常）"));
        }
        if let voice::VoiceRoute::Via(n) = &pref.voice {
            if link.as_ref().is_some_and(|l| l.manual_via_unmet(u.id).is_some()) {
                return info(Icon::Warn, tr!("经 {n} 中转暂不可用", "n" => n), th::YELLOW(), &tr!("你选了语音经 {n} 中转，但现在安排不了：{n} 不在频道、关了「帮队友中转」、和你们俩没打通，\
                                             或者对方选了走服务器 / 选了别的中转人。冲突时按更保守的，现在先走服务器", "n" => n));
            }
        }
        if link.as_ref().is_some_and(|l| l.in_server_fallback(u.id)) {
            return info(Icon::Server, tr("暂走服务器").into(), th::YELLOW(), tr("语音优先：你说话时他没听到（直连 / 中转那条路不通），先改经服务器发给他，一分钟后再试回直连"));
        }
        let q = cx.direct.get(&u.id);
        let voice_direct = cx.alloc_voice.contains(&u.id);
        match (cx.via(u.id), q) {
            (Some(r), q) if !q.is_some_and(|q| voice_direct && !q.unstable) => th::relay_info(&cx.name_of(r.via), r.ms, r.server_ms, q),
            (_, Some(q)) => th::quality_info(q, voice_direct, cx.alloc_video.contains(&u.id)),
            _ => th::link_state_info(match cx.punch.get(&u.id) {
                Some(st) => th::LinkState::Punch(*st),
                None if !cx.my_p2p => th::LinkState::MeOff,
                None if !u.p2p => th::LinkState::ThemOff,
                None if !u.udp => th::LinkState::ThemTcp,
                None => th::LinkState::Preparing,
            }),
        }
    }

    /// 线路：语音、画面分开选；不透露 IP；延迟明细
    fn card_routes(&mut self, ui: &mut egui::Ui, s: &Session, cx: &Cx, u: &UserInfo) -> bool {
        use voice::{RoutePref as R, VoiceRoute as V};
        let mut close = false;
        let cur = cx.routes.get(&u.name).cloned().unwrap_or_default();
        let mut r = cur.clone();
        egui::Frame::new().fill(th::RAISED()).corner_radius(th::r_ctl()).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.add_enabled_ui(!r.hide_ip, |ui| {
                ui.label(RichText::new(tr("语音线路（两个方向都按这个）")).size(th::SMALL).color(th::TEXT_DIM()));
                ui.radio_value(&mut r.voice, V::Auto, tr("自动（推荐）"))
                    .on_hover_text(tr("能直连就直连；不稳、绕远或超出上行预算时自动走服务器或队友中转。\n你说话他却没听到时会自动先改走服务器"));
                ui.radio_value(&mut r.voice, V::Direct, tr("强制 P2P 直连"))
                    .on_hover_text(tr("打通了就一直直连，不因丢包、绕远或上行预算切走；打不通时仍走服务器，保证听得到"));
                ui.radio_value(&mut r.voice, V::Server, tr("走服务器"))
                    .on_hover_text(tr("语音不直连、也不经队友中转（画面照常）。「我能听到他、他听不到我」时可以先试这个"));
                let others: Vec<String> = s.users.iter().filter(|x| x.id != cx.me && x.id != u.id && cx.ch.is_some() && x.channel_id == cx.ch).map(|x| x.name.clone()).collect();
                if !others.is_empty() {
                    let via_now = matches!(r.voice, V::Via(_));
                    let label = match &r.voice {
                        V::Via(n) => tr!("经 {n} 中转", "n" => n),
                        _ => tr("经某个队友中转…").into(),
                    };
                    egui::ComboBox::from_id_salt(("via", u.id))
                        .width(ui.available_width() - 8.0)
                        .selected_text(RichText::new(label).color(if via_now { th::ACCENT_TEXT() } else { th::TEXT_DIM() }))
                        .show_ui(ui, |ui| {
                            for n in others {
                                let t = tr!("经 {n} 中转", "n" => n);
                                ui.selectable_value(&mut r.voice, V::Via(n), t);
                            }
                        })
                        .response
                        .on_hover_text(tr("你说给他、他说给你都经这个队友转（他要开着「帮队友中转」、和你们俩都打通）。\n安排不了时走服务器，不会换别人"));
                }
                ui.add_space(3.0);
                ui.label(RichText::new(tr("画面线路（共享 / 观看）")).size(th::SMALL).color(th::TEXT_DIM()));
                ui.horizontal_wrapped(|ui| {
                    ui.radio_value(&mut r.video, R::Auto, tr("自动"));
                    ui.radio_value(&mut r.video, R::Direct, tr("强制直连"));
                    ui.radio_value(&mut r.video, R::Server, tr("走服务器"));
                });
            });
            ui.add_space(3.0);
            ui.checkbox(&mut r.hide_ip, tr("完全不透露 IP（不和他直连）"))
                .on_hover_text(tr("你们俩互相看不到对方的 IP：不打洞，语音、画面都不直连（语音可以经队友中转）。\n改语音或画面线路只影响那一项，不会断开其他人"));
            ui.add_space(3.0);
            // 嘴到耳延迟：按实际走的线路估算
            let (via, q) = (cx.via(u.id), cx.direct.get(&u.id));
            let one_way = match (&via, q) {
                (Some(r), _) => r.ms / 2,
                (None, Some(q)) if cx.alloc_voice.contains(&u.id) && !q.unstable => q.rtt_ms / 2,
                _ => cx.ping.max(1),
            };
            let (m2e, parts) = cx.latency.mouth_to_ear(u.id, one_way);
            ui.label(RichText::new(tr!("听他说话的延迟：约 {m2e} ms", "m2e" => m2e)).size(th::SMALL)).on_hover_text(parts);
            if let Some(r) = &via {
                ui.label(RichText::new(th::relay_compare(&cx.name_of(r.via), r.ms, r.server_ms, q)).size(th::SMALL).color(th::TEXT_DIM()));
            } else if let Some(q) = q {
                ui.label(RichText::new(tr!("P2P：延迟 {0} ms · 丢包 {1}% · 抖动 {2} ms", "0" => q.rtt_ms, "1" => q.loss_pct, "2" => q.jitter_ms)).size(th::SMALL).color(th::TEXT_DIM()));
            }
            if th::link_button(ui, tr("最近 10 分钟的网络曲线")).clicked() {
                self.net_graph_for = Some(u.id);
                close = true;
            }
        });
        if r != cur {
            let m = self.cfg.peer_routes.entry(s.server_key.clone()).or_default();
            if r.is_default() {
                m.remove(&u.name);
            } else {
                m.insert(u.name.clone(), r);
            }
        }
        close
    }

    // ============================================================ 麦克风、扬声器

    fn pop_mic(&mut self, ui: &mut egui::Ui, a: &mut Acts) -> bool {
        let mut close = head(ui, tr("麦克风"));
        if self.input_devices.is_empty() {
            a.refresh_devices = true;
        }
        let w = ui.available_width() - 8.0;
        a.restart_audio |= super::ui::device_combo_w(ui, "pop_in", &mut self.cfg.input_device, &self.input_devices, w);
        if vol_row(ui, tr("音量"), &mut self.cfg.input_gain, tr("你说话有多大声（别人听到的）")) {
            self.settings.input_gain.set(self.cfg.input_gain);
        }
        let muted = self.settings.muted.load(Ordering::Relaxed) || self.settings.deafened.load(Ordering::Relaxed);
        let db = if self.demo.active { -27.0 } else { self.settings.input_level_db.get() };
        meter(ui, db, None, !muted, 24);
        ui.label(RichText::new(if muted { tr("你闭着麦，说话时大家听不到你。") } else { tr("说话时亮到中间就刚好。") }).size(th::SMALL).color(th::TEXT_DIM()));
        ui.ctx().request_repaint_after(Duration::from_millis(50));
        th::row_line(ui);
        if link_row(ui, Icon::Noise, tr("降噪、灵敏度、按键说话"), tr("声音设置"), th::TEXT_DIM()).clicked() {
            self.open_settings(settings::AUDIO);
            close = true;
        }
        close
    }

    fn pop_speaker(&mut self, ui: &mut egui::Ui, a: &mut Acts) -> bool {
        let mut close = head(ui, tr("扬声器"));
        if self.output_devices.is_empty() {
            a.refresh_devices = true;
        }
        let w = ui.available_width() - 8.0;
        a.restart_audio |= super::ui::device_combo_w(ui, "pop_out", &mut self.cfg.output_device, &self.output_devices, w);
        if vol_row(ui, tr("所有人"), &mut self.cfg.output_volume, tr("你听到的所有人的声音大小")) {
            self.settings.output_volume.set(self.cfg.output_volume);
        }
        ui.label(RichText::new(tr("想单独调某个人，点他的头像。")).size(th::SMALL).color(th::TEXT_DIM()));
        th::row_line(ui);
        if link_row(ui, Icon::Settings, tr("提示音、消息提醒"), tr("声音设置"), th::TEXT_DIM()).clicked() {
            self.open_settings(settings::AUDIO);
            close = true;
        }
        close
    }

    // ============================================================ 伴奏

    fn pop_music(&mut self, ui: &mut egui::Ui, a: &mut Acts) -> bool {
        if let Some(name) = self.music.as_ref().map(|m| m.name.clone()) {
            let close = head(ui, tr("正在放伴奏"));
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
                ui.painter().rect_filled(r, th::r_ctl(), th::ACCENT_SOFT());
                crate::icons::paint(ui.painter(), r.shrink(9.0), Icon::Music, th::ACCENT_TEXT());
                let g = th::truncated(ui.painter(), &name, th::bold(th::BODY), th::TEXT(), ui.available_width() - 84.0);
                ui.add(egui::Label::new(g).selectable(false));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    a.music_stop |= th::danger_button(ui, tr("停止"), 0.0).clicked();
                });
            });
            let mut v = self.cfg.music_gain;
            if vol_row(ui, tr("大家听到"), &mut v, tr("频道里所有人听到的伴奏大小（你自己听到的就是这个程序原本的声音）")) {
                a.music_gain = Some(v);
            }
            ui.label(RichText::new(tr("不经过麦克风，闭麦也照放。每个人还能在自己那边单独调。")).size(th::SMALL).color(th::TEXT_DIM()));
            self.music_err(ui);
            return close;
        }
        let close = head(ui, tr("放伴奏"));
        if !crate::loopback::supported() {
            ui.label(RichText::new(tr("伴奏需要 Windows 11（Windows 10 build 20348 以上）。")).color(th::YELLOW()));
            return close;
        }
        ui.label(RichText::new(tr("选一个正在出声的程序，频道里的人都能听到。")).size(th::SMALL).color(th::TEXT_DIM()));
        let mut refresh = false;
        if self.music_apps.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new(tr("没有找到出声的程序：先让程序播放一下，再点刷新。")).size(th::SMALL).color(th::TEXT_FAINT()));
        }
        for (pid, name) in &self.music_apps {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
            let p = ui.painter();
            if resp.hovered() {
                p.rect_filled(r.expand2(vec2(8.0, 0.0)), th::r_ctl(), th::HOVER());
            }
            let ic = Rect::from_center_size(pos2(r.left() + 17.0, r.center().y), Vec2::splat(34.0));
            p.rect_filled(ic, th::r_ctl(), th::RAISED());
            crate::icons::paint(p, ic.shrink(8.0), Icon::Speaker, th::TEXT_DIM());
            let bg = p.layout_no_wrap(tr("放给大家").to_string(), th::bold(th::BODY), th::ACCENT_TEXT());
            let bw = bg.size().x;
            p.galley(pos2(r.right() - bw, r.center().y - bg.size().y / 2.0), bg, th::ACCENT_TEXT());
            let g = th::truncated(p, name, th::regular(th::BODY), th::TEXT(), r.width() - 34.0 - 11.0 - bw - 12.0);
            p.galley(pos2(ic.right() + 11.0, r.center().y - g.size().y / 2.0), g, th::TEXT());
            th::focus_ring(ui, &resp, r, th::r_ctl());
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                a.music_start = Some((*pid, name.clone()));
            }
        }
        th::row_line(ui);
        refresh |= link_row(ui, Icon::Refresh, tr("刷新程序列表"), "", th::TEXT_DIM()).clicked();
        if refresh {
            self.music_apps = crate::loopback::audio_apps();
        }
        self.music_err(ui);
        close
    }

    fn music_err(&self, ui: &mut egui::Ui) {
        if let Some(e) = &self.music_error {
            ui.label(RichText::new(e).size(th::SMALL).color(th::RED()));
        }
    }

    // ============================================================ 正在共享

    /// 几个人在看我的共享
    pub(super) fn my_watchers(&self) -> usize {
        match self.demo.active {
            true => 2,
            false => self.voice.current_link().map(|l| l.watcher_count()).unwrap_or(0),
        }
    }

    fn pop_share(&mut self, ui: &mut egui::Ui, s: &Session, cx: &Cx, a: &mut Acts) -> bool {
        let (cam, win) = self.sharer.as_ref().map(|x| (x.cfg.camera.is_some(), x.cfg.window.is_some())).unwrap_or_default();
        let mut close = head(ui, if cam { tr("你开着摄像头") } else if win { tr("你在共享窗口") } else { tr("你在共享屏幕") });
        // 自己的画面（别人看到的）
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::hover());
        ui.painter().rect_filled(r, th::r_ctl(), Color32::BLACK);
        if let Some(t) = cx.thumbs.get(&cx.me).or_else(|| self.demo.active.then(|| cx.thumbs.values().next()).flatten()) {
            let sz = t.size_vec2();
            let k = (r.width() / sz.x.max(1.0)).min(r.height() / sz.y.max(1.0));
            ui.painter().image(t.id(), Rect::from_center_size(r.center(), sz * k), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        } else {
            ui.painter().text(r.center(), Align2::CENTER_CENTER, tr("预览马上就来"), th::regular(th::SMALL), Color32::from_gray(150));
        }
        // 一句话说清：几个人在看、多大、多少流量
        let mut warn: Option<String> = None;
        let line = match &self.sharer {
            Some(sh) => {
                let st = &sh.stats;
                let n = self.my_watchers();
                let mbps = st.kbps.load(Ordering::Relaxed) as f32 / 1000.0;
                let auto_h = st.auto_height.load(Ordering::Relaxed);
                let pct = st.rate_pct.load(Ordering::Relaxed);
                if auto_h > 0 {
                    warn = Some(tr!("网络拥堵，已自动降到 {auto_h}P", "auto_h" => auto_h));
                } else if pct < 100 && st.low_watchers.load(Ordering::Relaxed) > 0 {
                    warn = Some(tr!("流畅层已自动降到 {pct}%", "pct" => pct));
                } else if st.fec_pct.load(Ordering::Relaxed) > 0 {
                    warn = Some(tr!("有丢包，已加 {p}% 冗余", "p" => st.fec_pct.load(Ordering::Relaxed)));
                }
                if let Some(e) = st.error.lock().unwrap().as_ref() {
                    warn = Some(e.clone());
                }
                if n == 0 {
                    tr("还没有人在看（没人看时不编码，不占流量）").to_string()
                } else {
                    tr!("{0} 人在看，{1}p，{2} 帧，上行 {3} Mbps", "0" => n, "1" => st.height.load(Ordering::Relaxed), "2" => st.fps.load(Ordering::Relaxed), "3" => format!("{mbps:.1}"))
                }
            }
            None => String::new(),
        };
        ui.label(RichText::new(line).size(th::SMALL).color(th::TEXT_DIM()));
        if let Some(w) = self.share_bw_warn.clone().or(warn) {
            th::warn_text(ui, &w, th::YELLOW());
        }
        if let Some(sh) = self.sharer.as_ref().filter(|x| x.cfg.force_av1) {
            let names = super::sharedlg::cannot_av1(s);
            if !names.is_empty() {
                th::warn_text(ui, &tr!("强制 AV1：{0} 解不了，看不了你的共享", "0" => names.join(tr("、"))), th::YELLOW());
            }
            let _ = sh;
        }
        // 画笔标注（第 98-61 项）：屏幕上有人画的东西时可以一键清掉
        let strokes = self.sharex.my_board.strokes.len();
        if strokes > 0 && link_row(ui, Icon::Pen, &tr!("大家画了 {0} 笔", "0" => strokes), tr("全部清除"), th::TEXT_DIM()).clicked() {
            self.clear_my_annots();
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if th::soft_button(ui, tr("详细和更多选项"), 0.0).clicked() {
                self.show_share = true;
                close = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if th::danger_button(ui, tr("停止共享"), 0.0).clicked() {
                    a.stop_share = true;
                    close = true;
                }
            });
        });
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        close
    }

    // ============================================================ 服务器

    fn pop_server(&mut self, ui: &mut egui::Ui, s: &Session, cx: &Cx, a: &mut Acts) -> bool {
        let mut close = false;
        ui.spacing_mut().item_spacing.y = 2.0;
        let servers: Vec<(String, String, bool)> = self
            .cfg
            .servers
            .iter()
            .map(|sv| {
                let label = if sv.label.is_empty() { sv.addr.clone() } else { sv.label.clone() };
                (label, format!("{} · {}", sv.addr, sv.name), sv.addr == self.cfg.server && sv.name == self.cfg.name)
            })
            .collect();
        let rows: Vec<(Option<usize>, String, String, bool)> = if servers.iter().any(|x| x.2) || self.demo.active && !servers.is_empty() {
            servers.into_iter().enumerate().map(|(i, (l, t, c))| (Some(i), l, t, c)).collect()
        } else {
            // 现在连的这个没有保存过
            std::iter::once((None, s.server_name.clone(), String::new(), true)).chain(servers.into_iter().enumerate().map(|(i, (l, t, _))| (Some(i), l, t, false))).collect()
        };
        for (i, label, tip, current) in rows {
            let name = if current && !s.server_name.is_empty() { s.server_name.clone() } else { label };
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), if current { Sense::hover() } else { Sense::click() });
            let p = ui.painter();
            if resp.hovered() && !current {
                p.rect_filled(r.expand2(vec2(8.0, 0.0)), th::r_ctl(), th::HOVER());
            }
            let ic = Rect::from_center_size(pos2(r.left() + 17.0, r.center().y), Vec2::splat(34.0));
            p.rect_filled(ic, th::r_ctl(), if current { th::ACCENT() } else { th::RAISED() });
            p.text(ic.center(), Align2::CENTER_CENTER, th::server_letter(&name), th::bold(th::H3), if current { th::ON() } else { th::TEXT_DIM() });
            let mut right = r.right();
            if current {
                let g = p.layout_no_wrap(tr("当前").to_string(), th::regular(th::SMALL), th::TEXT_FAINT());
                right -= g.size().x;
                p.galley(pos2(right, r.center().y - g.size().y / 2.0), g, th::TEXT_FAINT());
                right -= 8.0;
            }
            let g = th::truncated(p, &name, if current { th::bold(th::BODY) } else { th::regular(th::BODY) }, th::TEXT(), right - ic.right() - 11.0);
            p.galley(pos2(ic.right() + 11.0, r.center().y - g.size().y / 2.0), g, th::TEXT());
            th::focus_ring(ui, &resp, r, th::r_ctl());
            let resp = resp.on_hover_text(if current { tip } else { tr!("切换到 {label}（会断开现在的语音）\n{tip}", "label" => name, "tip" => tip) });
            if !current && resp.clicked() {
                a.switch_server = i;
                close = true;
            }
        }
        th::row_line(ui);
        let live = cx.live();
        if link_row(ui, Icon::Plus, tr("添加 / 管理服务器"), "", th::TEXT_DIM()).on_hover_text(tr("会断开现在的连接，回到登录页")).clicked() {
            a.disconnect = true;
            close = true;
        }
        if link_row(ui, Icon::Logout, if live { tr("断开连接") } else { tr("不等了，回到登录页") }, "", th::RED()).clicked() {
            a.disconnect = true;
            close = true;
        }
        close
    }

    // ============================================================ 核对安全码等

    /// 盖在主界面上的窗口：核对安全码、信任新身份
    pub(crate) fn dialogs(&mut self, ui: &mut egui::Ui, s: &mut Session, _cx: &Cx, a: &mut Acts) {
        if self.files.active() {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        if let Some(id) = self.verify_id {
            // 名字用成员列表里显示的（同名会带 #编号）；演示截图没有 e2e，用假数据
            let shown = s.users.iter().find(|u| u.id == id).map(|u| u.name.clone());
            let member = match &s.e2e {
                Some(e2e) => e2e.lock().unwrap().members.get(&id).map(|m| (shown.clone().unwrap_or_else(|| m.name.clone()), m.safety.clone(), m.trust)),
                None => self.demo.e2e.get(&id).map(|(t, code, _)| (shown.clone().unwrap_or_default(), code.clone(), *t)),
            };
            match member {
                Some((name, theirs, trust)) => match self.verify_window(ui.ctx(), &name, &theirs, trust == Trust::Changed) {
                    Some(true) => {
                        a.trust = Some(id);
                        self.verify_id = None;
                    }
                    Some(false) => self.verify_id = None,
                    None => {}
                },
                // 人走了：关掉
                None => self.verify_id = None,
            }
        }
        if let (Some(id), Some(e2e)) = (a.trust, &s.e2e) {
            let mut e = e2e.lock().unwrap();
            e.trust(id);
            let name = e.members.get(&id).map(|m| m.name.clone()).unwrap_or_default();
            drop(e);
            s.note_here(tr!("已信任 {name} 的新身份，恢复加密通信", "name" => name));
        }
    }

    /// 核对安全码窗口（第 103 项）。Some(true) = 一致，信任；Some(false) = 关掉
    fn verify_window(&self, ctx: &egui::Context, name: &str, theirs: &str, changed: bool) -> Option<bool> {
        let mine = voc_proto::e2e::safety_code(&Identity::from_seed(&self.identity_seed).public);
        let mut out = None;
        let (_, close) = th::dialog(ctx, "verify-safety", tr("核对安全码"), 440.0, th::Shut::Button, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            if changed {
                ui.label(tr!("{name} 的加密身份变了：可能是换了设备（比如用手机登录），也可能有人冒充。", "name" => name));
            }
            ui.label(RichText::new(tr!("请通过电话、当面或别的可靠方式，和 {name} 核对下面的数字：两边看到的一致，就是本人。", "name" => name)).color(th::TEXT_DIM()));
            for (label, code) in [(tr!("{name} 的安全码", "name" => name), theirs), (tr("我的安全码").to_string(), mine.as_str())] {
                ui.label(RichText::new(label).size(th::SMALL).color(th::TEXT_DIM()));
                egui::Frame::new().fill(th::RAISED()).corner_radius(th::r_ctl()).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(code).monospace().size(th::H3));
                });
            }
            ui.label(RichText::new(tr!("{name} 可以在 VOC 里看到自己的安全码（电脑：设置 → 加密；手机：我 → 我的安全码）。", "name" => name)).size(th::SMALL).color(th::TEXT_FAINT()));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if changed {
                    if th::primary_button(ui, tr("一致，信任"), 140.0, true).clicked() {
                        out = Some(true);
                    }
                    if th::soft_button(ui, tr("以后再说"), 0.0).clicked() {
                        out = Some(false);
                    }
                } else if th::soft_button(ui, tr("关闭"), 100.0).clicked() {
                    out = Some(false);
                }
            });
        });
        out.or(close.then_some(false))
    }
}
