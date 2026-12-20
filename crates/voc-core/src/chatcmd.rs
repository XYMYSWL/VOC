//! 聊天小命令 /roll /coin /pick（第 98-56 项，第 104 项从电脑版挪过来，手机版也用）

use voc_i18n::{tn, tr};
use voc_proto::e2e::Special;

/// 能用的命令和说明（输入「/」时提示）
pub const COMMANDS: [(&str, &str); 3] = [
    ("/roll", tn!("掷骰子：/roll（1～100）、/roll 20、/roll 2d6")),
    ("/coin", tn!("抛硬币")),
    ("/pick", tn!("随机选：/pick（从频道里的人选）或 /pick 甲 乙 丙")),
];

/// 0..n 的随机数（系统随机源）
pub fn rand_below(n: u64) -> u64 {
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
pub fn run_command(input: &str, me: &str, people: &[String]) -> Result<(Special, String), String> {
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

/// 命令结果的显示文字（按看的人自己的语言）
pub fn cmd_text(name: &str, c: &(String, String, String)) -> String {
    let (cmd, spec, result) = c;
    match cmd.as_str() {
        "roll" => tr!("🎲 {name} 掷骰子（{spec}）：{result}", "name" => name, "spec" => spec, "result" => result),
        "coin" => tr!("🪙 {name} 抛硬币：{result}", "name" => name, "result" => if result == "heads" { tr("正面") } else { tr("反面") }),
        _ => tr!("🎯 {name} 从 {spec} 项里随机选中：{result}", "name" => name, "spec" => spec, "result" => result),
    }
}

