//! 聊天的扩展（第 98 项）：小命令 /roll /coin /pick（98-56）、投票（98-55）。编辑（98-43）的状态在 App 里。

use super::*;
use crate::theme::{self as th, BoldText};
use eframe::egui::{pos2, vec2, CornerRadius, Margin, RichText, Vec2};
use voc_i18n::tr;
use voc_proto::e2e::Special;

pub(crate) use voc_core::chatcmd::{run_command, COMMANDS};
#[cfg(test)]
use voc_core::chatcmd::rand_below;

/// 发一条聊天，自己这边也加一行。false = 没发出去（已加一行提示）
pub(crate) fn send_line(s: &mut Session, w: &Where, text: String, reply: Option<voc_proto::e2e::ReplyRef>, special: Option<Special>) -> bool {
    let my_id = s.user_id;
    let me = s.me().map(|u| u.name.clone()).unwrap_or_default();
    let mut ext = MsgExt::with_special(reply.clone(), special.clone());
    let mut mid = None;
    match w {
        Where::Dm(peer) => {
            let id = s.id_by_name(peer);
            let sent = match (id, &s.e2e) {
                (Some(id), Some(e2e)) => e2e.lock().unwrap().send_dm(id, &text, reply, special),
                _ => None,
            };
            let Some(m) = sent else {
                let why = if id.is_none() { tr("对方不在线，消息没有发出") } else { tr("和对方的加密尚未建立（或身份待核对），消息没有发出") };
                s.dm(peer).lines.push(ChatLine::System(why.into()));
                return false;
            };
            mid = Some((my_id, m));
        }
        Where::Ch(_) | Where::All => {
            if let Some(e2e) = &s.e2e {
                let mut e = e2e.lock().unwrap();
                let (id, _, missing) = match w {
                    Where::Ch(c) => e.send_channel_chat(*c, &text, reply, special),
                    _ => e.send_chat(&text, reply, special),
                };
                ext.readers = if matches!(w, Where::Ch(_)) { e.channel_readers() } else { e.chat_readers() };
                drop(e);
                mid = Some((my_id, id));
                if !missing.is_empty() {
                    s.lines_at(w).push(ChatLine::System(tr!("以下成员暂时收不到这条消息（加密尚未建立或身份待核对）：{0}", "0" => missing.join(tr("、")))));
                }
            }
        }
    }
    s.lines_at(w).push(ChatLine::User { from: me, text, ts: voc_proto::now_millis(), mine: true, id: mid, reactions: Vec::new(), ext });
    true
}

pub(crate) use voc_core::chatcmd::cmd_text;

/// 投票卡片上的操作
pub(crate) enum PollAct {
    Vote(Vec<u8>),
    Close,
}

/// 画一个投票：每个选项一行（点了就投 / 改票），右边票数和比例条；悬停看谁投的
pub(crate) fn poll_card(ui: &mut egui::Ui, p: &PollState, me: u32, owner: bool, name_of: impl Fn(u32) -> String) -> Option<PollAct> {
    let mut act = None;
    let mine: Vec<u8> = p.votes.get(&me).cloned().unwrap_or_default();
    let voters = p.votes.len();
    let w = ui.available_width().min(420.0);
    th::card_frame(Margin::symmetric(14, 12)).show(ui, |ui| {
        let w = (w - 28.0).max(160.0);
        ui.set_width(w);
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add(egui::Label::new(RichText::new(&p.question).b()).wrap());
        ui.add_space(2.0);
        for (i, opt) in p.options.iter().enumerate() {
            let i = i as u8;
            let who: Vec<String> = p.votes.iter().filter(|(_, c)| c.contains(&i)).map(|(v, _)| name_of(*v)).collect();
            let n = who.len();
            let frac = if voters == 0 { 0.0 } else { n as f32 / voters as f32 };
            let picked = mine.contains(&i);
            // 选项太长就换行，票数留在右边
            let count = ui.painter().layout_no_wrap(tr!("{0} 票", "0" => n), th::num(th::SMALL), th::TEXT_DIM());
            let ink = if picked { th::ACCENT_TEXT() } else { th::TEXT() };
            let label = ui.painter().layout(opt.clone(), if picked { th::bold(th::BODY) } else { th::regular(th::BODY) }, ink, w - count.size().x - 48.0);
            let (rect, resp) = ui.allocate_exact_size(vec2(w, label.size().y + 16.0), egui::Sense::click());
            let pnt = ui.painter();
            pnt.rect_filled(rect, th::r_ctl(), if resp.hovered() && !p.closed { th::HOVER() } else { th::RAISED() });
            if frac > 0.0 {
                let bar = egui::Rect::from_min_size(rect.min, vec2((rect.width() * frac).max(12.0), rect.height()));
                pnt.rect_filled(bar, th::r_ctl(), if picked { th::ACCENT_SOFT() } else { th::mix(th::RAISED(), th::TEXT(), 0.08) });
            }
            // 多选是方框、单选是圆圈；选中的打勾 / 实心（第 99-1 项：不用 ☑ ◉ 这类字符）
            let mc = pos2(rect.left() + 17.0, rect.center().y);
            let col = if picked { th::ACCENT_TEXT() } else { th::TEXT_FAINT() };
            if p.multi {
                let b = egui::Rect::from_center_size(mc, Vec2::splat(14.0));
                if picked {
                    pnt.rect_filled(b, CornerRadius::same(4), th::ACCENT());
                    crate::icons::paint_with(pnt, b.shrink(1.5), crate::icons::Icon::Check, crate::icons::Tint::Fixed(th::ON()), crate::icons::Slot::Inline);
                } else {
                    pnt.rect_stroke(b, CornerRadius::same(4), egui::Stroke::new(1.5, col), egui::StrokeKind::Inside);
                }
            } else {
                pnt.circle_stroke(mc, 7.0, egui::Stroke::new(1.5, col));
                if picked {
                    pnt.circle_filled(mc, 3.5, th::ACCENT_TEXT());
                }
            }
            pnt.galley(pos2(rect.left() + 32.0, rect.center().y - label.size().y / 2.0), label, ink);
            pnt.galley(pos2(rect.right() - 10.0 - count.size().x, rect.center().y - count.size().y / 2.0), count, th::TEXT_DIM());
            th::focus_ring(ui, &resp, rect, th::r_ctl());
            let resp = if who.is_empty() { resp } else { resp.on_hover_text(who.join(tr("、"))) };
            if resp.clicked() && !p.closed {
                let mut next = mine.clone();
                if p.multi {
                    if picked {
                        next.retain(|c| *c != i);
                    } else {
                        next.push(i);
                    }
                } else {
                    next = if picked { Vec::new() } else { vec![i] };
                }
                act = Some(PollAct::Vote(next));
            }
        }
        ui.horizontal_wrapped(|ui| {
            let kind = if p.multi { tr("多选") } else { tr("单选") };
            let state = if p.closed { tr("已结束") } else { tr("点选项投票，再点一次撤回") };
            ui.label(RichText::new(tr!("{0} 人投了票，{1}。{2}", "0" => voters, "1" => kind, "2" => state)).size(th::SMALL).color(th::TEXT_FAINT()));
            if owner && !p.closed && th::link_button(ui, tr("结束投票")).clicked() {
                act = Some(PollAct::Close);
            }
        });
    });
    act
}

/// 发起投票的草稿
pub(crate) struct PollDraft {
    pub question: String,
    pub options: Vec<String>,
    pub multi: bool,
}

impl Default for PollDraft {
    fn default() -> Self {
        Self { question: String::new(), options: vec![String::new(), String::new()], multi: false }
    }
}

impl PollDraft {
    /// 能发出去的投票
    pub fn build(&self) -> Option<Special> {
        Special::Poll { question: self.question.clone(), options: self.options.clone(), multi: self.multi }.sanitized()
    }
    /// 给旧版本看的文字
    pub fn fallback(&self) -> String {
        let opts: Vec<String> = self.options.iter().filter(|o| !o.trim().is_empty()).enumerate().map(|(i, o)| format!("{}. {}", i + 1, o.trim())).collect();
        format!("📊 {}\n{}\n（更新 VOC 后才能投票 / update VOC to vote）", self.question.trim(), opts.join("\n"))
    }
}

/// 发起投票的小窗口；返回 Some = 点了「发起」
pub(crate) fn poll_window(ctx: &egui::Context, draft: &mut PollDraft, open: &mut bool) -> Option<(Special, String)> {
    let mut out = None;
    let (_, close) = th::dialog(ctx, "poll_draft", tr("发起投票"), 380.0, th::Shut::Button, |ui| {
        ui.add(egui::TextEdit::singleline(&mut draft.question).align(egui::Align2::LEFT_CENTER).hint_text(tr("问题（例如：今晚打哪个图）")).char_limit(voc_proto::e2e::POLL_QUESTION_MAX).desired_width(f32::INFINITY));
        ui.add_space(6.0);
        let mut remove = None;
        for (i, o) in draft.options.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(o).align(egui::Align2::LEFT_CENTER).hint_text(tr!("选项 {0}", "0" => i + 1)).char_limit(voc_proto::e2e::POLL_OPTION_MAX).desired_width(320.0));
                if i >= 2 && th::mini_icon_button(ui, crate::icons::Icon::Close, voc_i18n::tr("删掉这个选项")).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            draft.options.remove(i);
        }
        if draft.options.len() < voc_proto::e2e::POLL_MAX_OPTIONS && th::link_button(ui, tr("＋ 加一个选项")).clicked() {
            draft.options.push(String::new());
        }
        ui.horizontal(|ui| {
            th::switch(ui, &mut draft.multi);
            ui.label(tr("可以多选"));
        });
        ui.add_space(6.0);
        let ok = draft.build();
        if th::primary_button(ui, tr("发起"), 96.0, ok.is_some()).clicked() {
            out = ok.map(|s| (s, draft.fallback()));
        }
        ui.add_space(4.0);
        th::hint(ui, tr("谁投了什么大家都看得到；只经端到端加密发送。旧版本的人只看到文字，不能投票。"));
    });
    if close || out.is_some() {
        *open = false;
    }
    out
}

impl App {
    /// 发起投票的窗口：点了「发起」就发到当前聊天标签（频道或私聊）
    pub(crate) fn ui_poll_draft(&mut self, ctx: &egui::Context) {
        let Some(draft) = &mut self.poll_draft else { return };
        let mut open = true;
        let res = poll_window(ctx, draft, &mut open);
        if !open {
            self.poll_draft = None;
        }
        if let (Some((special, fallback)), Screen::Main(s)) = (res, &mut self.screen) {
            if let Some(w) = s.place() {
                send_line(s, &w, fallback, None, Some(special));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        for _ in 0..200 {
            match run_command("/roll", "我", &[]).unwrap().0 {
                Special::Cmd { cmd, spec, result } => {
                    assert_eq!((cmd.as_str(), spec.as_str()), ("roll", "1-100"));
                    let n: u32 = result.parse().unwrap();
                    assert!((1..=100).contains(&n));
                }
                _ => panic!(),
            }
        }
        match run_command("/roll 3d6", "我", &[]).unwrap().0 {
            Special::Cmd { result, .. } => {
                let total: u32 = result.rsplit("= ").next().unwrap().parse().unwrap();
                assert!((3..=18).contains(&total), "{result}");
            }
            _ => panic!(),
        }
        assert!(run_command("/roll 0d6", "我", &[]).is_err());
        assert!(run_command("/roll 99d6", "我", &[]).is_err());
        assert!(matches!(run_command("/coin", "我", &[]).unwrap().0, Special::Cmd { ref result, .. } if result == "heads" || result == "tails"));
        let people = vec!["甲".to_string(), "乙".to_string()];
        assert!(matches!(run_command("/pick", "我", &people).unwrap().0, Special::Cmd { ref result, .. } if people.contains(result)));
        assert!(run_command("/pick", "我", &people[..1]).is_err());
        assert!(matches!(run_command("/pick 红 蓝 绿", "我", &[]).unwrap().0, Special::Cmd { ref spec, .. } if spec == "3"));
        assert!(run_command("/nope", "我", &[]).is_err());
        // 公平：1～100 都出现过、分布大致均匀
        let mut seen = std::collections::HashSet::new();
        for _ in 0..5000 {
            seen.insert(rand_below(100));
        }
        assert_eq!(seen.len(), 100);
    }

    #[test]
    fn poll_votes_and_edits() {
        let mut lines = vec![ChatLine::User {
            from: "a".into(),
            text: "📊".into(),
            ts: 0,
            mine: false,
            id: Some((1, 9)),
            reactions: vec![],
            ext: MsgExt::with_special(None, Some(Special::Poll { question: "q".into(), options: vec!["x".into(), "y".into()], multi: false })),
        }];
        apply_vote(&mut lines, (1, 9), 2, vec![1, 0]);
        apply_vote(&mut lines, (1, 9), 3, vec![7]); // 越界：当撤票
        let ChatLine::User { ext, .. } = &lines[0] else { panic!() };
        let p = ext.poll.as_ref().unwrap();
        assert_eq!(p.votes.get(&2), Some(&vec![0]), "single choice keeps one");
        assert!(!p.votes.contains_key(&3));
        // 投票消息不能编辑；别人不能结束
        assert!(!apply_edit(&mut lines, (1, 9), "改", 5));
        close_poll(&mut lines, (2, 9));
        apply_vote(&mut lines, (1, 9), 4, vec![1]);
        close_poll(&mut lines, (1, 9));
        apply_vote(&mut lines, (1, 9), 5, vec![1]);
        let ChatLine::User { ext, .. } = &lines[0] else { panic!() };
        let p = ext.poll.as_ref().unwrap();
        assert!(p.closed && p.votes.contains_key(&4) && !p.votes.contains_key(&5));
        // 普通消息能编辑
        let mut lines = vec![ChatLine::User { from: "a".into(), text: "旧".into(), ts: 0, mine: true, id: Some((1, 2)), reactions: vec![], ext: MsgExt::default() }];
        assert!(apply_edit(&mut lines, (1, 2), "新", 77));
        let ChatLine::User { text, ext, .. } = &lines[0] else { panic!() };
        assert_eq!((text.as_str(), ext.edited), ("新", Some(77)));
    }
}
