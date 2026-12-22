//! 右边的聊天栏（第 110 项）：「本频道」「大家」「私聊」分开（第 110-C-16 / 110-D-29 条），
//! 消息列表、鼠标放上去的回应 / 回复、输入框、图片和文件、已读回执。

use super::shell::{Cx, Geo};
use super::*;
use crate::icons::Icon;
use crate::theme::{self as th, BoldText};
use eframe::egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Margin, Rect, RichText, Sense, Stroke, UiBuilder, Vec2};
use voc_i18n::{tr, trc};
use voc_proto::e2e::MsgCtl;

/// 消息在哪里
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Where {
    /// 服务器上所有人都看得到
    All,
    /// 只有这个语音频道里的人看得到
    Ch(u32),
    /// 和某个人（按昵称）
    Dm(String),
}

/// 聊天栏开着哪一页
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) enum Tab {
    /// 本频道（没进频道时显示「大家」）
    #[default]
    Ch,
    All,
    /// 私聊的列表
    Dms,
    Dm(String),
}

/// 最近收到的一条消息：聊天收起来时写在底部，全屏看共享时写在角上
#[derive(Clone)]
pub(crate) struct LastMsg {
    pub who: String,
    pub text: String,
    pub at: std::time::Instant,
    place: Where,
}

impl LastMsg {
    pub fn new(who: &str, text: &str, place: Where) -> Self {
        LastMsg { who: who.into(), text: text.into(), at: std::time::Instant::now(), place }
    }
}

/// 一个服务器上的全部聊天（只在内存里）
#[derive(Default)]
pub(super) struct ChatLog {
    pub all: Vec<ChatLine>,
    pub rooms: HashMap<u32, Vec<ChatLine>>,
    pub dms: Vec<DmThread>,
}

impl ChatLog {
    /// 覆盖清零再释放
    pub fn wipe(&mut self) {
        wipe_chat(&mut self.all);
        self.rooms.values_mut().for_each(wipe_chat);
        self.rooms.clear();
        self.dms.iter_mut().for_each(wipe_dm);
        self.dms.clear();
    }
}

/// 每个列表最多留这么多条
const MAX_LINES: usize = 1000;

/// 成员变化的提示：「小鱼、Mia 进来了」
const CAME: &str = voc_i18n::tn!("{name} 进来了");
const LEFT: &str = voc_i18n::tn!("{name} 走了");
/// 服务器广播的、连着来几条时可以合成一行的
const MERGE: [&str; 3] = [" 加入了服务器", " 离开了服务器", " 进来了"];

impl Session {
    pub(super) fn my_ch(&self) -> Option<u32> {
        self.me().and_then(|u| u.channel_id)
    }

    /// 现在开着的是哪个聊天（私聊列表不是一个聊天）
    pub(super) fn place(&self) -> Option<Where> {
        match &self.tab {
            Tab::Ch => Some(self.my_ch().map_or(Where::All, Where::Ch)),
            Tab::All => Some(Where::All),
            Tab::Dms => None,
            Tab::Dm(p) => Some(Where::Dm(p.clone())),
        }
    }

    pub(super) fn lines_at(&mut self, w: &Where) -> &mut Vec<ChatLine> {
        match w {
            Where::All => &mut self.chat,
            Where::Ch(c) => self.rooms.entry(*c).or_default(),
            Where::Dm(p) => &mut self.dm(p).lines,
        }
    }

    fn lines_ref(&self, w: &Where) -> &[ChatLine] {
        match w {
            Where::All => &self.chat,
            Where::Ch(c) => self.rooms.get(c).map(Vec::as_slice).unwrap_or_default(),
            Where::Dm(p) => self.dms.iter().find(|t| &t.peer == p).map(|t| t.lines.as_slice()).unwrap_or_default(),
        }
    }

    /// 有 (发送者, 编号) 这条消息的列表。dm = 私聊里的只在和 peer 的那段里找
    pub(super) fn lines_with(&mut self, key: (u32, u64), dm: Option<&str>) -> Option<&mut Vec<ChatLine>> {
        let has = |l: &[ChatLine]| l.iter().any(|x| matches!(x, ChatLine::User { id: Some(i), .. } if *i == key));
        if let Some(p) = dm {
            return self.dms.iter_mut().find(|t| t.peer == p).map(|t| &mut t.lines);
        }
        if has(&self.chat) {
            return Some(&mut self.chat);
        }
        self.rooms.values_mut().find(|l| has(l))
    }

    /// 聊天栏看得见吗（seen）：看得见的那一段清未读，之后来的也不算未读
    pub(super) fn look_at(&mut self, seen: bool) {
        // 这段私聊关掉了：回到私聊列表
        if let Tab::Dm(p) = &self.tab {
            if !self.dms.iter().any(|t| &t.peer == p) {
                self.tab = Tab::Dms;
            }
        }
        self.viewing = self.place().filter(|_| seen);
        match self.viewing.clone() {
            Some(Where::Dm(p)) => self.dm(&p).unread = 0,
            Some(w) => {
                self.unread.remove(&w);
            }
            None => {}
        }
    }

    pub(super) fn unread_of(&self, w: &Where) -> u32 {
        match w {
            Where::Dm(p) => self.dms.iter().find(|t| &t.peer == p).map_or(0, |t| t.unread),
            w => self.unread.get(w).copied().unwrap_or(0),
        }
    }

    pub(super) fn unread_dms(&self) -> u32 {
        self.dms.iter().map(|t| t.unread).sum()
    }

    /// 底部「聊天」按钮上的数字
    pub(super) fn unread_total(&self) -> u32 {
        self.unread_dms() + self.unread_of(&Where::All) + self.my_ch().map_or(0, |c| self.unread_of(&Where::Ch(c)))
    }

    /// 最后一条还没看的：谁、说了什么、在哪一页
    pub(super) fn last_unread(&self) -> Option<(String, String, Tab)> {
        let m = self.last_msg.as_ref()?;
        (self.unread_of(&m.place) > 0).then(|| {
            let tab = match &m.place {
                Where::All => Tab::All,
                Where::Ch(_) => Tab::Ch,
                Where::Dm(p) => Tab::Dm(p.clone()),
            };
            (m.who.clone(), m.text.clone(), tab)
        })
    }

    /// 加一行别人发来的：没在看就记未读
    pub(super) fn push_in(&mut self, w: Where, line: ChatLine) {
        let what = match &line {
            ChatLine::User { from, text, ext, .. } => Some((from.clone(), ext.poll.as_ref().map_or_else(|| text.replace('\n', " "), |p| tr!("发起了投票：{0}", "0" => p.question)))),
            ChatLine::Image(i) => Some((i.from.clone(), tr("[图片]").to_string())),
            ChatLine::File(f) => Some((f.from.clone(), tr!("[文件] {0}", "0" => f.name))),
            _ => None,
        };
        let lines = self.lines_at(&w);
        lines.push(line);
        if lines.len() > MAX_LINES {
            lines.drain(..lines.len() - MAX_LINES);
        }
        let Some((who, text)) = what else { return };
        if self.viewing.as_ref() != Some(&w) {
            match &w {
                Where::Dm(p) => {
                    let p = p.clone();
                    self.dm(&p).unread += 1;
                }
                w => *self.unread.entry(w.clone()).or_default() += 1,
            }
        }
        self.last_msg = Some(LastMsg { who, text, at: std::time::Instant::now(), place: w });
    }

    /// 在正看着的聊天里加一行提示（没在看聊天时：本频道，没进频道就「大家」）
    pub(super) fn note_here(&mut self, text: String) {
        let w = self.place().unwrap_or_else(|| self.my_ch().map_or(Where::All, Where::Ch));
        self.lines_at(&w).push(ChatLine::System(text));
    }

    /// 成员进出：连着的几条合成一行（第 110-C-17 条）
    fn moved(&mut self, w: &Where, who: &str, tail: &str) {
        let lines = self.lines_at(w);
        // 刚走又回来（或反过来）：把上一条改掉，不来回刷屏
        let mut merged = false;
        if let Some(ChatLine::Moves { who: names, tail: t }) = lines.last_mut() {
            if t == tail {
                if !names.iter().any(|n| n == who) {
                    names.push(who.to_string());
                }
                merged = true;
            }
        }
        if !merged {
            lines.push(ChatLine::Moves { who: vec![who.to_string()], tail: tail.to_string() });
        }
        if lines.len() > MAX_LINES {
            lines.drain(..lines.len() - MAX_LINES);
        }
    }

    /// 我在的频道里有人进来 / 走了
    pub(super) fn on_members(&mut self, prev: &[u32], now: &[u32]) {
        let Some(c) = self.my_ch() else { return };
        for id in now.iter().filter(|i| !prev.contains(i)) {
            let n = self.name_of(*id);
            self.moved(&Where::Ch(c), &n, " 进来了");
        }
        for id in prev.iter().filter(|i| !now.contains(i)) {
            // 已经离开服务器的人，成员列表里没有了：用记着的名字
            let n = self.users.iter().find(|u| u.id == *id).map(|u| u.name.clone()).or_else(|| self.gone_names.get(id).cloned());
            if let Some(n) = n {
                self.moved(&Where::Ch(c), &n, " 走了");
            }
        }
    }

    /// 服务器广播的提示：和本频道有关的放「本频道」，其他放「大家」
    pub(super) fn on_system(&mut self, raw: &str) {
        let ch = self.my_ch();
        let my_name = ch.and_then(|c| self.channels.iter().find(|x| x.id == c)).map(|c| format!("「{}」", c.name));
        if let Some(n) = &my_name {
            // 进了我在的频道：上面 on_members 自己写「小鱼 进来了」，不重复
            if raw.contains(" 进入了语音频道「") && raw.ends_with(n.as_str()) {
                return;
            }
            let commander = raw.ends_with("的指挥") && raw.contains(n.as_str());
            let sharing = raw.strip_suffix(" 开始了屏幕共享").is_some_and(|x| {
                self.users.iter().any(|u| u.channel_id == ch && (u.name == x || self.server_names.get(&u.id).is_some_and(|sn| sn == x)))
            });
            if commander || sharing {
                self.rooms.entry(ch.unwrap_or_default()).or_default().push(ChatLine::System(voc_i18n::tr_dyn(raw)));
                return;
            }
        }
        if let Some(tail) = MERGE.iter().find(|t| raw.ends_with(**t)) {
            let who = raw.strip_suffix(*tail).unwrap_or(raw).to_string();
            return self.moved(&Where::All, &who, tail);
        }
        self.push_in(Where::All, ChatLine::System(voc_i18n::tr_dyn(raw)));
    }

    /// 编辑 / 撤回 / 投票 / 表情要通知的人。mine = 自己发的那条：当时收到的人（后来走了的也要收到撤回）
    fn targets(&self, w: &Where, key: (u32, u64)) -> Vec<u32> {
        match w {
            Where::Dm(p) => self.id_by_name(p).into_iter().collect(),
            Where::All => self.users.iter().map(|u| u.id).filter(|i| *i != self.user_id).collect(),
            Where::Ch(c) => {
                let mut to: Vec<u32> = self.users.iter().filter(|u| u.id != self.user_id && u.channel_id == Some(*c)).map(|u| u.id).collect();
                let got = self.lines_ref(w).iter().find_map(|l| match l {
                    ChatLine::User { mine: true, id: Some(i), ext, .. } if *i == key => Some(ext.readers.clone()),
                    _ => None,
                });
                match got {
                    Some(r) if !r.is_empty() => to = r,
                    _ if key.0 != self.user_id && !to.contains(&key.0) => to.push(key.0),
                    _ => {}
                }
                to.retain(|i| self.users.iter().any(|u| u.id == *i));
                to
            }
        }
    }

    pub(super) fn take_log(&mut self) -> ChatLog {
        ChatLog { all: std::mem::take(&mut self.chat), rooms: std::mem::take(&mut self.rooms), dms: std::mem::take(&mut self.dms) }
    }

    /// 重新连上了：接着断线前的聊天，和正在看的那一页、没发出去的字
    pub(super) fn adopt(&mut self, mut old: Session) {
        let mut log = old.take_log();
        log.all.append(&mut self.chat);
        self.chat = log.all;
        for (c, mut l) in std::mem::take(&mut self.rooms) {
            log.rooms.entry(c).or_default().append(&mut l);
        }
        self.rooms = log.rooms;
        for t in std::mem::take(&mut self.dms) {
            match log.dms.iter_mut().find(|o| o.peer == t.peer) {
                Some(o) => {
                    o.lines.extend(t.lines);
                    o.unread += t.unread;
                }
                None => log.dms.push(t),
            }
        }
        self.dms = log.dms;
        self.tab = old.tab;
        self.unread = old.unread;
        self.last_msg = self.last_msg.take().or(old.last_msg);
        self.drafts = old.drafts;
        self.input_at = old.input_at;
        self.chat_input = old.chat_input;
    }

    /// 换了聊天：没发出去的字各留各的，免得发错地方
    fn sync_draft(&mut self) -> bool {
        let w = self.place();
        if self.input_at == w {
            return false;
        }
        let text = std::mem::take(&mut self.chat_input);
        if let (Some(old), false) = (self.input_at.take(), text.is_empty()) {
            self.drafts.insert(old, text);
        }
        if let Some(w) = &w {
            self.chat_input = self.drafts.remove(w).unwrap_or_default();
        }
        self.input_at = w;
        true
    }
}

/// 系统提示里一行「小鱼、Mia 进来了」
fn moves_text(s: &Session, who: &[String], tail: &str) -> String {
    let who: Vec<String> = who.iter().map(|n| s.real_names_in(n)).collect();
    let names = match who.len() {
        n if n > 4 => tr!("{names} 等 {n} 人", "names" => who[..3].join(tr("、")), "n" => n),
        _ => who.join(tr("、")),
    };
    match tail {
        " 进来了" => voc_i18n::fill(tr(CAME), &[("name", names)]),
        " 走了" => voc_i18n::fill(tr(LEFT), &[("name", names)]),
        t => voc_i18n::tr_dyn(&format!("{names}{t}")),
    }
}

/// 在一条消息上点了什么
enum MsgAct {
    React((u32, u64), String),
    Copy(String),
    Link(String),
    Jump((u32, u64)),
    Reply(voc_proto::e2e::ReplyRef),
    Recall(u64),
    Edit(u64, String),
    Vote((u32, u64), Vec<u8>),
    PollClose(u64),
    Open(egui::TextureHandle),
    File((u32, u64), FileAct),
    /// 点了头像：名片
    Card(u32, Rect),
}

/// 消息的菜单（右键、「更多」共用）
fn msg_menu(ui: &mut egui::Ui, from: &str, text: &str, id: Option<(u32, u64)>, mine: bool, editable: bool, act: &mut Option<MsgAct>) {
    if let Some(mid) = id {
        ui.horizontal(|ui| {
            for e in voc_proto::e2e::REACTIONS {
                if ui.button(RichText::new(e).size(th::H2)).clicked() {
                    *act = Some(MsgAct::React(mid, e.to_string()));
                    ui.close();
                }
            }
        });
        ui.separator();
    }
    if let Some(mid) = id {
        if crate::icons::item(ui, Icon::Reply, tr("回复")).clicked() {
            *act = Some(reply_act(from, text, mid));
            ui.close();
        }
    }
    if crate::icons::item(ui, Icon::Copy, tr("复制")).clicked() {
        *act = Some(MsgAct::Copy(text.to_string()));
        ui.close();
    }
    if let (Some(mid), true) = (id, mine) {
        if editable && crate::icons::item(ui, Icon::Edit, tr("编辑")).on_hover_text(tr("改这条消息，大家那边会标「已编辑」（对方是旧版本时还是原文）。也可以在空输入框里按 ↑")).clicked() {
            *act = Some(MsgAct::Edit(mid.1, text.to_string()));
            ui.close();
        }
        if crate::icons::item_colored(ui, Icon::Undo, tr("撤回"), th::RED()).on_hover_text(tr("从大家的 VOC 里删掉这条消息（对方是旧版本时删不掉）")).clicked() {
            *act = Some(MsgAct::Recall(mid.1));
            ui.close();
        }
    }
}

fn reply_act(from: &str, text: &str, mid: (u32, u64)) -> MsgAct {
    let snippet: String = text.chars().take(voc_proto::e2e::REPLY_SNIPPET).collect();
    MsgAct::Reply(voc_proto::e2e::ReplyRef { from: mid.0, id: mid.1, name: from.to_string(), text: snippet })
}

impl App {
    pub(crate) fn talk(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, g: &Geo) {
        let r = ui.max_rect();
        if s.sync_draft() {
            self.editing = None;
            let here = s.place();
            self.reply_to = self.reply_to.take().filter(|(w, _)| Some(w) == here.as_ref());
            self.chat_search_jump = false;
        }
        // ---------------- 顶上：三页 + 搜索
        let head_h = if g.narrow { 50.0 } else { 56.0 };
        let head = Rect::from_min_size(r.min, vec2(r.width(), head_h));
        self.talk_head(ui, s, cx, head, g);
        let mut body = Rect::from_min_max(pos2(r.left(), head.bottom()), r.max);
        if let Tab::Dms = s.tab {
            return self.dm_list(ui, s, cx, body);
        }
        let Some(w) = s.place() else { return };
        if let Where::Dm(p) = &w {
            let h = Rect::from_min_size(body.min, vec2(body.width(), 48.0));
            self.dm_head(ui, s, cx, h, p);
            body.min.y = h.bottom();
        }
        // ---------------- 搜索
        let q = if self.chat_search_open { self.chat_search.trim().to_lowercase() } else { String::new() };
        let hits: Vec<usize> = if q.is_empty() {
            Vec::new()
        } else {
            s.lines_ref(&w)
                .iter()
                .enumerate()
                .filter(|(_, l)| match l {
                    ChatLine::User { from, text, .. } => text.to_lowercase().contains(&q) || from.to_lowercase().contains(&q),
                    ChatLine::System(t) => t.to_lowercase().contains(&q),
                    _ => false,
                })
                .map(|(i, _)| i)
                .collect()
        };
        if self.chat_search_open {
            let h = Rect::from_min_size(body.min, vec2(body.width(), 44.0));
            self.search_bar(ui, h, &q, hits.len());
            body.min.y = h.bottom();
        }
        if self.chat_search_hit >= hits.len() {
            self.chat_search_hit = hits.len().saturating_sub(1);
        }
        let cur = hits.get(self.chat_search_hit).copied();
        let jump = std::mem::take(&mut self.chat_search_jump);
        // ---------------- 输入框（高度会变：回复、提及、命令提示），上面是消息
        let mut c = ui.new_child(UiBuilder::new().max_rect(body).id_salt("talk_body"));
        c.set_clip_rect(body.intersect(ui.clip_rect()));
        let live = cx.live();
        egui::Panel::bottom("talk_input").frame(egui::Frame::new().inner_margin(Margin { left: 14, right: 14, top: 4, bottom: 14 })).show_separator_line(false).show(&mut c, |ui| {
            if !live {
                ui.disable();
            }
            self.input(ui, s, cx, &w);
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(&mut c, |ui| {
            let act = self.messages(ui, s, cx, &w, &hits, cur, jump);
            if let Some(a) = act {
                self.msg_act(ui.ctx(), s, &w, a);
            }
        });
    }

    fn talk_head(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, r: Rect, g: &Geo) {
        let mut c = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(10.0, 0.0))).id_salt("talk_head").layout(Layout::left_to_right(Align::Center)));
        let ui = &mut c;
        ui.spacing_mut().item_spacing.x = 4.0;
        if self.swap_chat && th::icon_button_sized(ui, Icon::Back, tr("回到房间"), th::Tone::Normal, 38.0, 19.0).clicked() {
            self.swap_chat = false;
        }
        let in_ch = cx.ch.is_some();
        let sel = match &s.tab {
            Tab::Ch if in_ch => 0,
            Tab::Ch | Tab::All => 1,
            _ => 2,
        };
        let dot_all = s.unread_of(&Where::All) > 0;
        let n_ch = cx.ch.map_or(0, |c| s.unread_of(&Where::Ch(c)));
        let n_dm = s.unread_dms();
        // 三个等宽的格子，字不够位置时按比例缩
        let fonts = [tr("本频道"), tr("大家"), trc("私聊@@标签")];
        let room = ui.available_width() - 40.0;
        // 有新消息：字后面跟一个红点（大家）或数字
        let mark = |i: usize| match i {
            0 if sel != 0 && n_ch > 0 => 22.0,
            1 if sel != 1 && dot_all => 14.0,
            2 if n_dm > 0 => 22.0,
            _ => 0.0,
        };
        let ws: Vec<f32> = fonts.iter().enumerate().map(|(i, t)| ui.painter().layout_no_wrap(t.to_string(), th::bold(th::BODY), Color32::PLACEHOLDER).size().x + 26.0 + mark(i)).collect();
        let total: f32 = ws.iter().sum::<f32>() + 6.0;
        let k = (room / total).min(1.0);
        let (bar, _) = ui.allocate_exact_size(vec2(total * k, 36.0), Sense::hover());
        ui.painter().rect_filled(bar, th::r_btn(), th::RAISED());
        let mut x = bar.left() + 3.0;
        for (i, t) in fonts.iter().enumerate() {
            let cell = Rect::from_min_size(pos2(x, bar.top() + 3.0), vec2(ws[i] * k, 30.0));
            x += ws[i] * k;
            let resp = ui.interact(cell, ui.scope_id().with(("talk_tab", i)), Sense::click());
            let on = i == sel;
            let off = i == 0 && !in_ch;
            let p = ui.painter();
            if on {
                p.rect_filled(cell, th::r_ctl(), th::SEG_ON());
            }
            let col = if on || resp.hovered() && !off { th::TEXT() } else if off { th::TEXT_FAINT() } else { th::TEXT_DIM() };
            let m = mark(i);
            let drawn = p.text(cell.center() - vec2(m / 2.0, 0.0), Align2::CENTER_CENTER, *t, if on { th::bold(th::BODY) } else { th::regular(th::BODY) }, col);
            if m > 0.0 {
                let at = pos2(drawn.right() + m / 2.0 + 2.0, cell.center().y);
                match i {
                    0 => {
                        th::paint_count(p, at, n_ch);
                    }
                    1 => {
                        p.circle_filled(at, 4.0, th::BAD_FILL());
                    }
                    _ => {
                        th::paint_count(p, at, n_dm);
                    }
                }
            }
            th::focus_ring(ui, &resp, cell, th::r_ctl());
            let tip = match i {
                0 if off => tr("进了语音频道才有。只有频道里的人看得到"),
                0 => tr("只有这个语音频道里的人看得到"),
                1 => tr("服务器上所有在线的人都看得到"),
                _ => tr("只有你们两个看得到"),
            };
            if resp.on_hover_text(tip).clicked() && !off {
                s.tab = match i {
                    0 => Tab::Ch,
                    1 => Tab::All,
                    _ => Tab::Dms,
                };
            }
        }
        let _ = g;
        if !matches!(s.tab, Tab::Dms) {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let tone = if self.chat_search_open { th::Tone::On } else { th::Tone::Normal };
                if th::icon_button_sized(ui, Icon::Search, tr("搜索聊天（只在本机的记录里搜）"), tone, 36.0, 18.0).clicked() {
                    self.chat_search_open = !self.chat_search_open;
                    self.chat_search.clear();
                    self.chat_search_focus = self.chat_search_open;
                }
            });
        }
    }

    fn search_bar(&mut self, ui: &mut egui::Ui, r: Rect, q: &str, n: usize) {
        let mut c = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(14.0, 3.0))).id_salt("talk_search").layout(Layout::right_to_left(Align::Center)));
        let ui = &mut c;
        ui.spacing_mut().item_spacing.x = 2.0;
        let mut step: i32 = 0;
        if th::mini_icon_button(ui, Icon::Close, tr("关掉搜索")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.chat_search_open = false;
            self.chat_search.clear();
        }
        if !q.is_empty() && n > 0 {
            if self.chat_search_hit == usize::MAX {
                self.chat_search_hit = n - 1;
            }
            if th::mini_icon_button(ui, Icon::ChevronDown, tr("下一条")).clicked() {
                step = 1;
            }
            if th::mini_icon_button(ui, Icon::ChevronUp, tr("上一条")).clicked() {
                step = -1;
            }
        }
        if !q.is_empty() {
            let t = if n == 0 { tr("没找到").to_string() } else { format!("{} / {n}", (self.chat_search_hit + 1).min(n)) };
            ui.label(RichText::new(t).size(th::SMALL).color(th::TEXT_FAINT()));
            ui.add_space(4.0);
        }
        let e = egui::TextEdit::singleline(&mut self.chat_search).align(egui::Align2::LEFT_CENTER).hint_text(tr("搜索这里的聊天")).desired_width(ui.available_width() - 8.0).margin(Margin::symmetric(10, 7));
        let e = ui.add(e);
        if std::mem::take(&mut self.chat_search_focus) {
            e.request_focus();
        }
        if e.changed() {
            self.chat_search_hit = usize::MAX; // 新的搜索：跳到最近的一条
            self.chat_search_jump = true;
        }
        if e.has_focus() {
            ui.input(|i| {
                if i.key_pressed(egui::Key::ArrowUp) {
                    step = -1;
                } else if i.key_pressed(egui::Key::ArrowDown) {
                    step = 1;
                }
            });
        }
        if step != 0 && n > 0 {
            let at = self.chat_search_hit.min(n - 1) as i32 + step;
            self.chat_search_hit = at.clamp(0, n as i32 - 1) as usize;
            self.chat_search_jump = true;
        }
    }

    // ============================================================ 私聊列表

    fn dm_list(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, r: Rect) {
        let mut c = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(10.0, 0.0))).id_salt("dm_list"));
        c.set_clip_rect(r.intersect(ui.clip_rect()));
        let mut open = None;
        let mut shut = None;
        if s.dms.is_empty() {
            c.add_space((r.height() * 0.3).min(160.0));
            c.vertical_centered(|ui| {
                crate::icons::show(ui, Icon::Chat, 34.0, th::TEXT_FAINT());
                ui.add_space(4.0);
                ui.label(RichText::new(tr("还没有私聊")).b());
                ui.label(RichText::new(tr("点谁的头像，选「私聊」就能开始。只有你们两个看得到。")).size(th::SMALL).color(th::TEXT_DIM()));
            });
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut c, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            // 最近说过话的在上面
            let mut order: Vec<usize> = (0..s.dms.len()).collect();
            let last_ts = |t: &DmThread| {
                t.lines.iter().rev().find_map(|l| match l {
                    ChatLine::User { ts, .. } => Some(*ts),
                    ChatLine::Image(i) => Some(i.ts),
                    ChatLine::File(f) => Some(f.ts),
                    _ => None,
                })
            };
            order.sort_by_key(|i| std::cmp::Reverse(last_ts(&s.dms[*i]).unwrap_or(0)));
            for i in order {
                let t = &s.dms[i];
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::click());
                let hover = resp.hovered() || ui.rect_contains_pointer(r);
                let p = ui.painter();
                if hover {
                    p.rect_filled(r, th::r_btn(), th::PANEL());
                }
                let a = Rect::from_center_size(pos2(r.left() + 30.0, r.center().y), Vec2::splat(40.0));
                let face = cx.faces.face_of(&t.peer);
                th::paint_avatar(p, a, &t.peer, &face, false);
                th::paint_badge(p, a, face.status, if hover { th::p().panel } else { th::p().bg });
                let last = t.lines.iter().rev().find_map(|l| match l {
                    ChatLine::User { text, mine, ext, .. } => {
                        let x = ext.poll.as_ref().map_or_else(|| text.replace('\n', " "), |p| p.question.clone());
                        Some(if *mine { tr!("我：{0}", "0" => x) } else { x })
                    }
                    ChatLine::Image(_) => Some(tr("[图片]").to_string()),
                    ChatLine::File(f) => Some(tr!("[文件] {0}", "0" => f.name)),
                    ChatLine::System(t) => Some(t.clone()),
                    _ => None,
                });
                let x = a.right() + 11.0;
                let mut right = r.right() - 12.0;
                if hover {
                    // 关掉：内容会清除
                    let b = Rect::from_center_size(pos2(right - 10.0, r.center().y), Vec2::splat(28.0));
                    let br = ui.interact(b, ui.scope_id().with(("dm_close", &t.peer)), Sense::click());
                    if br.hovered() {
                        ui.painter().circle_filled(b.center(), 14.0, th::HOVER());
                    }
                    crate::icons::paint(ui.painter(), b.shrink(7.0), Icon::Close, th::TEXT_DIM());
                    if br.on_hover_text(tr("关掉这段私聊（内容会清除）")).clicked() {
                        shut = Some(t.peer.clone());
                    }
                    right -= 34.0;
                } else if let Some(ts) = last_ts(t) {
                    let g = ui.painter().layout_no_wrap(th::fmt_time(ts), th::num(th::SMALL), th::TEXT_FAINT());
                    let gw = g.size().x;
                    ui.painter().galley(pos2(right - gw, r.top() + 14.0), g, th::TEXT_FAINT());
                    if t.unread > 0 {
                        th::paint_count(ui.painter(), pos2(right - 9.0, r.bottom() - 19.0), t.unread);
                    }
                    right -= gw + 10.0;
                }
                let p = ui.painter();
                let ng = th::truncated(p, &t.peer, th::bold(th::BODY), th::TEXT(), right - x);
                p.galley(pos2(x, r.top() + 12.0), ng, th::TEXT());
                let lg = th::truncated(p, last.as_deref().unwrap_or(tr("还没说过话")), th::regular(th::SMALL), if t.unread > 0 { th::TEXT() } else { th::TEXT_DIM() }, right - x);
                p.galley(pos2(x, r.top() + 34.0), lg, th::TEXT_DIM());
                th::focus_ring(ui, &resp, r, th::r_btn());
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    open = Some(t.peer.clone());
                }
            }
            ui.add_space(12.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(tr("想找别人：点他的头像，选「私聊」。")).size(th::SMALL).color(th::TEXT_FAINT())));
        });
        if let Some(p) = open {
            s.tab = Tab::Dm(p);
        }
        if let Some(p) = shut {
            self.close_dm(s, &p);
        }
    }

    fn close_dm(&mut self, s: &mut Session, peer: &str) {
        if let Some(i) = s.dms.iter().position(|t| t.peer == peer) {
            let mut t = s.dms.remove(i);
            wipe_dm(&mut t);
        }
        s.drafts.remove(&Where::Dm(peer.to_string()));
        if matches!(&s.tab, Tab::Dm(p) if p == peer) {
            s.tab = Tab::Dms;
        }
    }

    fn dm_head(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, r: Rect, peer: &str) {
        let mut c = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(8.0, 0.0))).id_salt("dm_head").layout(Layout::left_to_right(Align::Center)));
        let ui = &mut c;
        ui.spacing_mut().item_spacing.x = 8.0;
        if th::icon_button_sized(ui, Icon::Back, tr("所有私聊"), th::Tone::Normal, 34.0, 18.0).clicked() {
            s.tab = Tab::Dms;
        }
        let id = s.id_by_name(peer);
        let face = cx.faces.face_of(peer);
        let av = th::avatar(ui, peer, 30.0, id.is_some_and(|i| cx.speaking.contains(&i)), &face, th::p().bg);
        if let (Some(i), true) = (id, av.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()) {
            self.toggle_pop(super::shell::Pop::Card(i), av.rect);
        }
        let st = match id.and_then(|i| s.users.iter().find(|u| u.id == i)) {
            None => tr("不在线").to_string(),
            Some(u) if u.channel_id.is_some() && u.channel_id == cx.ch => tr("也在这个频道").to_string(),
            Some(u) => u.channel_id.and_then(|c| s.channels.iter().find(|x| x.id == c)).map(|c| tr!("在 {0}", "0" => c.name)).unwrap_or_else(|| tr("在线").to_string()),
        };
        let room = ui.available_width() - 44.0;
        let ng = th::truncated(ui.painter(), peer, th::bold(th::BODY), th::TEXT(), room * 0.6);
        let left = room - ng.size().x - 8.0;
        ui.add(egui::Label::new(ng).selectable(false));
        let sg = th::truncated(ui.painter(), &st, th::regular(th::SMALL), th::TEXT_FAINT(), left);
        ui.add(egui::Label::new(sg).selectable(false));
        let mut shut = false;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            shut = th::icon_button_sized(ui, Icon::Close, tr("关掉这段私聊（内容会清除）"), th::Tone::Normal, 32.0, 16.0).clicked();
        });
        if shut {
            self.close_dm(s, peer);
        }
    }

    // ============================================================ 消息

    #[allow(clippy::too_many_arguments)]
    fn messages(&mut self, ui: &mut egui::Ui, s: &Session, cx: &Cx, w: &Where, hits: &[usize], cur: Option<usize>, jump: bool) -> Option<MsgAct> {
        let mut act: Option<MsgAct> = None;
        let k = self.cfg.chat_font_pct.clamp(80, 160) as f32 / 100.0;
        let read_on = self.cfg.read_receipts;
        let lines = s.lines_ref(w);
        let dm_view = matches!(w, Where::Dm(_));
        // 已读（第 93-15 项）：私聊里「已读」只写在我最后一条被读过的消息下面
        let last_read = lines.iter().rposition(|l| matches!(l, ChatLine::User { mine: true, ext, .. } if !ext.read_by.is_empty()));
        // 点了引用：跳到原消息、底色闪 1.5 秒
        let flash = self.jump_to_msg.filter(|(_, t)| t.elapsed() < Duration::from_millis(1500)).map(|(m, _)| m);
        if flash.is_none() {
            self.jump_to_msg = None;
        }
        let mut scroll_once = flash.is_some() && self.jump_to_msg.is_some_and(|(_, t)| t.elapsed() < Duration::from_millis(120));
        let mut jump = jump;
        let area = ui.max_rect();
        let key = egui::Id::unique(("talk_h", w));
        // 上一帧的内容高度：不满一屏时贴着输入框（第 110-D-31 条）
        let used: f32 = ui.ctx().data(|d| d.get_temp(key)).unwrap_or(0.0);
        let bar_key = egui::Id::unique("msg_bar");
        let bar_was: Option<((u32, u64), Rect)> = ui.ctx().data(|d| d.get_temp(bar_key));
        let mut bar_now: Option<((u32, u64), Rect)> = None;
        let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|p| area.contains(*p) && ui.is_enabled());
        let menu_any = egui::Popup::is_any_open(ui.ctx());
        egui::ScrollArea::vertical().id_salt(("talk", w)).stick_to_bottom(hits.is_empty()).auto_shrink([false, false]).show(ui, |ui| {
            if (k - 1.0).abs() > 0.01 {
                for f in ui.style_mut().text_styles.values_mut() {
                    f.size *= k;
                }
            }
            ui.spacing_mut().item_spacing.y = 3.0;
            let pad = (area.height() - used).max(0.0);
            ui.add_space(pad);
            let start = ui.min_rect().height();
            ui.add_space(12.0);
            if lines.is_empty() {
                self.empty_talk(ui, s, w);
            }
            let mut prev: Option<(&str, u64)> = None;
            for (li, line) in lines.iter().enumerate() {
                let (from, ts, mine) = match line {
                    ChatLine::User { from, ts, mine, .. } => (from.as_str(), *ts, *mine),
                    ChatLine::Image(i) => (i.from.as_str(), i.ts, i.mine),
                    ChatLine::File(f) => (f.from.as_str(), f.ts, f.mine),
                    ChatLine::System(t) => {
                        note_line(ui, &s.real_names_in(t), k);
                        prev = None;
                        continue;
                    }
                    ChatLine::Moves { who, tail } => {
                        note_line(ui, &moves_text(s, who, tail), k);
                        prev = None;
                        continue;
                    }
                };
                // 同一人 5 分钟内的连续消息合并显示
                let grouped = prev.is_some_and(|(p, t)| p == from && ts.saturating_sub(t) < 300_000);
                prev = Some((from, ts));
                let id = if let ChatLine::User { id, .. } = line { *id } else { None };
                let at_me = matches!(line, ChatLine::User { text, mine: false, .. } if crate::app::mentions(text, &cx.my_name));
                let is_cur = cur == Some(li);
                let flashing = flash.is_some() && id == flash;
                ui.add_space(if grouped { 1.0 } else { 11.0 });
                let bg = ui.painter().add(egui::Shape::Noop);
                let inner = ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(14.0);
                    if grouped {
                        ui.add_space(42.0);
                    } else {
                        let av = th::avatar(ui, from, 32.0, false, &cx.faces.face_of(from), th::p().bg).interact(Sense::click());
                        if let Some(uid) = cx.faces.id_of(from) {
                            let rect = av.rect;
                            if av.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                act = Some(MsgAct::Card(uid, rect));
                            }
                        }
                        ui.add_space(10.0);
                    }
                    let w = ui.available_width() - 14.0;
                    ui.vertical(|ui| {
                        ui.set_max_width(w);
                        ui.spacing_mut().item_spacing.y = 3.0;
                        if !grouped {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 7.0;
                                let chosen = cx.faces.id_of(from).and_then(|i| cx.faces.shown(i).color);
                                let c = chosen.map(th::chosen_name_color).unwrap_or(if mine { th::ACCENT_TEXT() } else { th::TEXT() });
                                let g = th::truncated(ui.painter(), from, th::bold(th::BODY * k), c, w * 0.6);
                                ui.add(egui::Label::new(g).selectable(false));
                                ui.label(RichText::new(th::fmt_time(ts)).size(th::SMALL).color(th::TEXT_FAINT()));
                                if at_me {
                                    th::pill(ui, tr("@你"), th::WARN(), th::YELLOW_SOFT());
                                }
                            });
                        }
                        match line {
                            ChatLine::User { text, reactions, ext, .. } => {
                                let look = Look { at_me, hit: hits.contains(&li), cur: is_cur, k };
                                let r = self.text_body(ui, s, (from, text.as_str()), (id, mine), reactions, ext, look, &mut act);
                                if is_cur && jump || flashing && scroll_once {
                                    r.scroll_to_me(Some(Align::Center));
                                    jump = false;
                                    scroll_once = false;
                                }
                                // 已读：私聊只在最后一条下写「已读」；频道里每条写几个人读了
                                if mine && read_on && !ext.read_by.is_empty() {
                                    let label = if dm_view {
                                        (Some(li) == last_read).then(|| tr("已读").to_string())
                                    } else if !ext.readers.is_empty() && ext.readers.iter().all(|r| ext.read_by.contains(r)) {
                                        Some(tr("全部已读").to_string())
                                    } else {
                                        Some(tr!("{0} 人已读", "0" => ext.read_by.len()))
                                    };
                                    if let Some(l) = label {
                                        let names: Vec<String> = ext.read_by.iter().map(|w| s.name_of(*w)).collect();
                                        ui.label(RichText::new(l).size(th::SMALL).color(th::TEXT_FAINT())).on_hover_text(tr!("{0} 已读", "0" => names.join(tr("、"))));
                                    }
                                }
                            }
                            ChatLine::Image(img) => image_body(ui, img, &mut act),
                            ChatLine::File(f) => {
                                if let Some(a) = file_card(ui, f) {
                                    act = Some(MsgAct::File(f.key, a));
                                }
                            }
                            _ => {}
                        }
                    });
                });
                // ---- 鼠标放上去：底色 + 右上角的回应 / 回复 / 更多（第 110-C-18 条）
                let row = Rect::from_x_y_ranges(egui::Rangef::new(area.left() + 6.0, area.right() - 6.0), inner.response.rect.y_range()).expand2(vec2(0.0, 4.0));
                let on_other_bar = pointer.is_some_and(|p| bar_was.is_some_and(|(m, b)| Some(m) != id && b.contains(p)));
                let on_my_bar = pointer.is_some_and(|p| bar_was.is_some_and(|(m, b)| Some(m) == id && b.contains(p)));
                let menu_id = egui::Id::unique(("msg_more", id));
                let menu = id.is_some() && egui::Popup::is_id_open(ui.ctx(), menu_id);
                let hovered = menu || !menu_any && (on_my_bar || !on_other_bar && pointer.is_some_and(|p| row.contains(p)));
                let fill = if flashing {
                    Some(th::ACCENT_SOFT())
                } else if at_me {
                    Some(th::YELLOW_SOFT())
                } else if hovered {
                    Some(th::PANEL())
                } else {
                    None
                };
                if let Some(f) = fill {
                    ui.painter().set(bg, egui::epaint::RectShape::filled(row, th::r_ctl(), f));
                }
                if let (true, Some(mid), ChatLine::User { text, ext, .. }) = (hovered, id, line) {
                    let b = msg_bar(ui, row, area, mid, |_, more| {
                        egui::Popup::menu(more).id(menu_id).show(|ui| msg_menu(ui, from, text, id, mine, ext.editable(), &mut act));
                    });
                    match b.1 {
                        Some(BarHit::React(e)) => act = Some(MsgAct::React(mid, e.into())),
                        Some(BarHit::Reply) => act = Some(reply_act(from, text, mid)),
                        None => {}
                    }
                    bar_now = Some((mid, b.0));
                }
            }
            ui.add_space(8.0);
            let h = ui.min_rect().height() - start;
            if (h - used).abs() > 0.5 {
                ui.ctx().data_mut(|d| d.insert_temp(key, h));
                ui.ctx().request_repaint();
            }
        });
        ui.ctx().data_mut(|d| match bar_now {
            Some(b) => {
                d.insert_temp(bar_key, b);
            }
            None => {
                d.remove::<((u32, u64), Rect)>(bar_key);
            }
        });
        act
    }

    fn empty_talk(&self, ui: &mut egui::Ui, s: &Session, w: &Where) {
        let (title, sub) = match w {
            Where::Ch(c) => {
                let n = s.channels.iter().find(|x| x.id == *c).map(|x| x.name.as_str()).unwrap_or("?");
                (tr("这里还没有人说话").to_string(), tr!("只有 {0} 里的人看得到。", "0" => n))
            }
            Where::All => (tr("还没有消息").to_string(), tr("服务器上所有在线的人都看得到。").to_string()),
            Where::Dm(p) => (tr!("和 {p} 的私聊", "p" => p), tr("只有你们两个看得到，关掉这段私聊或关掉 VOC 后清除。").to_string()),
        };
        ui.vertical_centered(|ui| {
            ui.add_space(20.0);
            crate::icons::show(ui, Icon::Chat, 32.0, th::TEXT_FAINT());
            ui.add_space(4.0);
            ui.label(RichText::new(title).b());
            ui.label(RichText::new(sub).size(th::SMALL).color(th::TEXT_DIM()));
            ui.label(RichText::new(tr("端到端加密，服务器看不到内容。")).size(th::SMALL).color(th::TEXT_FAINT()));
            ui.add_space(30.0);
        });
    }

    /// 一条文字消息的正文：引用、投票、命令结果、链接、「已编辑」、表情回应
    #[allow(clippy::too_many_arguments)]
    fn text_body(&self, ui: &mut egui::Ui, s: &Session, (from, text): (&str, &str), (id, mine): (Option<(u32, u64)>, bool), reactions: &[(String, Vec<u32>)], ext: &MsgExt, look: Look, act: &mut Option<MsgAct>) -> egui::Response {
        let my_id = s.user_id;
        // 回复的引用：点一下跳到原消息
        if let Some(r) = &ext.reply {
            let g = th::truncated(ui.painter(), &tr!("{0}：{1}", "0" => r.name, "1" => r.text), th::regular(th::SMALL * look.k), th::TEXT_FAINT(), ui.available_width() - 14.0);
            let (q, resp) = ui.allocate_exact_size(vec2(g.size().x + 12.0, g.size().y + 2.0), Sense::click());
            let col = if resp.hovered() { th::ACCENT() } else { th::BORDER() };
            ui.painter().rect_filled(Rect::from_min_size(q.min, vec2(3.0, q.height())), CornerRadius::same(2), col);
            ui.painter().galley(q.min + vec2(11.0, 1.0), g, th::TEXT_FAINT());
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tr("点击跳到原消息")).clicked() {
                *act = Some(MsgAct::Jump((r.from, r.id)));
            }
        }
        let mut resps = Vec::new();
        if let (Some(p), Some(mid)) = (&ext.poll, id) {
            // 投票卡片（第 98-55 项）
            let inner = ui.scope(|ui| chatx::poll_card(ui, p, my_id, mid.0 == my_id, |v| s.name_of(v)));
            match inner.inner {
                Some(chatx::PollAct::Vote(c)) => *act = Some(MsgAct::Vote(mid, c)),
                Some(chatx::PollAct::Close) => *act = Some(MsgAct::PollClose(mid.1)),
                None => {}
            }
            resps.push(inner.response);
        } else if let Some(c) = &ext.cmd {
            // 小命令的结果（第 98-56 项）：按自己的语言显示，强调色
            let rt = RichText::new(chatx::cmd_text(from, c)).b().color(th::ACCENT_TEXT());
            resps.push(ui.add(egui::Label::new(rt).wrap().sense(Sense::click())));
        } else {
            let (r, link) = para(ui, text, look);
            if link.is_some() {
                *act = link.map(MsgAct::Link);
            }
            resps.push(r);
        }
        for r in &resps {
            r.context_menu(|ui| msg_menu(ui, from, text, id, mine, ext.editable(), act));
        }
        // 编辑过（第 98-43 项）：正文后面标「已编辑」，悬停看编辑时间
        if let Some(at) = ext.edited {
            ui.label(RichText::new(tr("（已编辑）")).size(th::SMALL).color(th::TEXT_FAINT())).on_hover_text(tr!("编辑于 {0}", "0" => th::fmt_time(at)));
        }
        if !reactions.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                for (e, who) in reactions {
                    let on = who.contains(&my_id);
                    let names: Vec<String> = who.iter().map(|w| s.name_of(*w)).collect();
                    let g = ui.painter().layout_no_wrap(format!("{e} {}", who.len()), th::regular(th::SMALL), if on { th::ACCENT_TEXT() } else { th::TEXT_DIM() });
                    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 18.0, 26.0), Sense::click());
                    let p = ui.painter();
                    p.rect_filled(r, CornerRadius::same(13), if on { th::ACCENT_SOFT() } else if resp.hovered() { th::HOVER() } else { th::RAISED() });
                    if on {
                        p.rect_stroke(r, CornerRadius::same(13), Stroke::new(1.0, th::ACCENT()), egui::StrokeKind::Inside);
                    }
                    p.galley(r.center() - g.size() / 2.0, g, th::TEXT());
                    if resp.on_hover_text(names.join(tr("、"))).clicked() {
                        if let Some(mid) = id {
                            *act = Some(MsgAct::React(mid, e.clone()));
                        }
                    }
                }
            });
        }
        resps.swap_remove(0)
    }

    // ============================================================ 动作

    fn msg_act(&mut self, ctx: &egui::Context, s: &mut Session, w: &Where, act: MsgAct) {
        let me = s.user_id;
        let dm = matches!(w, Where::Dm(_));
        let tell = |s: &Session, to: &[u32], c: MsgCtl| {
            if let Some(e2e) = &s.e2e {
                e2e.lock().unwrap().send_msg_ctl(to, &c);
            }
        };
        match act {
            MsgAct::Copy(t) => ctx.copy_text(t),
            MsgAct::Link(u) => self.link_confirm = Some(u),
            MsgAct::Open(t) => self.image_view = Some(t),
            MsgAct::Card(id, r) => self.toggle_pop(super::shell::Pop::Card(id), r),
            MsgAct::Jump(m) => {
                self.jump_to_msg = Some((m, std::time::Instant::now()));
                ctx.request_repaint_after(Duration::from_millis(1600));
            }
            MsgAct::Reply(r) => {
                self.reply_to = Some((w.clone(), r));
                self.chat_focus = true;
            }
            MsgAct::Edit(mid, text) => {
                self.editing = Some((w.clone(), mid));
                self.reply_to = None;
                s.chat_input = text;
                self.chat_focus = true;
            }
            MsgAct::Recall(mid) => {
                // 撤回（第 93-10 项）：通知收到过的人，自己这边换成一行提示
                tell(s, &s.targets(w, (me, mid)), MsgCtl::Recall { id: mid, dm });
                recall_line(s.lines_at(w), (me, mid), tr("你撤回了一条消息"));
            }
            MsgAct::Vote(poll, choices) => {
                tell(s, &s.targets(w, poll), MsgCtl::Vote { from: poll.0, id: poll.1, choices: choices.clone(), dm });
                apply_vote(s.lines_at(w), poll, me, choices);
            }
            MsgAct::PollClose(mid) => {
                tell(s, &s.targets(w, (me, mid)), MsgCtl::PollClose { id: mid, dm });
                close_poll(s.lines_at(w), (me, mid));
            }
            MsgAct::React(mid, emoji) => {
                let to = s.targets(w, mid);
                let lines = s.lines_at(w);
                // 已经点过同一个表情就是取消
                let on = !lines.iter().any(|l| matches!(l, ChatLine::User { id: Some(i), reactions, .. }
                    if *i == mid && reactions.iter().any(|(e, w)| *e == emoji && w.contains(&me))));
                apply_reaction(lines, mid, &emoji, me, on);
                if let Some(e2e) = &s.e2e {
                    e2e.lock().unwrap().send_react(&to, &voc_proto::e2e::React { from: mid.0, id: mid.1, emoji, on, dm });
                }
            }
            MsgAct::File(key, act) => match act {
                FileAct::Accept => {
                    let name = s.name_of(key.0);
                    self.files.accept(key, &name);
                }
                FileAct::Reject => self.files.reject(key),
                FileAct::Cancel => self.files.cancel(key),
                FileAct::OpenFolder(p) => {
                    let mut arg = std::ffi::OsString::from("/select,");
                    arg.push(&p);
                    let _ = std::process::Command::new("explorer").arg(arg).spawn();
                }
            },
        }
    }

    /// 打开和某人的私聊
    pub(crate) fn open_dm(&mut self, s: &mut Session, peer: &str) {
        s.dm(peer);
        s.tab = Tab::Dm(peer.to_string());
        self.pop = None;
        self.show_settings = false;
        self.chat_focus = true;
        self.open_chat(self.egui_ctx.content_rect().width());
    }

    // ============================================================ 输入框

    fn input(&mut self, ui: &mut egui::Ui, s: &mut Session, cx: &Cx, w: &Where) {
        let me = s.user_id;
        ui.spacing_mut().item_spacing.y = 6.0;
        let people: Vec<String> = match w {
            Where::Dm(_) => Vec::new(),
            Where::Ch(c) => s.users.iter().filter(|u| u.id != me && u.channel_id == Some(*c)).map(|u| u.name.clone()).collect(),
            Where::All => s.users.iter().filter(|u| u.id != me).map(|u| u.name.clone()).collect(),
        };
        // ---- @ 提及：列出对得上的人
        if let Some(prefix) = crate::app::mention_prefix(&s.chat_input) {
            let prefix = prefix.to_lowercase();
            let names: Vec<&String> = people.iter().filter(|n| n.to_lowercase().starts_with(&prefix)).take(8).collect();
            if !names.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for n in names {
                        if chip_button(ui, &format!("@{n}")).clicked() {
                            let at = s.chat_input.rfind('@').unwrap_or(s.chat_input.len());
                            s.chat_input.truncate(at);
                            s.chat_input.push_str(&format!("@{n} "));
                            self.chat_focus = true;
                        }
                    }
                });
            }
        }
        // ---- 输入「/」：提示能用的命令（第 98-56 项）
        if s.chat_input.starts_with('/') && !s.chat_input.contains(' ') && self.editing.is_none() {
            let typed = s.chat_input.to_lowercase();
            ui.horizontal_wrapped(|ui| {
                for (c, desc) in chatx::COMMANDS {
                    if c.starts_with(&typed) && chip_button(ui, c).on_hover_text(tr(desc)).clicked() {
                        s.chat_input = format!("{c} ");
                        self.chat_focus = true;
                    }
                }
            });
        }
        // ---- 正在编辑 / 回复哪一条
        let mut cancel = false;
        let state = match (&self.editing, &self.reply_to) {
            (Some(_), _) => Some((Icon::Edit, tr("正在编辑消息，回车保存").to_string())),
            (None, Some((_, r))) => Some((Icon::Reply, tr!("回复 {0}：{1}", "0" => r.name, "1" => r.text))),
            _ => None,
        };
        if let Some((icon, t)) = state {
            ui.horizontal(|ui| {
                crate::icons::show(ui, icon, 16.0, th::ACCENT_TEXT());
                let g = th::truncated(ui.painter(), &t, th::regular(th::SMALL), th::TEXT_DIM(), ui.available_width() - 34.0);
                ui.add(egui::Label::new(g).selectable(false));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    cancel = th::mini_icon_button(ui, Icon::Close, tr("取消（Esc）")).clicked();
                });
            });
            cancel |= ui.input(|i| i.key_pressed(egui::Key::Escape));
        }
        if cancel {
            if self.editing.take().is_some() {
                s.chat_input.clear();
            }
            self.reply_to = None;
        }
        // ---- 输入框一条
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        let edit_id = edit_id();
        let focused = ui.memory(|m| m.has_focus(edit_id));
        ui.painter().rect_filled(bar, th::r_btn(), th::RAISED());
        if focused {
            ui.painter().rect_stroke(bar, th::r_btn(), Stroke::new(2.0, th::ACCENT()), egui::StrokeKind::Inside);
        }
        let mut c = ui.new_child(UiBuilder::new().max_rect(bar.shrink2(vec2(5.0, 0.0))).id_salt("chat_bar").layout(Layout::right_to_left(Align::Center)));
        c.spacing_mut().item_spacing.x = 0.0;
        if th::icon_button_sized(&mut c, Icon::Poll, tr("发起投票"), th::Tone::Normal, 34.0, 18.0).clicked() && self.poll_draft.is_none() {
            self.poll_draft = Some(chatx::PollDraft::default());
        }
        if *w != Where::All {
            let tip = if matches!(w, Where::Ch(_)) {
                tr("发送图片（只发给同频道的人，最大 20 MB，端到端加密）\n也可以 Ctrl+V 粘贴截图，或把图片拖进窗口")
            } else {
                tr("发送图片（只发给他，最大 20 MB，端到端加密）\n也可以 Ctrl+V 粘贴截图，或把图片拖进窗口")
            };
            if th::icon_button_sized(&mut c, Icon::Image, tip, th::Tone::Normal, 34.0, 18.0).clicked() {
                self.pick_image();
            }
        }
        if let Where::Dm(p) = w {
            let tip = tr("发送文件（最大 500 MB，一次一个）\n只走你们之间的 P2P 直连，不经过服务器；对方点「接收」选好保存位置才开始传\n也可以把文件拖进这个私聊，或在资源管理器里复制文件后在这里按 Ctrl+V");
            if th::icon_button_sized(&mut c, Icon::Attach, tip, th::Tone::Normal, 34.0, 18.0).clicked() {
                match s.id_by_name(p) {
                    Some(id) => self.file_req = Some((id, p.clone(), None)),
                    None => s.dm(p).lines.push(ChatLine::System(tr("对方不在线，不能发文件").into())),
                }
            }
        }
        let hint = match w {
            Where::Ch(c) => {
                let n = s.channels.iter().find(|x| x.id == *c).map(|x| x.name.clone()).unwrap_or_default();
                match people.len() {
                    0 => tr!("{0} 里现在只有你", "0" => n),
                    k => tr!("发给 {0} 的 {1} 人", "0" => n, "1" => k),
                }
            }
            Where::All => tr!("发给服务器上的 {0} 人", "0" => people.len()),
            Where::Dm(p) => tr!("发给 {0}", "0" => p),
        };
        let k = self.cfg.chat_font_pct.clamp(80, 160) as f32 / 100.0;
        let w_edit = c.available_width() - 8.0;
        let r = c
            .allocate_ui_with_layout(vec2(w_edit, bar.height()), Layout::left_to_right(Align::Center), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut s.chat_input).align(egui::Align2::LEFT_CENTER)
                        .id(edit_id)
                        .font(th::regular(th::BODY * k))
                        .hint_text(hint)
                        .frame(egui::Frame::NONE)
                        .desired_width(w_edit - 10.0)
                        .margin(Margin::symmetric(8, 6)),
                )
            })
            .inner;
        if std::mem::take(&mut self.chat_focus) {
            r.request_focus();
        }
        // ↑：输入框空着时编辑自己上一条消息（第 98-43 项）
        if r.has_focus() && s.chat_input.is_empty() && self.editing.is_none() && ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
            let last = s.lines_ref(w).iter().rev().find_map(|l| match l {
                ChatLine::User { mine: true, id: Some((_, mid)), text, ext, .. } if ext.editable() => Some((*mid, text.clone())),
                _ => None,
            });
            if let Some((mid, text)) = last {
                self.editing = Some((w.clone(), mid));
                s.chat_input = text;
            }
        }
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.submit(s, cx, w, &people);
            r.request_focus();
        }
    }

    /// 回车：发送 / 保存编辑 / 执行小命令
    fn submit(&mut self, s: &mut Session, cx: &Cx, w: &Where, people: &[String]) {
        let me = s.user_id;
        let text = std::mem::take(&mut s.chat_input);
        let text = text.trim().chars().take(voc_proto::MAX_CHAT_LEN).collect::<String>();
        if let Some((_, mid)) = self.editing.take() {
            // 保存编辑：通知收到过的人，自己这边也改、标「已编辑」
            if !text.is_empty() {
                let to = s.targets(w, (me, mid));
                if let Some(e2e) = &s.e2e {
                    e2e.lock().unwrap().send_msg_ctl(&to, &MsgCtl::Edit { id: mid, text: text.clone(), dm: matches!(w, Where::Dm(_)) });
                }
                apply_edit(s.lines_at(w), (me, mid), &text, voc_proto::now_millis());
            }
        } else if text.starts_with('/') {
            // 小命令（第 98-56 项）：结果当一条特殊消息发；写错了只在自己这边提示，输入框保留
            let mut who: Vec<String> = match w {
                Where::Dm(p) => vec![p.clone()],
                Where::Ch(_) => people.to_vec(),
                Where::All => cx.ch.map(|c| s.users.iter().filter(|u| u.id != me && u.channel_id == Some(c)).map(|u| u.name.clone()).collect()).unwrap_or_default(),
            };
            who.insert(0, cx.my_name.clone());
            match chatx::run_command(&text, &cx.my_name, &who) {
                Ok((special, fallback)) => {
                    chatx::send_line(s, w, fallback, None, Some(special));
                }
                Err(msg) => {
                    s.lines_at(w).push(ChatLine::System(msg));
                    s.chat_input = text;
                }
            }
        } else if !text.is_empty() {
            let reply = self.reply_to.take().map(|(_, r)| r);
            if !chatx::send_line(s, w, text.clone(), reply, None) {
                s.chat_input = text;
            }
        }
    }

    fn pick_image(&mut self) {
        let (tx, ctx) = (self.image_jobs.0.clone(), self.egui_ctx.clone());
        crate::app::queue_image(&tx, &ctx, || {
            let path = rfd::FileDialog::new()
                .set_title(tr("选择要发送的图片"))
                .add_filter(tr("图片"), &["png", "jpg", "jpeg", "gif", "webp", "bmp"])
                .pick_file()
                .ok_or(tr("没有选择图片"))?;
            crate::images::prepare_file(&path)
        });
    }

    /// Ctrl+V 粘贴截图 / 文件、把图片或文件拖进窗口（聊天收起来时也行，会自动打开）
    pub(crate) fn drops(&mut self, ui: &egui::Ui, s: &mut Session) {
        let (paste, mut dropped) = ui.input(|i| {
            let paste = i.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::V, pressed: true, modifiers, .. } if modifiers.command));
            let dropped: Vec<std::path::PathBuf> = i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect();
            (paste, dropped)
        });
        if !paste && dropped.is_empty() {
            return;
        }
        // 正在别的输入框里粘贴（搜索、改名）：不当成发图
        if dropped.is_empty() && ui.memory(|m| m.focused()).is_some_and(|id| id != edit_id()) {
            return;
        }
        let (tx, ctx) = (self.image_jobs.0.clone(), self.egui_ctx.clone());
        let mut sent = false;
        // 第 93-12 项：在资源管理器里复制的文件，Ctrl+V 和拖进来一样处理（私聊里的非图片当文件发，图片当图片发）
        let files: Vec<std::path::PathBuf> = if paste { arboard::Clipboard::new().and_then(|mut c| c.get().file_list()).unwrap_or_default() } else { Vec::new() };
        if !files.is_empty() {
            dropped.extend(files);
        } else if paste {
            if let Ok(img) = arboard::Clipboard::new().and_then(|mut c| c.get_image()) {
                let (w, h, rgba) = (img.width as u32, img.height as u32, img.bytes.into_owned());
                crate::app::queue_image(&tx, &ctx, move || crate::images::prepare_rgba(w, h, rgba));
                sent = true;
            }
        }
        // 私聊里拖进来的不是图片：当文件发（第 92 项；一次只发一个）
        let peer = match s.place() {
            Some(Where::Dm(p)) => Some(p),
            _ => None,
        };
        let mut n = 0;
        for path in dropped {
            let is_image = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).is_some_and(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"));
            match (&peer, is_image) {
                (Some(p), false) => {
                    n += 1;
                    if n == 1 {
                        match s.id_by_name(p) {
                            Some(id) => self.file_req = Some((id, p.clone(), Some(path))),
                            None => s.dm(p).lines.push(ChatLine::System(tr("对方不在线，不能发文件").into())),
                        }
                    }
                }
                _ => crate::app::queue_image(&tx, &ctx, move || crate::images::prepare_file(&path)),
            }
            sent = true;
        }
        if let (true, Some(p)) = (n > 1, &peer) {
            s.dm(p).lines.push(ChatLine::System(tr!("一次只能发一个文件，只发了第一个（拖进 / 粘贴了 {file_drops} 个）", "file_drops" => n)));
        }
        if sent {
            // 图片只能发给本频道或私聊：在「大家」「私聊列表」里就换到本频道
            if !matches!(s.tab, Tab::Dm(_)) {
                s.tab = Tab::Ch;
            }
            self.open_chat(self.egui_ctx.content_rect().width());
        }
    }

    /// 已读回执（第 93-15 项）：VOC 在前台、正显示着某段聊天时，告诉那里每个发消息的人「读到第几条了」（每秒最多查一次）
    pub(super) fn send_read_receipts(&mut self, ctx: &egui::Context) {
        if !self.cfg.read_receipts || self.read_check.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.read_check = std::time::Instant::now();
        let focused = ctx.input(|i| i.focused && !i.viewport().minimized.unwrap_or(false));
        // 测试（VOC_TEST_CHAT=2）：离屏的测试窗口没有焦点，当作一直开着「大家」
        let test_force = self.test_mode && std::env::var("VOC_TEST_CHAT").as_deref() == Ok("2");
        if !test_force && (!focused || self.mini || self.fullscreen.is_some()) {
            return;
        }
        let Screen::Main(s) = &mut self.screen else { return };
        let Some(w) = (if test_force { Some(Where::All) } else { s.viewing.clone() }) else { return };
        let (dm, ch) = match &w {
            Where::All => (false, Some(voc_proto::e2e::READ_ALL)),
            Where::Ch(c) => (false, Some(*c)),
            Where::Dm(_) => (true, None),
        };
        let mut upto: HashMap<u32, u64> = HashMap::new();
        for l in s.lines_ref(&w) {
            if let ChatLine::User { mine: false, id: Some((from, mid)), .. } = l {
                let e = upto.entry(*from).or_default();
                *e = (*e).max(*mid);
            }
        }
        let Some(e2e) = &s.e2e else { return };
        for (from, mid) in upto {
            let sent = self.read_sent.entry((from, w.clone())).or_default();
            if mid > *sent {
                *sent = mid;
                e2e.lock().unwrap().send_msg_ctl(&[from], &MsgCtl::Read { upto: mid, dm, ch });
            }
        }
    }
}

/// 正文怎么显示
#[derive(Clone, Copy)]
struct Look {
    #[allow(dead_code)]
    at_me: bool,
    hit: bool,
    cur: bool,
    k: f32,
}

/// 居中的一行提示：谁进来了、系统消息
fn note_line(ui: &mut egui::Ui, text: &str, k: f32) {
    ui.add_space(9.0);
    ui.vertical_centered(|ui| {
        ui.set_max_width((ui.available_width() - 28.0).max(60.0));
        ui.add(egui::Label::new(RichText::new(text).size(th::SMALL * k).color(th::TEXT_FAINT())).wrap().halign(Align::Center));
    });
}

fn image_body(ui: &mut egui::Ui, img: &ImageLine, act: &mut Option<MsgAct>) {
    if let Some(tex) = &img.tex {
        let max = vec2(ui.available_width().min(360.0), 260.0);
        let r = ui.add(egui::Image::new(tex).max_size(max).corner_radius(th::r_ctl()).sense(Sense::click())).on_hover_text(tr("点击查看大图"));
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *act = Some(MsgAct::Open(tex.clone()));
        }
    }
    let status = if let Some(e) = &img.error {
        Some((e.to_string(), th::RED()))
    } else if let Some((got, total)) = img.receiving {
        Some((tr!("接收中 {0}%", "0" => got * 100 / total.max(1)), th::TEXT_DIM()))
    } else if let Some((p, total)) = &img.sending {
        let sent = p.load(Ordering::Relaxed);
        (sent < *total).then(|| (tr!("发送中 {0}%", "0" => sent * 100 / (*total).max(1)), th::TEXT_DIM()))
    } else {
        None
    };
    if let Some((t, c)) = status {
        ui.label(RichText::new(t).size(th::SMALL).color(c));
    }
}

/// 小的圆角字块（提及谁、能用的命令）
fn chip_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), th::regular(th::SMALL), th::TEXT());
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 18.0, 28.0), Sense::click());
    ui.painter().rect_filled(r, CornerRadius::same(14), if resp.hovered() { th::HOVER() } else { th::RAISED() });
    ui.painter().galley(r.center() - g.size() / 2.0, g, th::TEXT());
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

enum BarHit {
    React(&'static str),
    Reply,
}

/// 消息右上角浮着的一条：3 个表情、回复、更多
fn msg_bar(ui: &mut egui::Ui, row: Rect, area: Rect, mid: (u32, u64), more_menu: impl FnOnce(&mut egui::Ui, &egui::Response)) -> (Rect, Option<BarHit>) {
    const QUICK: [&str; 3] = [voc_proto::e2e::REACTIONS[0], voc_proto::e2e::REACTIONS[1], voc_proto::e2e::REACTIONS[2]];
    let w = 5.0 * 30.0 + 6.0;
    let y = (row.top() - 16.0).max(area.top() + 2.0);
    let b = Rect::from_min_size(pos2(row.right() - w - 6.0, y), vec2(w, 32.0));
    let p = ui.painter();
    p.rect_filled(b, th::r_ctl(), th::PANEL());
    p.rect_stroke(b, th::r_ctl(), Stroke::new(1.0, th::BORDER()), egui::StrokeKind::Inside);
    let cell = |i: usize| Rect::from_min_size(pos2(b.left() + 3.0 + i as f32 * 30.0, b.top() + 2.0), vec2(30.0, 28.0));
    let mut hit = None;
    for (i, e) in QUICK.iter().enumerate() {
        let c = cell(i);
        let r = ui.interact(c, egui::Id::unique(("msg_react", mid, i)), Sense::click());
        if r.hovered() {
            ui.painter().rect_filled(c, th::r_ctl(), th::HOVER());
        }
        ui.painter().text(c.center(), Align2::CENTER_CENTER, *e, th::regular(th::H3), th::TEXT());
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            hit = Some(BarHit::React(e));
        }
    }
    let icon = |ui: &mut egui::Ui, i: usize, icon: Icon, tip: &str| {
        let c = cell(i);
        let r = ui.interact(c, egui::Id::unique(("msg_btn", mid, i)), Sense::click());
        if r.hovered() {
            ui.painter().rect_filled(c, th::r_ctl(), th::HOVER());
        }
        crate::icons::paint(ui.painter(), Rect::from_center_size(c.center(), Vec2::splat(17.0)), icon, th::TEXT_DIM());
        r.on_hover_text(tip)
    };
    if icon(ui, 3, Icon::Reply, tr("回复")).clicked() {
        hit = Some(BarHit::Reply);
    }
    let more = icon(ui, 4, Icon::More, tr("更多"));
    more_menu(ui, &more);
    (b, hit)
}

/// 一段正文：整段一起排版（带链接、表情的行也一样高），能选中复制。返回点了哪个链接
fn para(ui: &mut egui::Ui, text: &str, look: Look) -> (egui::Response, Option<String>) {
    let segs = crate::app::split_links(text);
    let size = th::BODY * look.k;
    let mut job = egui::text::LayoutJob::default();
    for (link, t) in &segs {
        let mut f = egui::TextFormat::simple(th::regular(size), if *link { th::ACCENT_TEXT() } else { th::TEXT() });
        f.line_height = Some((size * 1.5).round());
        f.valign = Align::Center;
        if *link {
            f.underline = Stroke::new(1.0, th::ACCENT_TEXT());
        }
        // 搜到的高亮，当前这条更显眼
        if look.hit {
            f.background = if look.cur { th::ACCENT_SOFT() } else { th::YELLOW_SOFT() };
        }
        job.append(t, 0.0, f);
    }
    let (pos, galley, resp) = egui::Label::new(job).wrap().sense(Sense::click()).layout_in_ui(ui);
    // 鼠标下面是哪个链接：先看落在哪一行的字上，再按第几个字找是哪一段
    let over = segs.iter().any(|(l, _)| *l).then_some(()).and(resp.hover_pos()).and_then(|m| {
        let at = m - pos;
        galley.rows.iter().find(|r| r.rect().contains(at.to_pos2()))?;
        let mut i = usize::from(galley.cursor_from_pos(at).index);
        segs.iter().find_map(|(l, t)| {
            let n = t.chars().count();
            if i < n {
                return Some((*l, *t));
            }
            i -= n;
            None
        })
    });
    let url = over.filter(|(l, _)| *l).map(|(_, t)| t.to_string());
    if ui.is_rect_visible(resp.rect) {
        egui::text_selection::LabelSelectionState::label_text_selection(ui, &resp, pos, galley, th::TEXT(), Stroke::NONE);
    }
    match url {
        Some(u) => {
            let r = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tr!("{t}\n点击后会先问你要不要用浏览器打开", "t" => u));
            let hit = r.clicked().then_some(u);
            (r, hit)
        }
        None => (resp, None),
    }
}

/// 聊天输入框
fn edit_id() -> egui::Id {
    egui::Id::unique("chat_edit")
}

/// 私聊里的文件卡片（第 92 项）：文件名、大小、状态 / 进度、按钮
fn file_card(ui: &mut egui::Ui, f: &crate::app::FileLine) -> Option<crate::app::FileAct> {
    use crate::app::FileAct;
    use crate::filexfer::{fmt_secs, fmt_size, Stage};
    let mut act = None;
    let sh = &f.shared;
    let stage = sh.stage();
    egui::Frame::new()
        .fill(th::RAISED())
        .corner_radius(th::r_card())
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(380.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                crate::icons::show(ui, Icon::File, 24.0, th::TEXT_DIM());
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(RichText::new(&f.name).b()).truncate());
                    ui.label(RichText::new(fmt_size(f.size)).size(th::SMALL).color(th::TEXT_DIM()));
                });
            });
            ui.add_space(4.0);
            let small = |t: String, c: Color32| RichText::new(t).size(th::SMALL).color(c);
            let now = std::time::Instant::now();
            match &stage {
                Stage::Hashing => {
                    ui.label(small(tr("正在算校验值…").into(), th::TEXT_DIM()));
                }
                Stage::Offered(d) => {
                    ui.label(small(tr!("等对方接收（还剩 {0}）", "0" => fmt_secs(d.saturating_duration_since(now).as_secs())), th::TEXT_DIM()));
                }
                Stage::Incoming(d) => {
                    ui.label(small(
                        tr!("{0} 想发给你。点「接收…」选好保存位置才开始传（还剩 {1}）", "0" => f.from, "1" => fmt_secs(d.saturating_duration_since(now).as_secs())),
                        th::TEXT_DIM(),
                    ));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if th::primary_button(ui, tr("接收…"), 84.0, true).on_hover_text(tr("选择保存位置后开始传（只走你们之间的直连）")).clicked() {
                            act = Some(FileAct::Accept);
                        }
                        if ui.add(egui::Button::new(tr("拒绝")).fill(th::PANEL()).corner_radius(th::r_btn()).min_size(Vec2::new(64.0, 38.0))).clicked() {
                            act = Some(FileAct::Reject);
                        }
                    });
                }
                Stage::Choosing(_) => {
                    ui.label(small(tr("请在弹出的窗口里选保存位置…").into(), th::TEXT_DIM()));
                }
                Stage::Running | Stage::Verifying => {
                    let done = sh.done.load(Ordering::Relaxed).min(f.size);
                    let frac = done as f32 / f.size.max(1) as f32;
                    ui.add(egui::ProgressBar::new(frac).desired_width(ui.available_width().min(340.0)).desired_height(6.0).fill(th::ACCENT_TEXT()));
                    let rate = sh.rate.load(Ordering::Relaxed);
                    let line = if stage == Stage::Verifying {
                        if f.mine { tr("发完了，等对方核对文件…").to_string() } else { tr("收完了，正在核对文件…").to_string() }
                    } else if let Some(p) = sh.paused_for() {
                        tr!("直连断了，等它恢复（还等 {0}）", "0" => fmt_secs(crate::filexfer::PAUSE_MAX.saturating_sub(p).as_secs()))
                    } else if rate > 0 {
                        let left = (f.size - done) / rate.max(1);
                        tr!("{0} / {1} · {2}/s · 还要 {3}", "0" => fmt_size(done), "1" => fmt_size(f.size), "2" => fmt_size(rate), "3" => fmt_secs(left))
                    } else {
                        tr!("{0} / {1} · 正在建立传输…", "0" => fmt_size(done), "1" => fmt_size(f.size))
                    };
                    ui.label(small(line, if sh.paused_for().is_some() { th::YELLOW() } else { th::TEXT_DIM() }));
                }
                Stage::Done(path) => {
                    let avg = sh.avg_rate();
                    let speed = if avg > 0 { tr!("（平均 {0}/s）", "0" => fmt_size(avg)) } else { String::new() };
                    if f.mine {
                        crate::icons::label(ui, Icon::CheckCircle, tr!("对方已收到并核对无误{speed}", "speed" => speed), th::SMALL, th::GREEN());
                    } else if let Some(p) = path {
                        crate::icons::label(ui, Icon::CheckCircle, tr!("已保存{speed}", "speed" => speed), th::SMALL, th::GREEN());
                        ui.add(egui::Label::new(small(p.display().to_string(), th::TEXT_FAINT())).truncate());
                        if th::link_button(ui, tr("打开所在文件夹")).clicked() {
                            act = Some(FileAct::OpenFolder(p.clone()));
                        }
                    }
                }
                Stage::Failed(why) => {
                    th::warn_text(ui, why, th::RED());
                }
            }
            let cancellable = matches!(stage, Stage::Hashing | Stage::Offered(_) | Stage::Running | Stage::Verifying) && !(stage == Stage::Verifying && !f.mine);
            if cancellable && th::link_button(ui, tr("取消")).clicked() {
                act = Some(FileAct::Cancel);
            }
        });
    act
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let user = |id: u32, name: &str, ch: Option<u32>| UserInfo { id, name: name.into(), channel_id: ch, ..Default::default() };
        let mut s = Session::empty("test".into());
        s.user_id = 1;
        s.users = vec![user(1, "小明", Some(2)), user(2, "阿豪", Some(2)), user(3, "Mia", None)];
        s.channels = vec![ChannelInfo { id: 2, name: "开黑一号".into(), ..Default::default() }, ChannelInfo { id: 3, name: "大厅".into(), ..Default::default() }];
        s
    }
    fn msg(from: &str, id: (u32, u64)) -> ChatLine {
        ChatLine::User { from: from.into(), text: "在吗".into(), ts: 1, mine: id.0 == 1, id: Some(id), reactions: Vec::new(), ext: MsgExt::default() }
    }

    /// 本频道和大家分开记未读；开着哪个清哪个；没进频道时「本频道」就是「大家」
    #[test]
    fn channel_and_everyone_are_separate() {
        let mut s = session();
        s.look_at(true);
        s.push_in(Where::Ch(2), msg("阿豪", (2, 1)));
        assert_eq!(s.unread_total(), 0, "正在看本频道");
        s.push_in(Where::All, msg("Mia", (3, 1)));
        s.push_in(Where::Dm("Mia".into()), msg("Mia", (3, 2)));
        assert_eq!((s.unread_of(&Where::All), s.unread_dms(), s.unread_total()), (1, 1, 2));
        assert!(matches!(s.last_unread(), Some((_, _, Tab::Dm(p))) if p == "Mia"));
        s.tab = Tab::All;
        s.look_at(true);
        assert_eq!(s.unread_total(), 1);
        s.look_at(false);
        s.push_in(Where::All, msg("Mia", (3, 3)));
        assert_eq!(s.unread_of(&Where::All), 1, "聊天收起来时算未读");
        s.users[0].channel_id = None;
        s.tab = Tab::Ch;
        assert_eq!(s.place(), Some(Where::All));
    }

    /// 撤回本频道的消息：通知当时收到的人，不告诉别的频道的人
    #[test]
    fn channel_edits_stay_in_the_channel() {
        let mut s = session();
        let mut m = msg("小明", (1, 7));
        if let ChatLine::User { ext, .. } = &mut m {
            ext.readers = vec![2];
        }
        s.lines_at(&Where::Ch(2)).push(m);
        assert_eq!(s.targets(&Where::Ch(2), (1, 7)), [2]);
        s.users[1].channel_id = Some(3); // 他后来换了频道
        assert_eq!(s.targets(&Where::Ch(2), (1, 7)), [2]);
        assert_eq!(s.targets(&Where::All, (1, 7)), [2, 3]);
        assert!(s.lines_with((1, 7), None).is_some_and(|l| l.len() == 1));
        assert!(s.lines_with((1, 8), None).is_none());
    }

    /// 连着进来的人合成一行；服务器广播里和本频道有关的放本频道
    #[test]
    fn joins_are_merged() {
        let mut s = session();
        s.on_members(&[], &[2]);
        s.users[2].channel_id = Some(2);
        s.on_members(&[2], &[2, 3]);
        assert_eq!(s.rooms[&2].len(), 1);
        assert!(matches!(&s.rooms[&2][0], ChatLine::Moves { who, .. } if who == &["阿豪", "Mia"]));
        s.on_system("Mia 进入了语音频道「开黑一号」");
        assert_eq!((s.rooms[&2].len(), s.chat.len()), (1, 0), "不重复写");
        s.on_system("老王 进入了语音频道「大厅」");
        s.on_system("老王 加入了服务器");
        s.on_system("七七 加入了服务器");
        assert_eq!(s.chat.len(), 2);
        s.on_system("阿豪 开始了屏幕共享");
        assert_eq!(s.rooms[&2].len(), 2);
    }

    /// 换一页聊天，没发出去的字各留各的
    #[test]
    fn drafts_do_not_follow_to_another_tab() {
        let mut s = session();
        s.sync_draft();
        s.chat_input = "只给频道看的".into();
        s.tab = Tab::All;
        assert!(s.sync_draft());
        assert!(s.chat_input.is_empty());
        s.tab = Tab::Ch;
        s.sync_draft();
        assert_eq!(s.chat_input, "只给频道看的");
    }
}
