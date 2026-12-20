//! 频道管理（第 98-30 项）、指挥（第 98-26 项）、同码两处登录的确认（第 98-86 项）、邀请码（第 98-2 项）。
//! 服务器有 FEATURE_CHANNELS2 才显示管理菜单；权限由服务器检查，这里只是不显示做不了的按钮。

use super::*;
use crate::theme as th;
use eframe::egui::RichText;
use voc_i18n::tr;

/// 频道右键菜单选了什么
pub(crate) enum ChanAct {
    Rename(u32, String),
    Delete(u32, String),
    Move(u32, u32),
}

/// 我能不能改 / 删这个频道：管理员，或频道的创建者
pub(crate) fn can_edit(s: &Session, ch: &ChannelInfo) -> bool {
    let Some(me) = s.me() else { return false };
    me.admin || (!ch.owner.is_empty() && ch.owner == me.tag)
}

/// 服务器认识频道管理 / 指挥
pub(crate) fn chan2(s: &Session) -> bool {
    s.features.iter().any(|f| f == voc_proto::FEATURE_CHANNELS2)
}

/// 频道右键菜单
pub(crate) fn channel_menu(ui: &mut egui::Ui, s: &Session, ch: &ChannelInfo, index: usize) -> Option<ChanAct> {
    let mut act = None;
    let admin = s.me().is_some_and(|m| m.admin);
    ui.set_min_width(180.0);
    ui.label(RichText::new(&ch.name).strong());
    if !can_edit(s, ch) {
        ui.label(RichText::new(tr("只有管理员和频道的创建者能改这个频道")).size(12.0).color(th::TEXT_FAINT()));
        return None;
    }
    if crate::icons::item(ui, crate::icons::Icon::Edit, tr("改名…")).clicked() {
        act = Some(ChanAct::Rename(ch.id, ch.name.clone()));
        ui.close();
    }
    if s.channels.len() > 1 && crate::icons::item_colored(ui, crate::icons::Icon::Trash, tr("删除频道…"), th::RED()).clicked() {
        act = Some(ChanAct::Delete(ch.id, ch.name.clone()));
        ui.close();
    }
    if admin {
        ui.separator();
        if index > 0 && crate::icons::item(ui, crate::icons::Icon::ChevronUp, tr("上移")).clicked() {
            act = Some(ChanAct::Move(ch.id, index as u32 - 1));
            ui.close();
        }
        if index + 1 < s.channels.len() && crate::icons::item(ui, crate::icons::Icon::ChevronDown, tr("下移")).clicked() {
            act = Some(ChanAct::Move(ch.id, index as u32 + 1));
            ui.close();
        }
    }
    act
}

impl App {
    /// 改名 / 删除频道的小窗口
    pub(crate) fn ui_channel_dialogs(&mut self, ctx: &egui::Context) {
        let Screen::Main(s) = &mut self.screen else {
            self.rename_channel = None;
            self.delete_channel = None;
            return;
        };
        if let Some((id, name)) = &mut self.rename_channel {
            let (id, mut open, mut ok) = (*id, true, false);
            egui::Window::new(RichText::new(tr("给频道改名")).strong()).id(egui::Id::unique("rename_ch")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
                let r = ui.add(egui::TextEdit::singleline(name).char_limit(voc_proto::MAX_NAME_LEN).desired_width(260.0));
                r.request_focus();
                ok = ui.button(tr("改名")).clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            });
            if ok && !name.trim().is_empty() {
                s.send(ClientMsg::RenameChannel { channel_id: id, name: name.trim().to_string() });
            }
            if ok || !open {
                self.rename_channel = None;
            }
        }
        if let Some((id, name)) = self.delete_channel.clone() {
            let (mut open, mut ok) = (true, false);
            egui::Window::new(RichText::new(tr("删除频道？")).strong()).id(egui::Id::unique("delete_ch")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
                ui.label(tr!("删除「{0}」？里面的人会被挪到第一个频道。", "0" => name));
                ui.horizontal(|ui| {
                    ok = ui.button(RichText::new(tr("删除")).color(th::RED())).clicked();
                    if ui.button(tr("取消")).clicked() {
                        self.delete_channel = None;
                    }
                });
            });
            if ok {
                s.send(ClientMsg::DeleteChannel { channel_id: id });
            }
            if ok || !open {
                self.delete_channel = None;
            }
        }
    }

    /// 同一授权码在别的设备上在线：要不要顶掉（第 98-86 项）
    pub(crate) fn ui_takeover(&mut self, ctx: &egui::Context) {
        let Some((device, since)) = self.takeover_ask.clone() else { return };
        let mut go = false;
        let mut cancel = false;
        egui::Window::new(RichText::new(tr("这个授权码已经在别处在线")).strong())
            .id(egui::Id::unique("takeover"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(tr!("「{0}」正在用这个授权码在线（{1} 登录）。要顶掉它、在这台电脑上登录吗？", "0" => device, "1" => th::fmt_time(since)));
                ui.label(RichText::new(tr("如果那台不是你自己的设备，说明授权码可能泄露了：请找管理员吊销，换一个新的。")).size(12.0).color(th::YELLOW()));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    go = ui.button(tr("顶掉，在这里登录")).clicked();
                    cancel = ui.button(tr("取消")).clicked();
                });
            });
        if go {
            self.takeover_ask = None;
            self.takeover_next = true;
            let ctx = ctx.clone();
            self.start_connect(&ctx);
        } else if cancel {
            self.takeover_ask = None;
        }
    }

    /// 每帧：我所在频道的指挥在说话时，其他人的声音压低（第 98-26 项，在自己这边做）
    pub(crate) fn sync_commander(&mut self) {
        let duck = match &self.screen {
            Screen::Main(s) => {
                let my_ch = s.me().and_then(|u| u.channel_id);
                s.channels.iter().find(|c| Some(c.id) == my_ch).and_then(|c| c.commander).filter(|id| *id != s.user_id)
            }
            _ => None,
        };
        let db = self.cfg.commander_duck_db.clamp(0.0, 30.0);
        self.mixer.lock().unwrap().set_duck(if db > 0.0 { duck } else { None }, db);
    }

    /// 登录页：「服务器地址」里粘贴了邀请码（第 98-2 项）就拆开填好；返回是否认出来了
    pub(crate) fn apply_invite(&mut self) -> bool {
        let Some(inv) = voc_proto::Invite::decode(&self.cfg.server) else { return false };
        self.cfg.server = inv.addr;
        self.code_input = inv.code;
        if self.cfg.name.trim().is_empty() && !inv.note.trim().is_empty() {
            self.cfg.name = inv.note;
        }
        true
    }
}
