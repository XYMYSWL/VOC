//! VOC 界面语言（第 94 项）：中文 / English / 日本語。
//!
//! 代码里照旧写中文原文，外面套一层：
//!   `tr("闭麦")`                              → &'static str
//!   `tr!("经 {name} {ms} ms", "name" => n, "ms" => ms)` → String（像 format!，占位符按名字填）
//!   `tn!("闭麦")`                             → 原样的字面量（给 const 表用，用的地方再 `tr(x)`）
//! 对照表在 `strings/*.tsv`：每行「中文 \t English \t 日本語」，编译时打进程序。
//! 没设语言时是中文（服务器、命令行不调用 `set`，输出不变）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Zh,
    En,
    Ja,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Zh, Lang::En, Lang::Ja];

    /// 语言自己的名字（语言选择框里用，不翻译）
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::Zh => "中文",
            Lang::En => "English",
            Lang::Ja => "日本語",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::Zh => "zh",
            Lang::En => "en",
            Lang::Ja => "ja",
        }
    }

    pub fn from_code(s: &str) -> Option<Lang> {
        let s = s.trim().to_ascii_lowercase();
        if s.starts_with("zh") {
            Some(Lang::Zh)
        } else if s.starts_with("ja") || s.starts_with("jp") {
            Some(Lang::Ja)
        } else if s.starts_with("en") {
            Some(Lang::En)
        } else {
            None
        }
    }

    /// 设置里存的数字：0 跟随系统，1 中文，2 English，3 日本語
    pub fn setting(self) -> u8 {
        match self {
            Lang::Zh => 1,
            Lang::En => 2,
            Lang::Ja => 3,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    CURRENT.store(
        match lang {
            Lang::Zh => 0,
            Lang::En => 1,
            Lang::Ja => 2,
        },
        Ordering::Relaxed,
    );
}

pub fn current() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::En,
        2 => Lang::Ja,
        _ => Lang::Zh,
    }
}

/// 系统界面语言：中文系统 → 中文，日文系统 → 日本語，其余 → English
pub fn system() -> Lang {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        // LANGID 的低 10 位是主语言：0x04 中文，0x11 日文
        let id = unsafe { GetUserDefaultUILanguage() } & 0x3ff;
        match id {
            0x04 => Lang::Zh,
            0x11 => Lang::Ja,
            _ => Lang::En,
        }
    }
    #[cfg(not(windows))]
    {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|k| std::env::var(k).ok())
            .find(|v| !v.is_empty())
            .and_then(|v| Lang::from_code(&v))
            .unwrap_or(Lang::En)
    }
}

/// 按设置（0 跟随系统，1 中文，2 English，3 日本語）定语言；环境变量 VOC_LANG=zh/en/ja 优先（测试、截图用）
pub fn resolve(setting: u8) -> Lang {
    if let Some(l) = std::env::var("VOC_LANG").ok().and_then(|v| Lang::from_code(&v)) {
        return l;
    }
    match setting {
        1 => Lang::Zh,
        2 => Lang::En,
        3 => Lang::Ja,
        _ => system(),
    }
}

/// 什么都不做的标记：给 const / static 表里的中文用，扫描测试靠它知道这些字要翻译
#[macro_export]
macro_rules! tn {
    ($s:literal) => {
        $s
    };
}

/// 像 format!：先把模板换成当前语言，再按名字填占位符 `{name}`（格式已经由调用方套好）
#[macro_export]
macro_rules! tr {
    ($t:literal) => {
        $crate::fill($crate::tr($t), &[])
    };
    ($t:literal, $($k:literal => $v:expr),+ $(,)?) => {
        $crate::fill($crate::tr($t), &[$(($k, ($v).to_string())),+])
    };
}

const TABLE: &str = include_str!(concat!(env!("OUT_DIR"), "/strings.tsv"));

/// 中文 → [English, 日本語]
fn table() -> &'static HashMap<&'static str, [&'static str; 2]> {
    static T: OnceLock<HashMap<&'static str, [&'static str; 2]>> = OnceLock::new();
    T.get_or_init(|| {
        let mut m = HashMap::new();
        for row in parse(TABLE) {
            let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
            m.insert(leak(row.0), [leak(row.1), leak(row.2)]);
        }
        m
    })
}

/// 解析对照表：每行「中文 \t English \t 日本語」；# 开头是注释；\n \t \\ 是转义
pub fn parse(text: &str) -> Vec<(String, String, String)> {
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let mut it = l.split('\t');
            let (zh, en, ja) = (it.next()?, it.next()?, it.next()?);
            Some((unescape(zh), unescape(en), unescape(ja.trim_end_matches('\r'))))
        })
        .collect()
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some(o) => {
                    out.push('\\');
                    out.push(o)
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// 当前语言的说法；对照表里没有就用中文原文
pub fn tr(zh: &'static str) -> &'static str {
    tr_in(current(), zh)
}

pub fn tr_in(lang: Lang, zh: &'static str) -> &'static str {
    match lang {
        Lang::Zh => zh,
        Lang::En => table().get(zh).map(|t| t[0]).unwrap_or(zh),
        Lang::Ja => table().get(zh).map(|t| t[1]).unwrap_or(zh),
    }
}

/// 同一个中文词在不同地方意思不同（按钮「静音」= Deafen，状态标签「静音」= Deafened）时用：
/// `trc("静音@@状态")` 中文显示「静音」，英文 / 日文按整个「静音@@状态」查表
pub fn trc(key: &'static str) -> &'static str {
    match current() {
        Lang::Zh => key.split_once("@@").map_or(key, |(zh, _)| zh),
        lang => tr_in(lang, key),
    }
}

/// 运行时才知道的中文（服务器发来的提示等）：整句查表，再按 SERVER_TEMPLATES 的句式匹配；都没有就原样
pub fn tr_dyn(zh: &str) -> String {
    let lang = current();
    if lang == Lang::Zh {
        return zh.to_string();
    }
    let pick = |t: &[&'static str; 2]| if lang == Lang::En { t[0] } else { t[1] };
    if let Some(t) = table().get(zh) {
        return pick(t).to_string();
    }
    for tpl in SERVER_TEMPLATES {
        if let Some(args) = match_template(tpl, zh) {
            if let Some(t) = table().get(tpl) {
                let args: Vec<(&str, String)> = args.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
                return fill(pick(t), &args);
            }
        }
    }
    zh.to_string()
}

/// 服务器（任何版本）会原样发给客户端的中文提示：客户端显示前用 tr_dyn 翻译
pub const SERVER_TEXTS: &[&str] = &[
    tn!("该昵称已被使用"),
    tn!("授权码已被管理员吊销"),
    tn!("授权码已过期"),
    tn!("你的授权码在其他地方登录了"),
    tn!("服务器正在重启（可能是在升级），几秒后会自动重新连上"),
    tn!("第一条消息必须是 hello"),
];

/// 带变量的服务器提示：句式里 {名字} 的地方是变量
pub const SERVER_TEMPLATES: &[&str] = &[
    tn!("语音频道「{name}」已满（{n} 人）"),
    tn!("昵称长度需在 1~{n} 个字符之间"),
    tn!("服务器已经升级（协议 {server}），你的 VOC 太旧（协议 {client}），请点「检查更新」或到 GitHub 下载新版"),
    tn!("服务器版本太旧（协议 {server}，你的 VOC 是 {client}），请管理员在服务器上运行 sudo voc upgrade"),
    tn!("协议版本不匹配（服务器 {server}，客户端 {client}），请更新客户端"),
    // 聊天区的系统消息（服务器广播）
    tn!("{name} 加入了服务器"),
    tn!("{name} 离开了服务器"),
    tn!("{name} 进入了语音频道「{channel}」"),
    tn!("{name} 创建了语音频道「{channel}」"),
    tn!("{name} 开始了屏幕共享"),
    // 0.7：频道管理、指挥、同码两处登录（第 98-30 / 26 / 86 项）
    tn!("{name} 把语音频道「{old}」改名为「{new}」"),
    tn!("{name} 删除了语音频道「{channel}」"),
    tn!("{name} 把 {target} 设为「{channel}」的指挥"),
    tn!("{name} 取消了「{channel}」的指挥"),
    tn!("你的授权码在「{device}」登录了；如果不是你本人，请找管理员吊销这个授权码"),
];

/// 模板里的片段：字面文字或占位符名
fn pieces(tpl: &str) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = Vec::new();
    let mut lit = String::new();
    let mut it = tpl.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '{' if it.peek() == Some(&'{') => {
                it.next();
                lit.push('{');
            }
            '}' if it.peek() == Some(&'}') => {
                it.next();
                lit.push('}');
            }
            '{' => {
                let mut name = String::new();
                for c in it.by_ref() {
                    if c == '}' {
                        break;
                    }
                    name.push(c);
                }
                let name = name.split(':').next().unwrap_or("").trim().to_string();
                if !lit.is_empty() {
                    out.push((false, std::mem::take(&mut lit)));
                }
                out.push((true, name));
            }
            _ => lit.push(c),
        }
    }
    if !lit.is_empty() {
        out.push((false, lit));
    }
    out
}

/// 模板里的占位符名（测试检查译文的占位符和原文一致）
pub fn placeholders(tpl: &str) -> Vec<String> {
    let mut v: Vec<String> = pieces(tpl).into_iter().filter(|p| p.0).map(|p| p.1).collect();
    v.sort();
    v.dedup();
    v
}

/// 填占位符：{name} / {name:格式} 换成 args 里同名的值（格式由调用方事先套好）；{{ }} 是花括号本身
pub fn fill(tpl: &str, args: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(tpl.len() + 16);
    for (is_ph, s) in pieces(tpl) {
        if is_ph {
            match args.iter().find(|(k, _)| *k == s) {
                Some((_, v)) => out.push_str(v),
                None => {
                    out.push('{');
                    out.push_str(&s);
                    out.push('}');
                }
            }
        } else {
            out.push_str(&s);
        }
    }
    out
}

/// 按模板拆出变量；对不上返回 None
pub fn match_template(tpl: &str, text: &str) -> Option<Vec<(String, String)>> {
    let ps = pieces(tpl);
    let mut rest = text;
    let mut args = Vec::new();
    let mut i = 0;
    while i < ps.len() {
        let (is_ph, s) = &ps[i];
        if !*is_ph {
            rest = rest.strip_prefix(s.as_str())?;
            i += 1;
            continue;
        }
        // 占位符：取到下一段字面文字之前（最后一个占位符取到结尾）
        match ps.get(i + 1) {
            Some((false, next)) => {
                let at = rest.find(next.as_str())?;
                args.push((s.clone(), rest[..at].to_string()));
                rest = &rest[at..];
            }
            _ => {
                args.push((s.clone(), rest.to_string()));
                rest = "";
            }
        }
        i += 1;
    }
    rest.is_empty().then_some(args)
}

#[cfg(test)]
mod tests;
