//! 登录页（第 110-B 项）：左边直接选「我的服务器」，右边粘贴邀请码加入新的；
//! 以及第一次连上之前断线时的备用画面、窗口缩得很小时的迷你小窗。

use super::*;
use crate::icons::Icon;
use crate::theme::{self as th, BoldText, Tone};
use eframe::egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Margin, Rect, RichText, Sense, Stroke, UiBuilder, Vec2};
use voc_i18n::tr;

/// 登录页自己的状态
#[derive(Default)]
pub(crate) struct LoginUi {
    /// 右边输入框里的邀请码
    invite: String,
    /// 展开「手动填写」
    pub manual: bool,
    /// 刚展开：光标放到授权码那一格
    focus_code: bool,
    /// 粘贴的不是邀请码
    bad: bool,
}

/// 左栏的一台服务器
struct Row {
    /// 在 cfg.servers 里的下标；None = 上次用过、没保存的
    idx: Option<usize>,
    title: String,
    sub: String,
    code: String,
    on: bool,
}

impl App {
    // ============================================================ 断线（还没有主界面可以留着时）

    pub(crate) fn ui_reconnecting(&mut self, ui: &mut egui::Ui) {
        let Screen::Reconnecting(r) = &self.screen else { return };
        let (reason, attempt, busy, restart) = (r.reason.clone(), r.attempt, r.pending.is_some(), r.server_restart);
        let wait = r.next_at.saturating_duration_since(std::time::Instant::now()).as_secs() + 1;
        let mut cancel = false;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(th::BG())).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.28).max(40.0));
                let title = if restart { tr("服务器正在重启") } else { tr("与服务器的连接断开了") };
                ui.label(RichText::new(title).b().size(th::H1));
                ui.add_space(6.0);
                ui.label(RichText::new(&reason).color(th::TEXT_DIM()));
                ui.add_space(18.0);
                let text = if busy {
                    tr!("正在重连…（第 {0} 次）", "0" => attempt + 1)
                } else {
                    tr!("{wait} 秒后重连（已失败 {attempt} 次）", "wait" => wait, "attempt" => attempt)
                };
                ui.label(text);
                ui.add_space(16.0);
                cancel = th::soft_button(ui, tr("取消，回到登录页"), 0.0).clicked();
            });
        });
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        if cancel {
            self.go_login(None);
        }
    }

    // ============================================================ 登录页

    pub(crate) fn ui_login(&mut self, ui: &mut egui::Ui, error: Option<String>, connecting: bool) {
        let full = ui.max_rect();
        let float = th::shape().float;
        // 没登录时也能进设置（先试麦克风、换主题、换语言）
        if self.show_settings {
            ui.painter().rect_filled(full, CornerRadius::ZERO, th::BG());
            let mut c = ui.new_child(UiBuilder::new().max_rect(full).id_salt("settings_page"));
            self.ui_settings_page(&mut c);
            return;
        }
        ui.painter().rect_filled(full, CornerRadius::ZERO, if float { th::PAGE() } else { th::BG() });
        // 改了地址或授权码：上一次的报错不再适用，收掉（第 108-11 项）
        let before = (self.cfg.server.clone(), self.code_input.clone());
        if full.width() < 860.0 {
            // 窄窗口：上下排
            ui.painter().rect_filled(full, CornerRadius::ZERO, th::BG());
            let mut c = ui.new_child(UiBuilder::new().max_rect(full).id_salt("login_one"));
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut c, |ui| {
                let w = (full.width() - 40.0).min(520.0);
                let pad = ((full.width() - w) / 2.0).max(16.0) as i8;
                egui::Frame::new().inner_margin(Margin { left: pad, right: pad, top: 24, bottom: 24 }).show(ui, |ui| {
                    ui.set_width(w);
                    ui.horizontal(|ui| {
                        self.login_logo(ui, false);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.lang_combo(ui));
                    });
                    ui.add_space(20.0);
                    self.login_servers(ui, connecting, false);
                    ui.add_space(26.0);
                    self.login_join(ui, error.as_deref(), connecting);
                    ui.add_space(20.0);
                    self.login_foot(ui, false);
                });
            });
        } else {
            let m = if float { 10.0 } else { 0.0 };
            let lw = (full.width() * 0.4).clamp(360.0, 480.0);
            let left = Rect::from_min_max(full.min + vec2(m, 0.0), pos2(full.left() + m + lw, full.bottom() - m));
            let right = Rect::from_min_max(pos2(left.right() + m, full.top()), full.max - vec2(m, m));
            let r = if float { th::r_card() } else { CornerRadius::ZERO };
            ui.painter().rect_filled(left, r, th::SIDE());
            ui.painter().rect_filled(right, r, th::BG());
            if !float {
                ui.painter().vline(left.right() - 0.5, left.y_range(), Stroke::new(1.0, th::SIDE_LINE()));
            }
            // ---------------- 左：我的服务器
            let inner = left.shrink2(vec2(if lw > 440.0 { 44.0 } else { 28.0 }, 40.0));
            let mut c = ui.new_child(UiBuilder::new().max_rect(inner).id_salt("login_left"));
            c.set_clip_rect(left.intersect(ui.clip_rect()));
            self.login_logo(&mut c, true);
            c.add_space(8.0);
            self.update_row(&mut c);
            c.add_space(26.0);
            let list = Rect::from_min_max(pos2(inner.left(), c.cursor().top()), pos2(inner.right(), inner.bottom() - 74.0));
            let mut l = c.new_child(UiBuilder::new().max_rect(list).id_salt("login_list"));
            egui::ScrollArea::vertical().auto_shrink([false, true]).show(&mut l, |ui| self.login_servers(ui, connecting, true));
            let foot = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 56.0), inner.max);
            let mut f = c.new_child(UiBuilder::new().max_rect(foot).id_salt("login_foot"));
            self.login_foot(&mut f, true);
            // ---------------- 右：加入新的服务器
            let mut c = ui.new_child(UiBuilder::new().max_rect(right).id_salt("login_right"));
            c.set_clip_rect(right.intersect(ui.clip_rect()));
            let id = c.scope_id().with("join_h");
            let h: f32 = c.data(|d| d.get_temp(id)).unwrap_or(330.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut c, |ui| {
                let w = (right.width() - 80.0).min(520.0);
                ui.add_space(((right.height() - h) * 0.44).max(56.0));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space((right.width() - w) / 2.0);
                    let r = ui
                        .vertical(|ui| {
                            ui.set_width(w);
                            self.login_join(ui, error.as_deref(), connecting);
                        })
                        .response
                        .rect;
                    if (r.height() - h).abs() > 0.5 {
                        ui.data_mut(|d| d.insert_temp(id, r.height()));
                        ui.ctx().request_repaint();
                    }
                });
                ui.add_space(20.0);
            });
            // 右上角：界面语言（第 94 项）
            let lang = Rect::from_min_size(pos2(right.right() - 260.0, right.top() + 14.0), vec2(244.0, 32.0));
            let mut l = ui.new_child(UiBuilder::new().max_rect(lang).id_salt("login_lang").layout(Layout::right_to_left(Align::Center)));
            self.lang_combo(&mut l);
        }
        if matches!(self.screen, Screen::Login { .. }) && error.is_some() && before != (self.cfg.server.clone(), self.code_input.clone()) {
            self.screen = Screen::Login { error: None };
        }
    }

    /// 图标 + 名字
    fn login_logo(&self, ui: &mut egui::Ui, side: bool) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
            th::paint_logo(ui.painter(), r);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new("VOC").b().size(th::H1).color(if side { th::SIDE_TEXT() } else { th::TEXT() }));
                ui.label(RichText::new(tr("加密语音开黑")).size(th::SMALL).color(if side { th::SIDE_DIM() } else { th::TEXT_DIM() }));
            });
        });
    }

    /// 最下面：加密说明、先试麦克风
    fn login_foot(&mut self, ui: &mut egui::Ui, side: bool) {
        let faint = if side { th::SIDE_FAINT() } else { th::TEXT_FAINT() };
        let dim = if side { th::SIDE_DIM() } else { th::TEXT_DIM() };
        ui.spacing_mut().item_spacing.y = 6.0;
        let r = ui
            .horizontal(|ui| {
                crate::icons::show(ui, Icon::Mic, 16.0, dim);
                ui.label(RichText::new(tr("先试试麦克风")).color(dim))
            })
            .response
            .interact(Sense::click());
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.open_settings(settings::AUDIO);
        }
        ui.horizontal(|ui| {
            crate::icons::show(ui, Icon::Shield, 16.0, faint);
            ui.label(RichText::new(tr("语音、聊天和画面都是端到端加密")).size(th::SMALL).color(faint));
        });
    }

    /// 「我的服务器」：点一下就进
    fn login_servers(&mut self, ui: &mut egui::Ui, connecting: bool, side: bool) {
        let (text, dim, faint) = if side { (th::SIDE_TEXT(), th::SIDE_DIM(), th::SIDE_FAINT()) } else { (th::TEXT(), th::TEXT_DIM(), th::TEXT_FAINT()) };
        let (addr, name) = (self.cfg.server.trim().to_string(), self.cfg.name.trim().to_string());
        let mut rows: Vec<Row> = self
            .cfg
            .servers
            .iter()
            .enumerate()
            .map(|(i, sv)| Row {
                idx: Some(i),
                title: if sv.label.is_empty() { sv.addr.clone() } else { sv.label.clone() },
                sub: if sv.label.is_empty() || sv.name.is_empty() { sv.name.clone() } else { format!("{}，{}", sv.name, sv.addr) },
                code: sv.code.clone(),
                on: sv.addr == addr && (sv.name == name || sv.code == self.code_input),
            })
            .collect();
        // 上次用过、但没保存的（从旧版本升级上来）
        if !addr.is_empty() && !self.code_input.trim().is_empty() && !rows.iter().any(|r| r.on) && !self.login.manual {
            rows.insert(0, Row { idx: None, title: addr.clone(), sub: name.clone(), code: self.code_input.clone(), on: true });
        }
        ui.label(RichText::new(tr("我的服务器")).b().size(th::H3).color(text));
        ui.add_space(4.0);
        if rows.is_empty() {
            ui.add(egui::Label::new(RichText::new(tr("还没有。加入过一次的服务器会记在这里，下次点一下就进。")).color(dim)).wrap());
            return;
        }
        let (mut enter, mut edit, mut remove) = (None, None, None);
        for (k, row) in rows.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 70.0), Sense::click());
            let p = ui.painter();
            let (fill, hov) = if side { (th::SIDE_SEL(), th::mix(th::SIDE_SEL(), th::SIDE_TEXT(), 0.08)) } else { (th::RAISED(), th::HOVER()) };
            p.rect_filled(r, th::r_card(), if resp.hovered() && !connecting { hov } else { fill });
            let strong = if side { th::SIDE_SEL_TEXT() } else { th::TEXT() };
            let ic = Rect::from_center_size(pos2(r.left() + 14.0 + 21.0, r.center().y), Vec2::splat(42.0));
            p.rect_filled(ic, th::r_ctl(), if row.on { th::ACCENT() } else { th::mix(fill, strong, 0.12) });
            p.text(ic.center(), Align2::CENTER_CENTER, th::server_letter(&row.title), th::bold(th::H2), if row.on { th::ON() } else { strong });
            // 右边：进入
            let going = connecting && row.on;
            let label = if going { tr("连接中…") } else { tr("进入") };
            let bw = p.layout_no_wrap(label.to_string(), th::bold(th::BODY), text).size().x + 30.0;
            let br = Rect::from_center_size(pos2(r.right() - 14.0 - bw / 2.0, r.center().y), vec2(bw, 36.0));
            let (bf, bt) = if row.on { (th::ACCENT(), th::ON()) } else { (th::mix(fill, strong, 0.12), strong) };
            p.rect_filled(br, th::r_btn(), if going { th::mix(fill, strong, 0.12) } else { bf });
            p.text(br.center(), Align2::CENTER_CENTER, label, th::bold(th::BODY), if going { dim } else { bt });
            let w = br.left() - ic.right() - 24.0;
            let t = th::truncated(p, &row.title, th::bold(th::BODY), strong, w);
            let s = th::truncated(p, &row.sub, th::regular(th::SMALL), dim, w);
            let y = r.center().y - (t.size().y + if row.sub.is_empty() { 0.0 } else { s.size().y + 1.0 }) / 2.0;
            let ty = t.size().y;
            p.galley(pos2(ic.right() + 12.0, y), t, strong);
            if !row.sub.is_empty() {
                p.galley(pos2(ic.right() + 12.0, y + ty + 1.0), s, dim);
            }
            th::focus_ring(ui, &resp, r, th::r_card());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if let Some(i) = row.idx {
                resp.context_menu(|ui| {
                    if crate::icons::item(ui, Icon::Edit, tr("修改")).clicked() {
                        edit = Some(i);
                        ui.close();
                    }
                    if crate::icons::item_colored(ui, Icon::Trash, tr("从列表删除"), th::RED()).clicked() {
                        remove = Some(i);
                        ui.close();
                    }
                });
            }
            if resp.clicked() && !connecting {
                enter = Some(k);
            }
            ui.add_space(2.0);
        }
        if rows.iter().any(|r| r.idx.is_some()) {
            ui.add(egui::Label::new(RichText::new(tr("右键可以修改或删除")).size(th::SMALL).color(faint)).wrap());
        }
        if let Some(i) = edit {
            self.fill_server(i);
            self.login.manual = true;
        }
        if let Some(i) = remove {
            self.cfg.servers.remove(i);
        }
        if let Some(row) = enter.map(|k| &rows[k]) {
            if let Some(i) = row.idx {
                self.fill_server(i);
            }
            // 没记住授权码（或者码不对）：打开手动填写，光标放在授权码那一格
            if self.cfg.name.trim().is_empty() || voc_proto::auth::AuthCode::parse(&row.code).is_err() {
                self.login.manual = true;
                self.login.focus_code = true;
            } else {
                let ctx = ui.ctx().clone();
                self.start_connect(&ctx);
            }
        }
    }

    fn fill_server(&mut self, i: usize) {
        let Some(sv) = self.cfg.servers.get(i).cloned() else { return };
        self.cfg.server = sv.addr;
        self.cfg.name = sv.name;
        self.code_input = sv.code;
        self.server_label = sv.label;
        self.invite_filled = false;
    }

    /// 登录成功：记到「我的服务器」里；没写备注名的用服务器自己的名字
    pub(crate) fn remember_server(&mut self, server_name: &str) {
        if self.demo.active || self.test_mode {
            return;
        }
        let code = if self.cfg.remember_code { self.code_input.trim().to_string() } else { String::new() };
        let label = if self.server_label.trim().is_empty() { server_name.trim().to_string() } else { self.server_label.trim().to_string() };
        remember(&mut self.cfg.servers, self.cfg.server.trim(), self.cfg.name.trim(), &code, &label);
        self.login = LoginUi::default();
        self.server_label.clear();
        self.invite_filled = false;
    }

    /// 右边：粘贴邀请码；没有邀请码的手动填
    fn login_join(&mut self, ui: &mut egui::Ui, error: Option<&str>, connecting: bool) {
        let code_ok = voc_proto::auth::AuthCode::parse(&self.code_input);
        // 授权码格式不对时输入框下面会说，不再报第二遍（第 108-11 项）
        if let Some(e) = error.filter(|_| !self.login.manual || code_ok.is_ok() || self.code_input.trim().is_empty()) {
            egui::Frame::new().fill(th::RED_SOFT()).corner_radius(th::r_card()).inner_margin(Margin::symmetric(14, 11)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    crate::icons::show(ui, Icon::Warn, 18.0, th::RED());
                    ui.add(egui::Label::new(RichText::new(e).color(th::RED())).wrap());
                });
            });
            ui.add_space(20.0);
        }
        let mut go = false;
        if self.login.manual {
            go |= self.login_manual(ui, connecting, code_ok);
        } else {
            ui.label(RichText::new(tr("加入新的服务器")).b().size(th::H1));
            ui.add_space(2.0);
            ui.add(egui::Label::new(RichText::new(tr("把朋友发给你的邀请码粘贴到这里，地址和授权码会自动填好。")).color(th::TEXT_DIM())).wrap());
            ui.add_space(14.0);
            // ---------------- 邀请码 + 加入
            let bw = 84.0;
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
            let id = ui.scope_id().with("invite");
            let focus = ui.memory(|m| m.has_focus(id));
            ui.painter().rect(r, th::r_btn(), th::RAISED(), Stroke::new(if focus { 1.5 } else { 1.0 }, if focus { th::ACCENT() } else { th::BORDER() }), egui::StrokeKind::Inside);
            let mut c = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(r.min + vec2(12.0, 0.0), pos2(r.right() - 8.0, r.bottom()))).layout(Layout::left_to_right(Align::Center)));
            let e = c.add(
                egui::TextEdit::singleline(&mut self.login.invite).align(egui::Align2::LEFT_CENTER)
                    .id(id)
                    .hint_text(tr("粘贴邀请码"))
                    .frame(egui::Frame::NONE)
                    .desired_width(r.width() - bw - 36.0)
                    .margin(Margin::symmetric(8, 6)),
            );
            if e.changed() {
                self.login.bad = false;
            }
            let has = !self.login.invite.trim().is_empty();
            let clicked = th::primary_button(&mut c, tr("加入"), bw, has && !connecting).clicked();
            if (clicked || e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) && has && !connecting {
                match voc_proto::Invite::decode(&self.login.invite) {
                    Some(inv) => {
                        self.cfg.server = inv.addr;
                        self.code_input = inv.code;
                        self.server_label.clear();
                        if self.cfg.name.trim().is_empty() {
                            self.cfg.name = inv.note.trim().to_string();
                        }
                        go = true;
                    }
                    None => self.login.bad = true,
                }
            }
            let inv = has.then(|| voc_proto::Invite::decode(&self.login.invite)).flatten();
            if let Some(inv) = &inv {
                ui.add_space(4.0);
                crate::icons::label(ui, Icon::CheckCircle, tr!("邀请码没问题，服务器：{0}", "0" => inv.addr), th::SMALL, th::GREEN());
            } else if self.login.bad {
                ui.add_space(4.0);
                th::warn_text(ui, tr("这不是邀请码，可能没有复制完整。如果是服务器地址，请点下面的「手动填写」。"), th::RED());
            }
            // ---------------- 昵称
            ui.add_space(12.0);
            field(ui, tr("昵称"));
            ui.add(egui::TextEdit::singleline(&mut self.cfg.name).align(egui::Align2::LEFT_CENTER).hint_text(tr("你的名字")).char_limit(32).desired_width(f32::INFINITY).margin(Margin::symmetric(12, 9)));
            if go && self.cfg.name.trim().is_empty() {
                go = false;
                self.login.bad = false;
                th::warn_text(ui, tr("先写一个昵称"), th::RED());
            }
            ui.add_space(16.0);
            let r = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    crate::icons::show(ui, Icon::Edit, 16.0, th::ACCENT_TEXT());
                    th::link_button(ui, tr("没有邀请码，手动填写地址和授权码"))
                })
                .inner;
            if r.clicked() {
                self.login.manual = true;
            }
        }
        if connecting {
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(18.0).color(th::ACCENT_TEXT()));
                ui.label(tr!("正在连接 {0}…", "0" => self.cfg.server.trim()));
                if th::link_button(ui, tr("取消")).clicked() {
                    self.takeover_next = false;
                    self.screen = Screen::Login { error: None };
                }
            });
        }
        if go && !connecting {
            let ctx = ui.ctx().clone();
            self.start_connect(&ctx);
        }
    }

    /// 手动填写地址、昵称、授权码。返回 true = 点了「进入服务器」
    fn login_manual(&mut self, ui: &mut egui::Ui, connecting: bool, code_ok: Result<voc_proto::auth::AuthCode, String>) -> bool {
        let mut enter = false;
        ui.label(RichText::new(tr("手动填写")).b().size(th::H1));
        ui.add_space(12.0);
        field(ui, tr("服务器地址"));
        let sr = ui.add(egui::TextEdit::singleline(&mut self.cfg.server).align(egui::Align2::LEFT_CENTER).hint_text(tr("IP 或域名，例如 voc.example.com；也可以粘贴邀请码")).desired_width(f32::INFINITY).margin(Margin::symmetric(12, 9)));
        // 粘贴邀请码（第 98-2 项）：地址、授权码自动填好
        if sr.changed() && self.apply_invite() {
            self.invite_filled = true;
        }
        if self.invite_filled {
            crate::icons::label(ui, Icon::CheckCircle, tr("已从邀请码填好服务器地址和授权码"), th::SMALL, th::GREEN());
        }
        ui.add_space(8.0);
        field(ui, tr("昵称"));
        ui.add(egui::TextEdit::singleline(&mut self.cfg.name).align(egui::Align2::LEFT_CENTER).hint_text(tr("你的名字")).char_limit(32).desired_width(f32::INFINITY).margin(Margin::symmetric(12, 9)));
        ui.add_space(8.0);
        field(ui, tr("授权码"));
        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.code_input).align(egui::Align2::LEFT_CENTER)
                    .password(!self.show_code)
                    .hint_text(tr("KH-XXXXXXXX-…（向服务器管理员索取）"))
                    .desired_width(ui.available_width() - 42.0)
                    .margin(Margin::symmetric(12, 9)),
            );
            if std::mem::take(&mut self.login.focus_code) {
                r.request_focus();
            }
            enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if th::icon_button(ui, if self.show_code { Icon::EyeOff } else { Icon::Eye }, tr("显示 / 隐藏授权码"), Tone::Normal).clicked() {
                self.show_code = !self.show_code;
            }
        });
        if !self.code_input.trim().is_empty() {
            if let Err(e) = &code_ok {
                th::warn_text(ui, e, th::RED());
            }
        }
        ui.add_space(8.0);
        field(ui, tr("备注名（可选）"));
        ui.add(egui::TextEdit::singleline(&mut self.server_label).align(egui::Align2::LEFT_CENTER).hint_text(tr("不写就用服务器自己的名字")).desired_width(f32::INFINITY).margin(Margin::symmetric(12, 9)));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            th::switch(ui, &mut self.cfg.remember_code);
            ui.label(tr("在本机记住授权码"));
        });
        ui.add_space(16.0);
        let mut go = false;
        ui.horizontal_wrapped(|ui| {
            let can = !connecting && !self.cfg.server.trim().is_empty() && !self.cfg.name.trim().is_empty() && code_ok.is_ok();
            go = (th::primary_button(ui, if connecting { tr("连接中…") } else { tr("进入服务器") }, 132.0, can).clicked() || enter) && can;
            let can_save = !self.cfg.server.trim().is_empty();
            let b = egui::Button::new(tr("只保存，不进入")).fill(th::RAISED()).corner_radius(th::r_btn()).min_size(vec2(0.0, 38.0));
            if ui.add_enabled(can_save, b).clicked() {
                let code = if self.cfg.remember_code { self.code_input.trim().to_string() } else { String::new() };
                let label = self.server_label.trim().to_string();
                remember(&mut self.cfg.servers, self.cfg.server.trim(), self.cfg.name.trim(), &code, &label);
                if !label.is_empty() {
                    // 改了备注名：以刚写的为准
                    let (a, n) = (self.cfg.server.trim().to_string(), self.cfg.name.trim().to_string());
                    if let Some(x) = self.cfg.servers.iter_mut().find(|x| x.addr == a && x.name == n) {
                        x.label = label;
                    }
                }
                self.login.manual = false;
            }
        });
        ui.add_space(12.0);
        if th::link_button(ui, tr("用邀请码加入")).clicked() {
            self.login.manual = false;
        }
        go
    }

    // ============================================================ 迷你小窗（窗口又窄又矮时，第 84 项）

    /// 频道名、这个频道里的人（说话时亮起、闭麦 / 静音的标记）、闭麦 / 静音 / 离开
    pub(crate) fn ui_mini(&mut self, ui: &mut egui::Ui) {
        let s = match std::mem::replace(&mut self.screen, Screen::Login { error: None }) {
            Screen::Main(s) => s,
            other => {
                self.screen = other;
                return;
            }
        };
        let full = ui.max_rect();
        ui.painter().rect_filled(full, CornerRadius::ZERO, th::BG());
        let ctx = ui.ctx().clone();
        let faces = self.faces_now(&s, &ctx);
        let me = s.me().cloned();
        let my_ch = me.as_ref().and_then(|u| u.channel_id);
        let mut toggled = false;
        // ---------------- 上：频道名、窗口置顶、放大
        let head = Rect::from_min_size(full.min + vec2(14.0, 0.0), vec2(full.width() - 20.0, 46.0));
        let mut h = ui.new_child(UiBuilder::new().max_rect(head).id_salt("mini_head").layout(Layout::right_to_left(Align::Center)));
        h.spacing_mut().item_spacing.x = 2.0;
        if th::icon_button(&mut h, Icon::Fullscreen, tr("回到完整界面"), Tone::Normal).clicked() {
            let z = ctx.zoom_factor().max(0.1);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(super::ui::BASE_W, super::ui::BASE_H) / z));
        }
        if th::icon_button(&mut h, Icon::Pin, if self.mini_top { tr("取消置顶") } else { tr("放在所有窗口上面") }, if self.mini_top { Tone::On } else { Tone::Normal }).clicked() {
            self.mini_top = !self.mini_top;
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.mini_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
        }
        let title = my_ch.and_then(|c| s.channels.iter().find(|x| x.id == c)).map(|c| c.name.clone()).unwrap_or_else(|| tr("没在语音频道").to_string());
        let g = th::truncated(h.painter(), &title, th::bold(th::H3), th::TEXT(), h.available_width() - 6.0);
        let gy = head.center().y - g.size().y / 2.0;
        h.painter().galley(pos2(head.left(), gy), g, th::TEXT());
        // ---------------- 下：三个按钮
        let muted = self.settings.muted.load(Ordering::Relaxed);
        let deaf = self.settings.deafened.load(Ordering::Relaxed);
        let bar = Rect::from_min_max(pos2(full.left() + 10.0, full.bottom() - 52.0), full.max - vec2(10.0, 10.0));
        let bw = (bar.width() - 14.0) / 3.0;
        let button = |ui: &mut egui::Ui, i: usize, icon: Icon, tip: &str, fill: Color32, ink: Color32, on: bool| -> bool {
            let r = Rect::from_min_size(bar.min + vec2(i as f32 * (bw + 7.0), 0.0), vec2(bw, bar.height()));
            let resp = ui.interact(r, ui.scope_id().with(("mini", i)), if on { Sense::click() } else { Sense::hover() });
            let p = ui.painter();
            p.rect_filled(r, th::r_btn(), if resp.hovered() && on { th::mix(fill, ink, 0.12) } else { fill });
            crate::icons::paint_with(p, Rect::from_center_size(r.center(), Vec2::splat(20.0)), icon, crate::icons::Tint::Fixed(if on { ink } else { th::TEXT_FAINT() }), crate::icons::Slot::Button);
            th::focus_ring(ui, &resp, r, th::r_btn());
            resp.on_hover_text(tip).clicked()
        };
        let off = |b: bool| if b { (th::RED_SOFT(), th::RED()) } else { (th::RAISED(), th::TEXT()) };
        let (f, i) = off(muted);
        if button(ui, 0, if muted { Icon::MicOff } else { Icon::Mic }, if muted { tr("取消闭麦") } else { tr("闭麦") }, f, i, true) {
            self.settings.muted.store(!muted, Ordering::Relaxed);
            toggled = true;
        }
        let (f, i) = off(deaf);
        if button(ui, 1, if deaf { Icon::HeadphonesOff } else { Icon::Headphones }, if deaf { tr("取消静音") } else { tr("静音：听不到别人") }, f, i, true) {
            self.settings.deafened.store(!deaf, Ordering::Relaxed);
            toggled = true;
        }
        let in_ch = my_ch.is_some();
        if button(ui, 2, Icon::Leave, tr("挂断（离开语音频道）"), if in_ch { th::BAD_FILL() } else { th::RAISED() }, Color32::WHITE, in_ch) {
            s.send(ClientMsg::LeaveChannel);
        }
        // ---------------- 中：成员
        let list = Rect::from_min_max(pos2(full.left() + 8.0, head.bottom()), pos2(full.right() - 8.0, bar.top() - 6.0));
        let mut c = ui.new_child(UiBuilder::new().max_rect(list).id_salt("mini_list"));
        c.set_clip_rect(list.intersect(ui.clip_rect()));
        match my_ch {
            None => {
                c.add_space(4.0);
                c.horizontal_wrapped(|ui| {
                    ui.add_space(6.0);
                    ui.label(RichText::new(tr("把窗口拉大可以看到完整界面")).color(th::TEXT_DIM()));
                });
            }
            Some(ch) => {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut c, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for u in s.users.iter().filter(|u| u.channel_id == Some(ch)) {
                        let is_me = u.id == s.user_id;
                        let talking = if self.demo.active {
                            self.demo.speaking.contains(&u.id)
                        } else if is_me {
                            self.settings.transmitting.load(Ordering::Relaxed)
                        } else {
                            self.voice.is_speaking(u.id)
                        };
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
                        let p = ui.painter();
                        if talking {
                            p.rect_filled(r, th::r_ctl(), th::SPEAK_SOFT());
                        }
                        let ava = Rect::from_center_size(pos2(r.left() + 8.0 + 15.0, r.center().y), Vec2::splat(30.0));
                        th::paint_avatar(p, ava, &u.name, &faces.face(u.id), false);
                        let mut right = r.right() - 10.0;
                        if u.deafened || u.muted {
                            crate::icons::paint(p, Rect::from_center_size(pos2(right - 8.0, r.center().y), Vec2::splat(16.0)), if u.deafened { Icon::HeadphonesOff } else { Icon::MicOff }, th::RED());
                            right -= 24.0;
                        } else if talking {
                            th::paint_bars(p, pos2(right - th::BARS_W, r.center().y), th::SPEAK(), true);
                            right -= th::BARS_W + 8.0;
                        }
                        let name = if is_me { tr!("{0}（我）", "0" => u.name) } else { u.name.clone() };
                        let g = th::truncated(p, &name, if talking { th::bold(th::BODY) } else { th::regular(th::BODY) }, if talking { th::TEXT() } else { th::TEXT_DIM() }, right - ava.right() - 12.0);
                        p.galley(pos2(ava.right() + 10.0, r.center().y - g.size().y / 2.0), g, th::TEXT());
                    }
                });
            }
        }
        self.screen = Screen::Main(s);
        // 说话的人亮起来要及时刷新
        ctx.request_repaint_after(Duration::from_millis(100));
        if toggled {
            self.sync_voice_state();
        }
    }

    // ============================================================ 界面语言

    /// 界面语言下拉框（第 94 项）：登录页右上角和设置 → 外观里都有；改了马上生效
    pub(crate) fn lang_combo(&mut self, ui: &mut egui::Ui) {
        let before = self.cfg.lang;
        let label = |v: u8| -> String {
            match v {
                1 => voc_i18n::Lang::Zh.native_name().into(),
                2 => voc_i18n::Lang::En.native_name().into(),
                3 => voc_i18n::Lang::Ja.native_name().into(),
                _ => tr!("跟随系统（{0}）", "0" => voc_i18n::system().native_name()),
            }
        };
        egui::ComboBox::from_id_salt("ui_lang").width(180.0).selected_text(label(before)).show_ui(ui, |ui| {
            for v in [0u8, 1, 2, 3] {
                ui.selectable_value(&mut self.cfg.lang, v, label(v));
            }
        });
        if self.cfg.lang != before {
            voc_i18n::set(voc_i18n::resolve(self.cfg.lang));
            crate::setup_fonts(ui.ctx());
            ui.ctx().request_repaint();
        }
    }
}

/// 输入框上面的小标题
fn field(ui: &mut egui::Ui, label: &str) {
    ui.label(RichText::new(label).size(th::SMALL).color(th::TEXT_DIM()));
}

/// 记一台服务器：同一个地址、同一个授权码（或同一个昵称）算同一条，更新它；没有就加到最后
fn remember(list: &mut Vec<SavedServer>, addr: &str, name: &str, code: &str, label: &str) {
    if addr.is_empty() {
        return;
    }
    let same = |x: &SavedServer| x.addr == addr && (x.name == name || !code.is_empty() && x.code == code);
    match list.iter_mut().find(|x| same(x)) {
        Some(x) => {
            x.name = name.to_string();
            // 没有选「记住授权码」：以前存过的也不留
            x.code = code.to_string();
            if !code.is_empty() {
                x.code_kept.clear();
            }
            if x.label.is_empty() {
                x.label = label.to_string();
            }
        }
        None => list.push(SavedServer { label: label.into(), addr: addr.into(), name: name.into(), code: code.into(), ..Default::default() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_each_server_once() {
        let mut v = Vec::new();
        remember(&mut v, "a.example", "小明", "KH-1", "开黑小队");
        remember(&mut v, "a.example", "小明", "KH-1", "开黑小队");
        assert_eq!(v.len(), 1);
        // 换了昵称、授权码一样：还是那一条
        remember(&mut v, "a.example", "明哥", "KH-1", "开黑小队");
        assert_eq!((v.len(), v[0].name.as_str()), (1, "明哥"));
        // 自己写过的备注名不被服务器的名字盖掉
        v[0].label = "老地方".into();
        remember(&mut v, "a.example", "明哥", "KH-1", "开黑小队");
        assert_eq!(v[0].label, "老地方");
        // 换了授权码（管理员重发）：更新
        remember(&mut v, "a.example", "明哥", "KH-2", "开黑小队");
        assert_eq!((v.len(), v[0].code.as_str()), (1, "KH-2"));
        // 同一台服务器上的另一个帐号、另一台服务器：各记各的
        remember(&mut v, "a.example", "小号", "KH-3", "");
        remember(&mut v, "b.example", "明哥", "KH-2", "");
        assert_eq!(v.len(), 3);
        // 地址是空的不记
        remember(&mut v, "", "明哥", "KH-2", "");
        assert_eq!(v.len(), 3);
    }
}
