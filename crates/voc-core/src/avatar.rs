//! 没有自定义头像时：写哪个字、用 8 种底色里的第几种（第 110-C-1 项）。电脑版和手机版共用。

use std::collections::HashMap;

/// 名字 → 稳定的头像底色编号
pub fn name_hue(name: &str) -> u8 {
    (name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32) % 8) as u8
}

/// 头像上写哪个字：中日韩名字写最后一个汉字 / 假名 / 谚文（小明、小鱼、小林分得清；后面的数字不算），英文写第一个字母。
/// 手机版 `mobile/lib/themes.dart` 的 avatarLetter 是同一条规则
pub fn avatar_letter(name: &str) -> String {
    let cjk = |c: &char| matches!(*c as u32, 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF);
    let pick = name.chars().filter(cjk).last().or_else(|| name.chars().find(|c| c.is_alphanumeric()));
    match pick {
        Some(c) => c.to_uppercase().collect(),
        // 只有表情或符号的名字：写第一个看得见的
        None => name.chars().find(|c| !c.is_whitespace() && !c.is_control()).map(String::from).unwrap_or_else(|| "?".into()),
    }
}

/// 服务器图标上的字：名字的第一个字
pub fn server_letter(name: &str) -> String {
    name.trim().chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "V".into())
}

/// 字母头像的底色：同一个频道里先把 8 种颜色用完再重复；
/// 一个人在这个频道里待着，颜色就不变（别人进进出出也不变）
#[derive(Default)]
pub struct AvaColors {
    map: HashMap<u32, (Option<u32>, u8)>,
}

impl AvaColors {
    /// people：(编号, 名字, 所在频道)
    pub fn update(&mut self, people: &[(u32, &str, Option<u32>)]) {
        let now: HashMap<u32, Option<u32>> = people.iter().map(|(id, _, c)| (*id, *c)).collect();
        self.map.retain(|id, (ch, _)| now.get(id) == Some(ch));
        for (id, name, ch) in people {
            if self.map.contains_key(id) {
                continue;
            }
            let own = name_hue(name);
            let mut used = [0u32; 8];
            if ch.is_some() {
                for (c, h) in self.map.values() {
                    if c == ch {
                        used[*h as usize % 8] += 1;
                    }
                }
            }
            // 先用自己名字算出来的那种；被占了就往后找用得最少的
            let least = *used.iter().min().unwrap_or(&0);
            let hue = (0..8u8).map(|k| (own + k) % 8).find(|h| used[*h as usize] == least).unwrap_or(own);
            self.map.insert(*id, (*ch, hue));
        }
    }
    pub fn hue(&self, id: u32) -> Option<u8> {
        self.map.get(&id).map(|(_, h)| *h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters() {
        for (name, want) in [("小明", "明"), ("小鱼", "鱼"), ("Mia", "M"), ("mia", "M"), ("阿豪 #3", "豪"), ("小明233", "明"), ("さくら", "ら"), ("_leo", "L"), ("  ", "?"), ("👾", "👾"), ("", "?")] {
            assert_eq!(avatar_letter(name), want, "{name}");
        }
        assert_eq!(server_letter("开黑小队"), "开");
        assert_eq!(server_letter(" "), "V");
    }

    /// 同一个频道里 8 个人 8 种颜色；有人进出时，留下的人颜色不变
    #[test]
    fn colors_do_not_repeat() {
        let names: Vec<String> = (0..12).map(|i| format!("人{i}")).collect();
        let list = |ids: &[u32], ch: u32| ids.iter().map(|i| (*i, names[*i as usize].as_str(), Some(ch))).collect::<Vec<_>>();
        let mut c = AvaColors::default();
        c.update(&list(&[0, 1, 2, 3, 4, 5, 6, 7], 1));
        let first: Vec<u8> = (0..8).map(|i| c.hue(i).unwrap()).collect();
        let mut uniq = first.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(uniq.len(), 8);
        // 3 号走了、8 号来了：其他人不变，8 号用空出来的那种
        c.update(&list(&[0, 1, 2, 4, 5, 6, 7, 8], 1));
        for i in [0u32, 1, 2, 4, 5, 6, 7] {
            assert_eq!(c.hue(i), Some(first[i as usize]));
        }
        assert_eq!(c.hue(8), Some(first[3]));
        assert_eq!(c.hue(3), None);
    }
}
