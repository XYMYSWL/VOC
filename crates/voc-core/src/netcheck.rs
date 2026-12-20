//! 网络自检：把链路上已有的测量（UDP 通不通、到服务器的延迟和丢包、服务器看到的公网地址、
//! 路由器端口映射、打洞结果）整理成一张表和几条大白话建议。不额外发包。

use voc_i18n::tr;
use crate::portmap::PortMapStatus;
use std::net::{IpAddr, SocketAddr};

/// 链路快照（[`crate::voice::Link::netcheck_snapshot`]）
#[derive(Clone, Debug)]
pub struct Snapshot {
    /// 连上多久了（秒）：刚连上时很多项还没结果
    pub age_secs: u64,
    pub udp_ok: bool,
    /// 收到过服务器的 UDP 回复
    pub ever_pong: bool,
    pub server_rtt: Option<u32>,
    pub server_loss: Option<u8>,
    /// 服务器看到的我的公网地址（旧服务器不告诉）
    pub public: Option<SocketAddr>,
    pub lan: Vec<SocketAddr>,
    pub local_port: u16,
    pub portmap: PortMapStatus,
    pub p2p: bool,
    pub punched: usize,
    pub punching: usize,
    pub failed: usize,
    /// 用服务器的 NAT 探测端口测出的 NAT 类型（服务器没开探测端口时为 None，退回按端口粗略判断）
    pub nat: Option<voc_proto::NatInfo>,
    /// 服务器的 NAT 探测端口通不通
    pub probe: ProbeState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ProbeState {
    /// 服务器没开（或版本较旧）
    #[default]
    NotOffered,
    /// 还在等回复
    Waiting,
    /// 通：(端口)
    Ok(u16),
    /// 发了没回：(端口)
    NoReply(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Good,
    Warn,
    Bad,
    /// 还在测
    Pending,
    Info,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub level: Level,
    pub label: &'static str,
    pub value: String,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub items: Vec<Item>,
    pub advice: Vec<String>,
}

/// 诊断信息里的「端口映射」一项：同样的结论，但不带任何 IP 地址
pub fn portmap_text_without_ip(status: &PortMapStatus, item: &Item) -> String {
    match status {
        PortMapStatus::Trying => tr("正在问路由器").into(),
        // 多层 NAT 的提示本来就不含 IP
        PortMapStatus::Mapped { .. } if item.level == Level::Warn => item.value.clone(),
        PortMapStatus::Mapped { method, .. } => tr!("{method} 已映射", "method" => method),
        PortMapStatus::CarrierNat { method, .. } => tr!("没用：路由器的外网地址不是公网地址（运营商级 NAT，{method} 查到的）", "method" => method),
        PortMapStatus::Unavailable if item.level == Level::Info => tr("不需要（本机直接有公网地址）").into(),
        PortMapStatus::Unavailable => tr("路由器不支持或没开 UPnP / NAT-PMP / PCP").into(),
    }
}

/// 连上这么多秒后还没结果才下结论
const SETTLE_SECS: u64 = 6;

pub fn analyze(s: &Snapshot) -> Report {
    let mut r = Report::default();
    let settled = s.age_secs >= SETTLE_SECS;
    let mut item = |level, label, value: String| r.items.push(Item { level, label, value });

    // UDP
    let udp_blocked = !s.ever_pong && settled;
    let (lv, v) = if s.udp_ok {
        (Level::Good, tr("通").to_string())
    } else if udp_blocked {
        (Level::Bad, tr("不通，已改走 TCP 隧道").into())
    } else if s.ever_pong {
        (Level::Warn, tr("时断时续，已改走 TCP 隧道").into())
    } else {
        (Level::Pending, tr("检测中…").into())
    };
    item(lv, "UDP", v);

    // 延迟、丢包
    match s.server_rtt {
        Some(ms) => item(
            if ms < 80 {
                Level::Good
            } else if ms < 200 {
                Level::Warn
            } else {
                Level::Bad
            },
            tr("到服务器延迟"),
            format!("{ms} ms"),
        ),
        None => item(if udp_blocked { Level::Info } else { Level::Pending }, tr("到服务器延迟"), if udp_blocked { "—".into() } else { tr("检测中…").into() }),
    }
    match s.server_loss {
        Some(p) => item(
            if p <= 1 {
                Level::Good
            } else if p <= 5 {
                Level::Warn
            } else {
                Level::Bad
            },
            tr("到服务器丢包"),
            tr!("{p}%（最近 30 秒）", "p" => p),
        ),
        None => item(if udp_blocked { Level::Info } else { Level::Pending }, tr("到服务器丢包"), if udp_blocked { "—".into() } else { tr("统计中…").into() }),
    }

    // 地址
    let lan_v4: Vec<String> = s.lan.iter().filter(|a| a.is_ipv4()).map(|a| a.ip().to_string()).collect();
    let has_v6 = s.lan.iter().any(|a| matches!(a.ip(), IpAddr::V6(ip) if (ip.segments()[0] & 0xe000) == 0x2000));
    item(
        Level::Info,
        tr("本机地址"),
        format!(
            "{}{}",
            if lan_v4.is_empty() { tr("无 IPv4").to_string() } else { lan_v4.join(tr("、")) },
            if has_v6 { tr(" · 有公网 IPv6") } else { tr(" · 没有公网 IPv6") }
        ),
    );
    match s.public {
        Some(p) => item(Level::Info, tr("公网地址"), tr!("{0}（服务器看到的）", "0" => p.ip())),
        None if settled && s.ever_pong => item(Level::Info, tr("公网地址"), tr("未知（服务器版本较旧）").into()),
        None => item(Level::Pending, tr("公网地址"), if udp_blocked { "—".into() } else { tr("检测中…").into() }),
    }

    // NAT：公网地址就在本机上 = 没有 NAT；端口没变 = 打洞容易
    let no_nat = s.public.is_some_and(|p| s.lan.iter().any(|l| l.ip() == p.ip().to_canonical()));
    let port_changed = s.public.is_some_and(|p| p.port() != s.local_port);
    let symmetric = s.nat.is_some_and(|n| matches!(n.kind, voc_proto::NAT_SYM_PREDICTABLE | voc_proto::NAT_SYM_RANDOM));
    match s.probe {
        ProbeState::Ok(p) => item(Level::Good, tr("NAT 探测端口"), tr!("通（UDP {p}）", "p" => p)),
        ProbeState::NoReply(p) => item(
            Level::Warn,
            tr("NAT 探测端口"),
            tr!("不通（UDP {p}）：多半是云服务器的安全组没放行这个 UDP 端口，NAT 类型只能粗略判断", "p" => p),
        ),
        ProbeState::Waiting => item(Level::Pending, tr("NAT 探测端口"), tr("检测中…").into()),
        ProbeState::NotOffered if s.ever_pong => item(Level::Info, tr("NAT 探测端口"), tr("服务器没开（或版本较旧）").into()),
        ProbeState::NotOffered => {}
    }
    if let Some(n) = s.nat {
        match n.kind {
            voc_proto::NAT_OPEN => item(Level::Good, "NAT", tr("没有（本机直接有公网地址）").into()),
            voc_proto::NAT_CONE => item(Level::Good, "NAT", tr("好打洞（去哪都用同一个端口映射）").into()),
            voc_proto::NAT_SYM_PREDICTABLE => item(Level::Warn, "NAT", tr!("对称型，但端口有规律（每次 {0}），会尝试预测端口打洞", "0" => format!("{:+}", n.step))),
            _ => item(Level::Bad, "NAT", tr("对称型，端口随机：和同样是对称型的人基本打不通，会直接走服务器").into()),
        }
    } else if let Some(_p) = s.public {
        if no_nat {
            item(Level::Good, "NAT", tr("没有（本机直接有公网地址）").into());
        } else if !port_changed {
            item(Level::Good, "NAT", tr("端口保持不变（打洞容易成功）").into());
        } else {
            item(Level::Warn, "NAT", tr("会改端口（打洞较难，可能是对称型 NAT）").into());
        }
    }

    // 端口映射
    let mut double_nat = false;
    match &s.portmap {
        PortMapStatus::Trying => item(Level::Pending, tr("端口映射"), tr("正在问路由器…").into()),
        PortMapStatus::Mapped { method, external } => {
            double_nat = s.public.is_some_and(|p| p.is_ipv4() && p.ip().to_canonical() != external.ip());
            if double_nat {
                item(Level::Warn, tr("端口映射"), tr!("{method} 映射成功，但上游还有一层 NAT（光猫或运营商），映射可能无效", "method" => method));
            } else {
                item(Level::Good, tr("端口映射"), tr!("{method} 已映射到 {external}", "method" => method, "external" => external));
            }
        }
        PortMapStatus::CarrierNat { method, router_external } => item(
            Level::Bad,
            tr("端口映射"),
            tr!("没用：路由器的外网地址 {router_external} 不是公网地址（运营商级 NAT，{method} 查到的）", "router_external" => router_external, "method" => method),
        ),
        PortMapStatus::Unavailable => item(
            if no_nat { Level::Info } else { Level::Warn },
            tr("端口映射"),
            if no_nat { tr("不需要").into() } else { tr("路由器不支持或没开 UPnP / NAT-PMP / PCP").into() },
        ),
    }

    // 直连
    if !s.p2p {
        item(Level::Info, tr("P2P 直连"), tr("已关闭").into());
    } else if s.punched + s.punching + s.failed == 0 {
        item(Level::Info, tr("P2P 直连"), tr("同频道还没有能直连的人").into());
    } else {
        item(
            if s.failed == 0 { Level::Good } else { Level::Warn },
            tr("P2P 直连"),
            tr!("已打通 {0} · 打洞中 {1} · 打不通 {2}", "0" => s.punched, "1" => s.punching, "2" => s.failed),
        );
    }

    // 建议
    let a = &mut r.advice;
    if udp_blocked {
        a.push(tr("UDP 被封锁（常见于公司、学校网络或防火墙），语音已改走 TCP，能用但延迟高一些、卡顿时恢复慢。换个网络或请管理员放行 UDP 可以改善。").into());
    } else if s.ever_pong && !s.udp_ok {
        a.push(tr("UDP 时断时续，暂时走 TCP。可能是 Wi-Fi 信号差或网络拥堵。").into());
    }
    if s.server_loss.is_some_and(|p| p > 5) {
        a.push(tr("到服务器丢包较多，声音会断断续续。用网线代替 Wi-Fi、靠近路由器，或者关掉正在下载 / 看视频的设备。").into());
    } else if s.server_loss.is_some_and(|p| p > 1) {
        a.push(tr("有少量丢包，一般听不出来；如果偶尔卡顿，优先检查 Wi-Fi。").into());
    }
    if s.server_rtt.is_some_and(|ms| ms >= 200) {
        a.push(tr("到服务器延迟很高，可能是服务器离你太远或线路绕路。能直连的队友不受影响。").into());
    }
    if matches!(s.portmap, PortMapStatus::CarrierNat { .. }) || double_nat {
        a.push(tr("你在运营商级 NAT 或多层 NAT 后面，和别人打洞可能失败（失败会自动走服务器，不影响使用）。可以打电话给运营商申请公网 IP，或者在光猫里开启 IPv6。").into());
    } else if matches!(s.portmap, PortMapStatus::Unavailable) && !no_nat && (symmetric || (s.nat.is_none() && port_changed)) {
        a.push(tr("在路由器管理页面里打开 UPnP，可以明显提高和队友直连的成功率。").into());
    }
    if s.p2p && s.failed > 0 {
        a.push(tr!("和 {0} 人打不通直连，他们的声音经服务器或队友中转，延迟稍高但不影响使用。", "0" => s.failed));
    }
    if !s.p2p {
        a.push(tr("P2P 直连关着：所有声音都经服务器中转。打开后和队友的延迟一般会更低。").into());
    }
    if a.is_empty() && settled && s.udp_ok {
        a.push(tr("网络状况良好 ✓").into());
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Snapshot {
        Snapshot {
            age_secs: 30,
            udp_ok: true,
            ever_pong: true,
            server_rtt: Some(40),
            server_loss: Some(0),
            public: Some("1.2.3.4:50000".parse().unwrap()),
            lan: vec!["192.168.0.5:50000".parse().unwrap()],
            local_port: 50000,
            portmap: PortMapStatus::Mapped { method: "UPnP", external: "1.2.3.4:50000".parse().unwrap() },
            p2p: true,
            punched: 2,
            punching: 0,
            failed: 0,
            nat: None,
            probe: ProbeState::Ok(7879),
        }
    }

    #[test]
    fn probe_port_status() {
        let mut s = base();
        assert_eq!(level(&analyze(&s), "NAT 探测端口"), Level::Good);
        s.probe = ProbeState::NoReply(7879);
        let r = analyze(&s);
        assert_eq!(level(&r, "NAT 探测端口"), Level::Warn);
        assert!(r.items.iter().any(|i| i.value.contains("安全组")));
    }

    #[test]
    fn measured_nat_type_shown() {
        let mut s = base();
        s.nat = Some(voc_proto::NatInfo { kind: voc_proto::NAT_CONE, port: 50000, step: 0 });
        assert_eq!(level(&analyze(&s), "NAT"), Level::Good);
        s.nat = Some(voc_proto::NatInfo { kind: voc_proto::NAT_SYM_RANDOM, port: 50000, step: 0 });
        s.portmap = PortMapStatus::Unavailable;
        let r = analyze(&s);
        assert_eq!(level(&r, "NAT"), Level::Bad);
        assert!(r.advice.iter().any(|a| a.contains("UPnP")));
    }

    fn level(r: &Report, label: &str) -> Level {
        r.items.iter().find(|i| i.label == label).unwrap().level
    }

    #[test]
    fn healthy_network() {
        let r = analyze(&base());
        assert!(r.items.iter().all(|i| matches!(i.level, Level::Good | Level::Info)), "{:?}", r.items);
        assert_eq!(r.advice, vec!["网络状况良好 ✓".to_string()]);
    }

    #[test]
    fn udp_blocked() {
        let mut s = base();
        (s.udp_ok, s.ever_pong, s.server_rtt, s.server_loss, s.public) = (false, false, None, None, None);
        let r = analyze(&s);
        assert_eq!(level(&r, "UDP"), Level::Bad);
        assert!(r.advice[0].contains("UDP 被封锁"));
        // 刚连上时还不下结论
        s.age_secs = 1;
        assert_eq!(level(&analyze(&s), "UDP"), Level::Pending);
    }

    #[test]
    fn carrier_and_double_nat() {
        let mut s = base();
        s.portmap = PortMapStatus::CarrierNat { method: "NAT-PMP", router_external: "100.70.1.2".parse().unwrap() };
        let r = analyze(&s);
        assert_eq!(level(&r, "端口映射"), Level::Bad);
        assert!(r.advice.iter().any(|a| a.contains("运营商级 NAT")));
        // 映射出的地址和服务器看到的不一样 = 多层 NAT
        s.portmap = PortMapStatus::Mapped { method: "UPnP", external: "5.6.7.8:50000".parse().unwrap() };
        assert_eq!(level(&analyze(&s), "端口映射"), Level::Warn);
    }

    #[test]
    fn port_changing_nat_without_upnp() {
        let mut s = base();
        s.public = Some("1.2.3.4:61000".parse().unwrap());
        s.portmap = PortMapStatus::Unavailable;
        (s.punched, s.failed) = (1, 1);
        let r = analyze(&s);
        assert_eq!(level(&r, "NAT"), Level::Warn);
        assert!(r.advice.iter().any(|a| a.contains("UPnP")));
        assert!(r.advice.iter().any(|a| a.contains("1 人打不通")));
    }

    #[test]
    fn diagnostics_portmap_text_has_no_ip() {
        let mut s = base();
        let r = analyze(&s);
        let it = r.items.iter().find(|i| i.label == "端口映射").unwrap();
        assert!(it.value.contains("1.2.3.4"), "self-check shows the address to the user");
        assert_eq!(portmap_text_without_ip(&s.portmap, it), "UPnP 已映射");
        s.portmap = PortMapStatus::CarrierNat { method: "PCP", router_external: "100.70.1.2".parse().unwrap() };
        let r = analyze(&s);
        let it = r.items.iter().find(|i| i.label == "端口映射").unwrap();
        let t = portmap_text_without_ip(&s.portmap, it);
        assert!(!t.contains("100.70") && t.contains("运营商级 NAT"), "{t}");
        s.portmap = PortMapStatus::Unavailable;
        s.public = Some("1.2.3.4:61000".parse().unwrap());
        let r = analyze(&s);
        let it = r.items.iter().find(|i| i.label == "端口映射").unwrap();
        assert_eq!(portmap_text_without_ip(&s.portmap, it), "路由器不支持或没开 UPnP / NAT-PMP / PCP");
    }

    #[test]
    fn no_nat_and_lossy() {
        let mut s = base();
        s.lan = vec!["1.2.3.4:50000".parse().unwrap()];
        s.portmap = PortMapStatus::Unavailable;
        s.server_loss = Some(9);
        let r = analyze(&s);
        assert_eq!(level(&r, "NAT"), Level::Good);
        assert_eq!(level(&r, "端口映射"), Level::Info);
        assert_eq!(level(&r, "到服务器丢包"), Level::Bad);
        assert!(r.advice.iter().any(|a| a.contains("网线")));
    }
}
