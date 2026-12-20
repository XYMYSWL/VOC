use super::*;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

fn rows() -> Vec<(String, String, String)> {
    parse(TABLE)
}

/// Rust 字符串字面量的转义（\n \t \" \\ \u{..}、行尾 \ 续行）
fn rust_unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some('\'') => out.push('\''),
            Some('u') => {
                let mut hex = String::new();
                it.next(); // {
                for c in it.by_ref() {
                    if c == '}' {
                        break;
                    }
                    hex.push(c);
                }
                out.extend(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()));
            }
            Some('\n') | Some('\r') => {
                while it.peek().is_some_and(|c| c.is_whitespace()) {
                    it.next();
                }
            }
            Some(o) => {
                out.push('\\');
                out.push(o)
            }
            None => {}
        }
    }
    out
}

/// 源码里所有 tr("…") / tr!("…" / tn!("…") 的原文
fn used_keys() -> BTreeSet<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut keys = BTreeSet::new();
    let mut stack = vec![root.join("voc-client/src"), root.join("voc-core/src"), root.join("voc-mobile/src"), root.join("voc-proto/src"), root.join("voc-setup/src"), root.join("voc-i18n/src")];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("voc-i18n/src/tests.rs") {
                // 注释行不算（文档里举的例子）
                let src: String = std::fs::read_to_string(&p)
                    .unwrap()
                    .lines()
                    .map(|l| if l.trim_start().starts_with("//") { "" } else { l })
                    .collect::<Vec<_>>()
                    .join("\n");
                for pat in ["tr(\"", "tr!(\"", "tn!(\"", "trc(\""] {
                    let mut from = 0;
                    while let Some(at) = src[from..].find(pat) {
                        let start = from + at + pat.len();
                        // 前一个字符不能是标识符（排除 xtr(" 之类）
                        let before = src[..from + at].chars().last();
                        from = start;
                        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                            continue;
                        }
                        let b = src.as_bytes();
                        let mut j = start;
                        while j < b.len() && b[j] != b'"' {
                            if b[j] == b'\\' {
                                j += 1;
                            }
                            j += 1;
                        }
                        keys.insert(rust_unescape(&src[start..j]));
                    }
                }
            }
        }
    }
    keys
}

#[test]
fn table_rows_are_complete_and_unique() {
    let mut seen = HashSet::new();
    for (zh, en, ja) in rows() {
        assert!(seen.insert(zh.clone()), "对照表里重复：{zh}");
        assert!(!en.trim().is_empty() && !ja.trim().is_empty(), "缺译文：{zh}");
    }
    for l in TABLE.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
        assert_eq!(l.split('\t').count(), 3, "这一行不是三列：{l}");
    }
}

#[test]
fn placeholders_match() {
    for (zh, en, ja) in rows() {
        let p = placeholders(&zh);
        assert_eq!(placeholders(&en), p, "英文占位符和原文不一致：{zh} → {en}");
        assert_eq!(placeholders(&ja), p, "日文占位符和原文不一致：{zh} → {ja}");
    }
}

#[test]
fn every_used_string_is_translated() {
    let have: HashSet<String> = rows().into_iter().map(|r| r.0).collect();
    let missing: Vec<_> = used_keys().into_iter().filter(|k| !have.contains(k)).collect();
    assert!(missing.is_empty(), "{} 条没翻译：\n{}", missing.len(), missing.join("\n"));
}

#[test]
fn no_unused_rows() {
    let used = used_keys();
    let unused: Vec<_> = rows().into_iter().map(|r| r.0).filter(|k| !used.contains(k)).collect();
    assert!(unused.is_empty(), "{} 条对照表里有、代码里没用到：\n{}", unused.len(), unused.join("\n"));
}

#[test]
fn fill_and_match() {
    assert_eq!(fill("经 {name} {ms} ms {{x}}", &[("name", "阿豪".into()), ("ms", "62".into())]), "经 阿豪 62 ms {x}");
    assert_eq!(fill("缺 {a}", &[]), "缺 {a}");
    let m = match_template("语音频道「{name}」已满（{n} 人）", "语音频道「开黑一号」已满（25 人）").unwrap();
    assert_eq!(m, vec![("name".to_string(), "开黑一号".to_string()), ("n".to_string(), "25".to_string())]);
    assert!(match_template("授权码已过期", "授权码已被吊销").is_none());
    assert_eq!(rust_unescape(r#"a\n\"b\" \u{4e2d}"#), "a\n\"b\" 中");
}

#[test]
fn languages_switch_and_fall_back() {
    // 这个测试会改全局语言：最后改回中文
    set(Lang::En);
    assert_eq!(tr("授权码已过期"), table().get("授权码已过期").unwrap()[0]);
    assert_eq!(tr("对照表里没有的句子"), "对照表里没有的句子");
    let full = tr_dyn("语音频道「开黑一号」已满（25 人）");
    assert!(full.contains("开黑一号") && full.contains("25") && !full.contains("已满"), "{full}");
    set(Lang::Ja);
    assert_eq!(tr("授权码已过期"), table().get("授权码已过期").unwrap()[1]);
    set(Lang::Zh);
    assert_eq!(tr("授权码已过期"), "授权码已过期");
    assert_eq!(tr_dyn("随便一句"), "随便一句");
    assert_eq!(Lang::from_code("ja-JP"), Some(Lang::Ja));
    assert_eq!(Lang::from_code("zh_CN.UTF-8"), Some(Lang::Zh));
}
