//! 聊天的扩展（第 98 项）：小命令 /roll /coin /pick（98-56）、投票（98-55）。编辑（98-43）的状态在 App 里。

use super::*;
use crate::theme as th;
use eframe::egui::{CornerRadius, Margin, RichText, Vec2};
use voc_i18n::{tn, tr};
use voc_proto::e2e::Special;

/// 能用的命令和说明（输入「/」时提示）
pub(crate) const COMMANDS: [(&str, &str); 3] = [
    ("/roll", tn!("掷骰子：/roll（1～100）、/roll 20、/roll 2d6")),
    ("/coin", tn!("抛硬币")),
    ("/pick", tn!("随机选：/pick（从频道里的人选）或 /pick 甲 乙 丙")),
];

/// 0..n 的随机数（系统随机源）
fn rand_below(n: u64) -> u64 {
    if n <= 1 {
        return 0;
    }
    // 拒绝采样，没有取模偏差
    let zone = u64::MAX - u64::MAX % n;
    loop {
        let v = u64::from_le_bytes(voc_proto::auth::random_bytes::<8>());
        if v < zone {
            return v % n;
        }
    }
}

/// 解析并执行一条命令。Ok = (特殊消息, 给旧版本看的文字)；Err = 给自己看的提示（不发出去）
/// people = /pick 不带参数时从这些人里选（频道里的人 / 私聊的两个人）
pub(crate) fn run_command(input: &str, me: &str, people: &[String]) -> Result<(Special, String), String> {
    let mut it = input.split_whitespace();
    let cmd = it.next().unwrap_or("").to_lowercase();
    let args: Vec<&str> = it.collect();
    let help = || tr!("可用的命令：{0}", "0" => COMMANDS.iter().map(|c| c.0).collect::<Vec<_>>().join(" "));
    match cmd.as_str() {
        "/roll" => {
            let (n, sides) = match args.first() {
                None => (1, 100),
                Some(a) => {
                    let a = a.to_lowercase();
                    match a.split_once('d') {
                        Some((n, s)) => (n.parse::<u32>().unwrap_or(1), s.parse::<u32>().unwrap_or(0)),
                        None => (1, a.parse::<u32>().unwrap_or(0)),
                    }
                }
            };
            if !(1..=20).contains(&n) || !(2..=1000).contains(&sides) {
                return Err(tr("掷骰子的写法：/roll、/roll 20、/roll 2d6（最多 20 个骰子，每个 2～1000 面）").into());
            }
            let rolls: Vec<u64> = (0..n).map(|_| 1 + rand_below(sides as u64)).collect();
            let total: u64 = rolls.iter().sum();
            let spec = if n == 1 && args.is_empty() { "1-100".to_string() } else { format!("{n}d{sides}") };
            let result = if n == 1 { total.to_string() } else { format!("{} = {total}", rolls.iter().map(|r| r.to_string()).collect::<Vec<_>>().join(" + ")) };
            let text = format!("🎲 {me} /roll {spec}: {result}");
            Ok((Special::Cmd { cmd: "roll".into(), spec, result }, text))
        }
        "/coin" => {
            let result = if rand_below(2) == 0 { "heads" } else { "tails" };
            let text = format!("🪙 {me} /coin: {}", if result == "heads" { "正面 heads" } else { "反面 tails" });
            Ok((Special::Cmd { cmd: "coin".into(), spec: String::new(), result: result.into() }, text))
        }
        "/pick" => {
            let pool: Vec<String> = if args.is_empty() { people.to_vec() } else { args.iter().map(|s| s.to_string()).collect() };
            let pool: Vec<String> = pool.into_iter().filter(|p| !p.trim().is_empty()).take(50).collect();
            if pool.len() < 2 {
                return Err(tr("随机选至少要两项：/pick 甲 乙 丙，或在有其他人的频道里直接 /pick").into());
            }
            let result = pool[rand_below(pool.len() as u64) as usize].clone();
            let spec = format!("{}", pool.len());
            let text = format!("🎯 {me} /pick ({spec}): {result}");
            Ok((Special::Cmd { cmd: "pick".into(), spec, result }, text))
        }
        "/help" | "/?" => Err(help()),
        _ => Err(tr!("不认识的命令：{0}。{1}", "0" => cmd, "1" => help())),
    }
}

/// 发一条聊天（当前标签：频道或私聊），自己这边也加一行。false = 没发出去（已加一行提示）
pub(crate) fn send_line(s: &mut Session, my_id: u32, text: String, reply: Option<voc_proto::e2e::ReplyRef>, special: Option<Special>) -> bool {
    let me = s.me().map(|u| u.name.clone()).unwrap_or_default();
    let ext = MsgExt::with_special(reply.clone(), special.clone());
    if let Some(peer) = s.chat_tab.clone() {
        let id = s.id_by_name(&peer);
        let sent = match (id, &s.e2e) {
            (Some(id), Some(e2e)) => e2e.lock().unwrap().send_dm(id, &text, reply, special),
            _ => None,
        };
        let t = s.dm(&peer);
        match sent {
            Some(mid) => {
                t.lines.push(ChatLine::User { from: me, text, ts: voc_proto::now_millis(), mine: true, id: Some((my_id, mid)), reactions: Vec::new(), ext });
                true
            }
            None => {
                t.lines.push(ChatLine::System(if id.is_none() { tr("对方不在线，消息没有发出") } else { tr("和对方的加密尚未建立（或身份待核对），消息没有发出") }.into()));
                false
            }
        }
    } else {
        let mut mid = None;
        let mut ext = ext;
        if let Some(e2e) = &s.e2e {
            let mut e = e2e.lock().unwrap();
            let (id, _, missing) = e.send_chat(&text, reply, special);
            ext.readers = e.chat_readers();
            drop(e);
            mid = Some((my_id, id));
            if !missing.is_empty() {
                s.chat.push(ChatLine::System(tr!("以下成员暂时收不到这条消息（加密尚未建立或身份待核对）：{0}", "0" => missing.join(tr("、")))));
            }
        }
        s.chat.push(ChatLine::User { from: me, text, ts: voc_proto::now_millis(), mine: true, id: mid, reactions: Vec::new(), ext });
        true
    }
}

/// 编辑 / 投票 / 结束投票要通知的人：私聊 = 对方，频道 = 服务器上其他人（和撤回一样）
pub(crate) fn ctl_targets(s: &Session, my_id: u32) -> Vec<u32> {
    match &s.chat_tab {
        Some(p) => s.id_by_name(p).into_iter().collect(),
        None => s.users.iter().map(|u| u.id).filter(|i| *i != my_id).collect(),
    }
}

/// 命令结果的显示文字（按看的人自己的语言）
pub(crate) fn cmd_text(name: &str, c: &(String, String, String)) -> String {
    let (cmd, spec, result) = c;
    match cmd.as_str() {
        "roll" => tr!("🎲 {name} 掷骰子（{spec}）：{result}", "name" => name, "spec" => spec, "result" => result),
        "coin" => tr!("🪙 {name} 抛硬币：{result}", "name" => name, "result" => if result == "heads" { tr("正面") } else { tr("反面") }),
        _ => tr!("🎯 {name} 从 {spec} 项里随机选中：{result}", "name" => name, "spec" => spec, "result" => result),
    }
}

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
    egui::Frame::new().fill(th::BG_ELEVATED()).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(10)).show(ui, |ui| {
        ui.set_max_width(420.0);
        ui.horizontal(|ui| {
            crate::icons::show(ui, crate::icons::Icon::Poll, 18.0, th::ACCENT_HOVER());
            ui.label(RichText::new(&p.question).strong());
        });
        ui.add_space(4.0);
        for (i, opt) in p.options.iter().enumerate() {
            let i = i as u8;
            let who: Vec<String> = p.votes.iter().filter(|(_, c)| c.contains(&i)).map(|(v, _)| name_of(*v)).collect();
            let n = who.len();
            let frac = if voters == 0 { 0.0 } else { n as f32 / voters as f32 };
            let picked = mine.contains(&i);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(400.0, 26.0), egui::Sense::click());
            let pnt = ui.painter();
            pnt.rect_filled(rect, CornerRadius::same(6), th::BG_BASE());
            let bar = egui::Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height()));
            pnt.rect_filled(bar, CornerRadius::same(6), if picked { th::ACCENT_SOFT() } else { th::BG_HOVER() });
            // 多选是方框、单选是圆圈；选中的打勾 / 实心（第 99-1 项：不用 ☑ ◉ 这类字符）
            let mc = egui::pos2(rect.left() + 16.0, rect.center().y);
            let col = if picked { th::ACCENT_HOVER() } else { th::TEXT_FAINT() };
            if p.multi {
                let b = egui::Rect::from_center_size(mc, Vec2::splat(14.0));
                if picked {
                    pnt.rect_filled(b, CornerRadius::same(4), th::ACCENT());
                    crate::icons::paint_with(pnt, b.shrink(1.5), crate::icons::Icon::Check, crate::icons::Tint::Fixed(egui::Color32::WHITE), crate::icons::Slot::Inline);
                } else {
                    pnt.rect_stroke(b, CornerRadius::same(4), egui::Stroke::new(1.5, col), egui::StrokeKind::Inside);
                }
            } else {
                pnt.circle_stroke(mc, 7.0, egui::Stroke::new(1.5, col));
                if picked {
                    pnt.circle_filled(mc, 3.5, th::ACCENT_HOVER());
                }
            }
            pnt.text(rect.left_center() + Vec2::new(30.0, 0.0), egui::Align2::LEFT_CENTER, opt, egui::FontId::proportional(13.5), th::TEXT());
            pnt.text(rect.right_center() - Vec2::new(8.0, 0.0), egui::Align2::RIGHT_CENTER, format!("{n} · {:.0}%", frac * 100.0), egui::FontId::proportional(12.0), th::TEXT_DIM());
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
            ui.add_space(3.0);
        }
        ui.horizontal(|ui| {
            let kind = if p.multi { tr("多选") } else { tr("单选") };
            let state = if p.closed { tr("已结束") } else { tr("点选项投票，再点一次撤回") };
            ui.label(RichText::new(tr!("{0} 人投票 · {1} · {2}", "0" => voters, "1" => kind, "2" => state)).size(12.0).color(th::TEXT_FAINT()));
            if owner && !p.closed && ui.small_button(tr("结束投票")).clicked() {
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
    let mut keep = true;
    egui::Window::new(RichText::new(tr("发起投票")).size(16.0).strong())
        .id(egui::Id::unique("poll_draft"))
        .collapsible(false)
        .resizable(false)
        .open(&mut keep)
        .show(ctx, |ui| {
            ui.set_width(380.0);
            ui.add(egui::TextEdit::singleline(&mut draft.question).hint_text(tr("问题（例如：今晚打哪个图）")).char_limit(voc_proto::e2e::POLL_QUESTION_MAX).desired_width(f32::INFINITY));
            ui.add_space(6.0);
            let mut remove = None;
            for (i, o) in draft.options.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(o).hint_text(tr!("选项 {0}", "0" => i + 1)).char_limit(voc_proto::e2e::POLL_OPTION_MAX).desired_width(320.0));
                    if i >= 2 && th::mini_icon_button(ui, crate::icons::Icon::Close, voc_i18n::tr("删掉这个选项")).clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                draft.options.remove(i);
            }
            if draft.options.len() < voc_proto::e2e::POLL_MAX_OPTIONS && ui.small_button(tr("＋ 加一个选项")).clicked() {
                draft.options.push(String::new());
            }
            ui.checkbox(&mut draft.multi, tr("可以多选"));
            ui.add_space(6.0);
            let ok = draft.build();
            if ui.add_enabled(ok.is_some(), egui::Button::new(tr("发起"))).clicked() {
                out = ok.map(|s| (s, draft.fallback()));
            }
            ui.label(RichText::new(tr("谁投了什么大家都看得到；只经端到端加密发送。旧版本的人只看到文字，不能投票。")).size(12.0).color(th::TEXT_FAINT()));
        });
    if !keep || out.is_some() {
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
            let my_id = s.user_id;
            send_line(s, my_id, fallback, None, Some(special));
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
