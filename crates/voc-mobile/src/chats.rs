//! 手机版的聊天记录：大家、每个频道、私聊分开放（第 110-C-16 条，和电脑版 app/talk.rs 同一套规则）。
//! 只在内存里，退出登录就没了。

use serde::Serialize;
use std::collections::HashMap;
use voc_core::sysmsg;
use voc_i18n::{tr, tr_dyn};
use voc_proto::UserInfo;

/// 每段聊天最多留多少条（和电脑版一样）
const MAX_LINES: usize = 1000;

/// 哪条消息：(发送者, 编号)。
/// 过界面（JSON）时编号当成**有符号**的 64 位数传，位不变：图片的编号是随机的 64 位数，一半大于 2^63，
/// Dart 会把那种数读成小数，整个聊天页都画不出来（0.7.2 就是这样，第 112 项）
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key(pub u32, pub u64);

impl Serialize for Key {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        (self.0, self.1 as i64).serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Key {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let (from, id) = <(u32, i64)>::deserialize(d)?;
        Ok(Key(from, id as u64))
    }
}

/// 一段聊天在哪
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    /// 大家：服务器上所有人都看得到
    All,
    /// 只有这个语音频道里的人看得到
    Ch(u32),
    /// 和某人的私聊（对方的编号）
    Dm(u32),
}

impl Place {
    pub fn is_dm(self) -> bool {
        matches!(self, Place::Dm(_))
    }
}

/// 系统提示是怎么来的：知道真名后、几条合成一行时重新拼
#[derive(Clone, Debug)]
pub(crate) enum Sys {
    /// 服务器发来的原文（中文）
    Raw(String),
    /// 「小鱼、Mia 进来了」
    Moves { who: Vec<String>, tail: &'static str },
}

/// 聊天的一行
#[derive(Serialize, Clone, Debug, Default)]
pub struct Line {
    /// user / system / image
    pub kind: &'static str,
    pub from: String,
    pub from_id: u32,
    pub text: String,
    pub ts: u64,
    pub mine: bool,
    /// 回复 / 编辑 / 撤回 / 回应 / 投票 / 图片用（第 104 项起界面也要）
    pub key: Option<Key>,
    pub edited: bool,
    /// 回复的是哪条（第 104 项，手机聊天补齐）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<voc_proto::e2e::ReplyRef>,
    /// 表情回应：(表情, 谁)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<(String, Vec<u32>)>,
    /// 投票
    #[serde(skip_serializing_if = "Option::is_none")]
    pub poll: Option<PollView>,
    /// 图片：接收 / 发送进度和结果（图片本身用 image 命令按 key 取）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageView>,
    /// 我发的：当时发给了谁（编辑、撤回时后来离开频道的人也要通知到）
    #[serde(skip)]
    pub readers: Vec<u32>,
    #[serde(skip)]
    pub(crate) sys: Option<Sys>,
}

/// 一个投票：每个人投了哪几项（后投的覆盖先投的）
#[derive(Serialize, Clone, Debug)]
pub struct PollView {
    pub question: String,
    pub options: Vec<String>,
    pub multi: bool,
    pub votes: std::collections::BTreeMap<u32, Vec<u8>>,
    pub closed: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct ImageView {
    /// receiving / sending / ready / failed
    pub state: &'static str,
    pub got: u32,
    pub total: u32,
    pub width: u32,
    pub height: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Line {
    pub fn system(text: impl Into<String>) -> Self {
        Line { kind: "system", text: text.into(), ts: voc_proto::now_millis(), ..Default::default() }
    }
}

/// 收到 / 发出的消息：投票变成投票卡片，小命令的结果按看的人自己的语言显示（第 104 项，和电脑版一样）
#[allow(clippy::too_many_arguments)]
pub fn user_line(from: String, from_id: u32, text: String, ts: u64, mine: bool, key: Option<Key>, reply: Option<voc_proto::e2e::ReplyRef>, special: Option<voc_proto::e2e::Special>) -> Line {
    let mut l = Line { kind: "user", from, from_id, text, ts, mine, key, reply, ..Default::default() };
    match special.and_then(|s| s.sanitized()) {
        Some(voc_proto::e2e::Special::Poll { question, options, multi }) => {
            l.text = question.clone();
            l.poll = Some(PollView { question, options, multi, votes: Default::default(), closed: false });
        }
        Some(voc_proto::e2e::Special::Cmd { cmd, spec, result }) => {
            l.text = voc_core::chatcmd::cmd_text(&l.from, &(cmd, spec, result));
        }
        None => {}
    }
    l
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Dm {
    pub peer: u32,
    pub name: String,
    pub lines: Vec<Line>,
    pub unread: u32,
    /// 对方的授权码编号：重新登录、服务器重启后编号会变，按它找回同一个人
    #[serde(skip)]
    tag: String,
}

/// 一个服务器上的全部聊天
#[derive(Default)]
pub struct Chats {
    pub all: Vec<Line>,
    pub rooms: HashMap<u32, Vec<Line>>,
    pub dms: Vec<Dm>,
    pub unread_all: u32,
    unread_rooms: HashMap<u32, u32>,
}

fn add(lines: &mut Vec<Line>, l: Line) {
    lines.push(l);
    if lines.len() > MAX_LINES {
        lines.drain(..lines.len() - MAX_LINES);
    }
}

impl Chats {
    pub fn room(&self, ch: Option<u32>) -> &[Line] {
        ch.and_then(|c| self.rooms.get(&c)).map(Vec::as_slice).unwrap_or_default()
    }

    pub fn unread_room(&self, ch: Option<u32>) -> u32 {
        ch.and_then(|c| self.unread_rooms.get(&c)).copied().unwrap_or(0)
    }

    /// 那段聊天。还没有的私聊返回 None
    pub fn lines_mut(&mut self, w: Place) -> Option<&mut Vec<Line>> {
        match w {
            Place::All => Some(&mut self.all),
            Place::Ch(c) => Some(self.rooms.entry(c).or_default()),
            Place::Dm(p) => self.dms.iter_mut().find(|t| t.peer == p).map(|t| &mut t.lines),
        }
    }

    pub fn lines(&self, w: Place) -> &[Line] {
        match w {
            Place::All => &self.all,
            Place::Ch(c) => self.room(Some(c)),
            Place::Dm(p) => self.dms.iter().find(|t| t.peer == p).map(|t| t.lines.as_slice()).unwrap_or_default(),
        }
    }

    /// 和某人的私聊，没有就开一个
    pub fn dm(&mut self, who: &UserInfo) -> &mut Dm {
        let i = match self.dms.iter().position(|t| t.peer == who.id) {
            Some(i) => i,
            None => {
                self.dms.push(Dm { peer: who.id, ..Default::default() });
                self.dms.len() - 1
            }
        };
        let t = &mut self.dms[i];
        t.name = who.name.clone();
        t.tag = who.tag.clone();
        t
    }

    /// 我自己发的、系统提示：不算未读。私聊要先用 [`Self::dm`] 开好
    pub fn push(&mut self, w: Place, l: Line) {
        if let Some(lines) = self.lines_mut(w) {
            add(lines, l);
        }
    }

    /// 别人发来的：记未读（界面上看到了就发 read_chat / read_dm 清掉）
    pub fn push_in(&mut self, w: Place, l: Line) {
        match w {
            Place::All => self.unread_all += 1,
            Place::Ch(c) => *self.unread_rooms.entry(c).or_default() += 1,
            Place::Dm(p) => {
                if let Some(t) = self.dms.iter_mut().find(|t| t.peer == p) {
                    t.unread += 1;
                }
            }
        }
        self.push(w, l);
    }

    /// 看过了
    pub fn read(&mut self, w: Place) {
        match w {
            Place::All => self.unread_all = 0,
            Place::Ch(c) => {
                self.unread_rooms.remove(&c);
            }
            Place::Dm(p) => {
                if let Some(t) = self.dms.iter_mut().find(|t| t.peer == p) {
                    t.unread = 0;
                }
            }
        }
    }

    /// 服务器广播的提示：和本频道有关的放「本频道」，其他放「大家」
    pub fn on_system(&mut self, raw: &str, my: Option<(u32, &str)>, in_mine: impl Fn(&str) -> bool) {
        let line = || Line { sys: Some(Sys::Raw(raw.to_string())), ..Line::system(tr_dyn(raw)) };
        match (sysmsg::place(raw, my.map(|m| m.1), in_mine), my) {
            (sysmsg::Put::Skip, _) => {}
            (sysmsg::Put::Moves { who, tail }, _) => self.moved(Place::All, who, tail),
            (sysmsg::Put::Here, Some((c, _))) => self.push(Place::Ch(c), line()),
            _ => self.push(Place::All, line()),
        }
    }

    /// 有人进来 / 走了：连着的几条合成一行（第 110-C-17 条）
    pub fn moved(&mut self, w: Place, name: String, tail: &'static str) {
        let Some(lines) = self.lines_mut(w) else { return };
        if let Some(l) = lines.last_mut() {
            if let Some(Sys::Moves { who, tail: t }) = &mut l.sys {
                if *t == tail {
                    if !who.contains(&name) {
                        who.push(name);
                    }
                    l.text = sysmsg::moves_text(who, tail);
                    l.ts = voc_proto::now_millis();
                    return;
                }
            }
        }
        let who = vec![name];
        add(lines, Line { sys: Some(Sys::Moves { who: who.clone(), tail }), ..Line::system(sysmsg::moves_text(&who, tail)) });
    }

    /// 服务器给的占位名（成员-xxxx）：知道真名后把提示里的也换掉
    pub fn real_names(&mut self, real: impl Fn(&str) -> String) {
        for l in self.all.iter_mut().chain(self.rooms.values_mut().flatten()) {
            match &mut l.sys {
                Some(Sys::Raw(raw)) if raw.contains(sysmsg::PLACEHOLDER) => {
                    *raw = real(raw);
                    l.text = tr_dyn(raw);
                }
                Some(Sys::Moves { who, tail }) if who.iter().any(|n| n.contains(sysmsg::PLACEHOLDER)) => {
                    who.iter_mut().for_each(|n| *n = real(n));
                    l.text = sysmsg::moves_text(who, tail);
                }
                _ => {}
            }
        }
    }

    /// 重新登录后编号都变了：私聊按授权码编号找回同一个人，免得接到别人的聊天上
    pub fn follow_people(&mut self, users: &[UserInfo]) {
        for i in 0..self.dms.len() {
            let t = &self.dms[i];
            if t.tag.is_empty() {
                continue; // 旧服务器没有授权码编号：还按编号
            }
            let now = match users.iter().find(|u| u.tag == t.tag) {
                Some(u) => u.id,
                // 他不在线，而他原来的编号给了别人：换成一个谁都不会用的
                None if users.iter().any(|u| u.id == t.peer) => u32::MAX - i as u32,
                None => continue,
            };
            self.dms[i].peer = now;
        }
    }

    /// 这条消息在哪段聊天里。dm = 只在和他的私聊里找；没有 = 在「大家」和各频道里找
    pub fn place_of(&self, key: Key, dm: Option<u32>) -> Option<Place> {
        let has = |l: &[Line]| l.iter().rev().any(|x| x.key == Some(key));
        match dm {
            Some(p) => has(self.lines(Place::Dm(p))).then_some(Place::Dm(p)),
            None if has(&self.all) => Some(Place::All),
            None => self.rooms.iter().find(|(_, l)| has(l)).map(|(c, _)| Place::Ch(*c)),
        }
    }

    /// 找一条消息（图片进度用，不知道在哪段聊天里）
    pub fn find_mut(&mut self, key: Key) -> Option<&mut Line> {
        self.all.iter_mut().chain(self.rooms.values_mut().flatten()).chain(self.dms.iter_mut().flat_map(|t| t.lines.iter_mut())).find(|l| l.key == Some(key))
    }

    fn at(&mut self, w: Place, key: Key) -> Option<&mut Line> {
        self.lines_mut(w)?.iter_mut().rev().find(|l| l.key == Some(key))
    }

    pub fn edit(&mut self, w: Place, key: Key, text: String) {
        if let Some(l) = self.at(w, key) {
            l.text = text;
            l.edited = true;
        }
    }

    /// 撤回：那条换成一句提示
    pub fn recall(&mut self, w: Place, key: Key, note: String) {
        if let Some(l) = self.at(w, key) {
            *l = Line::system(note);
        }
    }

    pub fn react(&mut self, w: Place, key: Key, emoji: &str, by: u32, on: bool) {
        let Some(l) = self.at(w, key) else { return };
        match l.reactions.iter().position(|(e, _)| e == emoji) {
            Some(k) => {
                let who = &mut l.reactions[k].1;
                who.retain(|w| *w != by);
                if on {
                    who.push(by);
                }
                if who.is_empty() {
                    l.reactions.remove(k);
                }
            }
            None if on => l.reactions.push((emoji.to_string(), vec![by])),
            None => {}
        }
    }

    pub fn vote(&mut self, w: Place, key: Key, by: u32, mut choices: Vec<u8>) {
        let Some(p) = self.at(w, key).and_then(|l| l.poll.as_mut()) else { return };
        if p.closed {
            return;
        }
        choices.retain(|c| (*c as usize) < p.options.len());
        choices.sort_unstable();
        choices.dedup();
        if !p.multi {
            choices.truncate(1);
        }
        if choices.is_empty() {
            p.votes.remove(&by);
        } else {
            p.votes.insert(by, choices);
        }
    }

    pub fn close_poll(&mut self, w: Place, key: Key) {
        if let Some(p) = self.at(w, key).and_then(|l| l.poll.as_mut()) {
            p.closed = true;
        }
    }

    /// 编辑 / 撤回 / 投票 / 表情要通知谁。频道里我自己发的那条：当时收到的人（后来走了的也要收到撤回）
    pub fn targets(&self, w: Place, key: Key, me: u32, users: &[UserInfo]) -> Vec<u32> {
        match w {
            Place::Dm(p) => vec![p],
            Place::All => users.iter().map(|u| u.id).filter(|i| *i != me).collect(),
            Place::Ch(c) => {
                let mut to: Vec<u32> = users.iter().filter(|u| u.id != me && u.channel_id == Some(c)).map(|u| u.id).collect();
                match self.lines(w).iter().rev().find(|l| l.key == Some(key)) {
                    Some(l) if l.mine && !l.readers.is_empty() => to = l.readers.clone(),
                    _ if key.0 != me && !to.contains(&key.0) => to.push(key.0),
                    _ => {}
                }
                to.retain(|i| users.iter().any(|u| u.id == *i));
                to
            }
        }
    }

    /// 有一条聊天没送到：在它所在的聊天里说清楚没送到谁（第 108-1 项）
    pub fn undelivered(&mut self, u: &voc_core::e2e::Undelivered, users: &[UserInfo]) {
        let line = Line::system(u.notice(|id| users.iter().find(|x| x.id == id).map(|x| x.name.clone())));
        let w = match (u.dm, u.ch, u.to.first()) {
            (true, _, Some((p, _))) if self.dms.iter().any(|t| t.peer == *p) => Place::Dm(*p),
            (_, Some(c), _) => Place::Ch(c),
            _ => Place::All,
        };
        self.push(w, line);
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// 「以下成员暂时收不到这条消息」
pub fn missing_note(missing: &[String]) -> Line {
    Line::system(voc_i18n::tr!("以下成员暂时收不到这条消息（加密尚未建立或身份待核对）：{0}", "0" => missing.join(tr("、"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: u32, name: &str, ch: Option<u32>, tag: &str) -> UserInfo {
        UserInfo { id, name: name.into(), channel_id: ch, tag: tag.into(), ..Default::default() }
    }

    fn msg(from: u32, id: u64, mine: bool) -> Line {
        user_line("x".into(), from, "嗨".into(), 0, mine, Some(Key(from, id)), None, None)
    }

    /// 第 112 项：图片的编号是随机的 64 位数。界面（Dart）的 JSON 只认得 -2^63..2^63 的整数，更大的会变成小数
    #[test]
    fn ids_survive_the_trip_to_the_interface() {
        for id in [1, 1 << 53, (1 << 63) - 1, 1 << 63, 0xF123_4567_89AB_CDEF, u64::MAX] {
            let j = serde_json::to_value(msg(6, id, false)).unwrap();
            assert!(j["key"][1].is_i64(), "{id} would turn into a decimal in Dart: {}", j["key"]);
            // 界面原样传回来：图片、回应、回复都还是同一条
            let text = format!(r#"{{"op":"image","key":{}}}"#, j["key"]);
            assert!(matches!(serde_json::from_str(&text), Ok(crate::session::Cmd::Image { key }) if key == Key(6, id)), "{text}");
            let text = format!(r#"{{"op":"chat","text":"好","reply":{}}}"#, j["key"]);
            assert!(matches!(serde_json::from_str(&text), Ok(crate::session::Cmd::Chat { reply: Some(k), .. }) if k == Key(6, id)), "{text}");
        }
    }

    #[test]
    fn channel_everyone_and_dms_are_apart() {
        let mut c = Chats::default();
        c.push_in(Place::All, msg(2, 1, false));
        c.push_in(Place::Ch(7), msg(2, 2, false));
        c.push_in(Place::Ch(8), msg(3, 3, false));
        c.dm(&user(2, "阿豪", None, "a"));
        c.push_in(Place::Dm(2), msg(2, 4, false));
        assert_eq!((c.unread_all, c.unread_room(Some(7)), c.unread_room(Some(8)), c.unread_room(None), c.dms[0].unread), (1, 1, 1, 0, 1));
        assert_eq!(c.room(Some(7)).len(), 1);
        assert_eq!(c.place_of(Key(2, 2), None), Some(Place::Ch(7)));
        assert_eq!(c.place_of(Key(2, 1), None), Some(Place::All));
        assert_eq!(c.place_of(Key(2, 4), None), None, "a DM key is only looked up in that DM");
        assert_eq!(c.place_of(Key(2, 4), Some(2)), Some(Place::Dm(2)));
        c.read(Place::Ch(7));
        assert_eq!((c.unread_all, c.unread_room(Some(7))), (1, 0));
    }

    #[test]
    fn edits_reach_everyone_who_got_the_message() {
        let mut c = Chats::default();
        c.push(Place::Ch(7), Line { readers: vec![2, 3, 9], ..msg(1, 5, true) });
        c.push_in(Place::Ch(7), msg(3, 6, false));
        // 3 号后来走了（还在线），9 号下线了，4 号后来才进来
        let users = [user(1, "我", Some(7), ""), user(2, "阿豪", Some(7), ""), user(3, "Mia", None, ""), user(4, "小鱼", Some(7), "")];
        assert_eq!(c.targets(Place::Ch(7), Key(1, 5), 1, &users), [2, 3]);
        assert_eq!(c.targets(Place::Ch(7), Key(3, 6), 1, &users), [2, 4, 3], "the author hears about reactions after leaving");
        assert_eq!(c.targets(Place::All, Key(1, 5), 1, &users), [2, 3, 4]);
        assert_eq!(c.targets(Place::Dm(2), Key(1, 5), 1, &users), [2]);
    }

    #[test]
    fn joins_are_one_line_with_real_names() {
        let mut c = Chats::default();
        c.moved(Place::Ch(7), "成员-ab12".into(), sysmsg::CAME);
        c.moved(Place::Ch(7), "Mia".into(), sysmsg::CAME);
        c.on_system("成员-ab12 开始了屏幕共享", Some((7, "开黑一号")), |n| n == "成员-ab12");
        c.on_system("老王 加入了服务器", Some((7, "开黑一号")), |_| false);
        c.on_system("七七 加入了服务器", Some((7, "开黑一号")), |_| false);
        c.real_names(|t| t.replace("成员-ab12", "小鱼"));
        let texts = |l: &[Line]| l.iter().map(|l| l.text.clone()).collect::<Vec<_>>();
        assert_eq!(texts(c.room(Some(7))), ["小鱼、Mia 进来了", "小鱼 开始了屏幕共享"]);
        assert_eq!(texts(&c.all), ["老王、七七 加入了服务器"]);
        assert_eq!(c.unread_all, 0, "notices are not unread messages");
    }

    #[test]
    fn dms_follow_the_person_after_a_restart() {
        let mut c = Chats::default();
        c.dm(&user(2, "阿豪", None, "a"));
        c.dm(&user(3, "Mia", None, "m"));
        c.dm(&user(4, "旧服务器", None, ""));
        // 服务器重启：阿豪变成 3 号，2 号给了别人，Mia 不在线
        c.follow_people(&[user(3, "阿豪", None, "a"), user(2, "七七", None, "q")]);
        assert_eq!(c.dms.iter().map(|t| (t.name.as_str(), t.peer)).collect::<Vec<_>>(), [("阿豪", 3), ("Mia", u32::MAX - 1), ("旧服务器", 4)]);
        // Mia 回来了
        c.follow_people(&[user(3, "阿豪", None, "a"), user(5, "Mia", None, "m")]);
        assert_eq!(c.dms[1].peer, 5);
    }
}
