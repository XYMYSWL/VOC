//! 服务器广播的提示放在哪段聊天、连着几条怎么合成一行（第 110-C-16 / 17 条）。电脑版和手机版共用。

use voc_i18n::{fill, tn, tr, tr_dyn};

/// 服务器给还不知道真名的人起的占位名（真名走端到端加密，晚一点才到）
pub const PLACEHOLDER: &str = "成员-";

/// 成员变化：「小鱼、Mia 进来了」
pub const CAME: &str = " 进来了";
pub const LEFT: &str = " 走了";
const CAME_T: &str = tn!("{name} 进来了");
const LEFT_T: &str = tn!("{name} 走了");
/// 连着来几条时可以合成一行的
const MERGE: [&str; 3] = [" 加入了服务器", " 离开了服务器", CAME];

/// 一条广播放哪里
#[derive(Debug, PartialEq)]
pub enum Put {
    /// 不显示：有人进了我在的频道，成员变化那边自己会写「小鱼 进来了」
    Skip,
    /// 和本频道有关（谁成了指挥、谁开始共享）
    Here,
    /// 放「大家」，和上一条同样的合成一行
    Moves { who: String, tail: &'static str },
    /// 其他：放「大家」
    All,
}

/// raw = 服务器发来的原文；my_channel = 我在的频道名；in_mine(名字) = 这个人在不在我的频道
pub fn place(raw: &str, my_channel: Option<&str>, in_mine: impl Fn(&str) -> bool) -> Put {
    if let Some(n) = my_channel.map(|n| format!("「{n}」")) {
        if raw.contains(" 进入了语音频道「") && raw.ends_with(n.as_str()) {
            return Put::Skip;
        }
        let commander = raw.ends_with("的指挥") && raw.contains(n.as_str());
        if commander || raw.strip_suffix(" 开始了屏幕共享").is_some_and(in_mine) {
            return Put::Here;
        }
    }
    match MERGE.iter().find(|t| raw.ends_with(**t)) {
        Some(tail) => Put::Moves { who: raw.strip_suffix(tail).unwrap_or(raw).to_string(), tail },
        None => Put::All,
    }
}

/// 「小鱼、Mia 进来了」「小鱼、Mia、阿豪 等 6 人 加入了服务器」。who 是真名
pub fn moves_text(who: &[String], tail: &str) -> String {
    let names = match who.len() {
        n if n > 4 => voc_i18n::tr!("{names} 等 {n} 人", "names" => who[..3].join(tr("、")), "n" => n),
        _ => who.join(tr("、")),
    };
    match tail {
        CAME => fill(tr(CAME_T), &[("name", names)]),
        LEFT => fill(tr(LEFT_T), &[("name", names)]),
        t => tr_dyn(&format!("{names}{t}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_it_goes() {
        let mine = |n: &str| n == "小鱼";
        let p = |raw: &str| place(raw, Some("开黑一号"), mine);
        assert_eq!(p("小鱼 进入了语音频道「开黑一号」"), Put::Skip);
        assert_eq!(p("小鱼 进入了语音频道「大厅」"), Put::All);
        assert_eq!(p("小鱼 开始了屏幕共享"), Put::Here);
        assert_eq!(p("老王 开始了屏幕共享"), Put::All);
        assert_eq!(p("老王 加入了服务器"), Put::Moves { who: "老王".into(), tail: " 加入了服务器" });
        assert_eq!(place("小鱼 进入了语音频道「开黑一号」", None, mine), Put::All);
        assert_eq!(moves_text(&["小鱼".into(), "Mia".into()], LEFT), "小鱼、Mia 走了");
        assert_eq!(moves_text(&["a", "b", "c", "d", "e"].map(String::from), CAME), "a、b、c 等 5 人 进来了");
    }
}
