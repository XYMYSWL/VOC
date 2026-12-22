//! 手机版会话的端到端测试（第 100 项）：两个手机会话登录本机的测试服务器，进同一个频道，
//! 互相看到对方，发一条端到端加密的频道消息和一条私聊，一个共享屏幕（推假的编码帧）、另一个看。不开麦克风和扬声器（VOC_TEST_NO_AUDIO）。
//! 要用到工作区编出来的 voc-server（target/debug/voc-server.exe）；没有就跳过。

use serde_json::Value;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use voc_mobile::chats::Key;
use voc_mobile::session::{self, Cmd, Handle};

struct Server {
    child: Child,
    port: u16,
    codes: PathBuf,
    exe: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = std::fs::remove_file(&self.codes);
    }
}

fn server_exe() -> Option<PathBuf> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let name = if cfg!(windows) { "voc-server.exe" } else { "voc-server" };
    let target = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| root.join("target"));
    ["debug", "release"].iter().map(|p| target.join(p).join(name)).find(|p| p.exists())
}

fn start_server(tag: &str) -> Option<Server> {
    let exe = server_exe()?;
    let codes = std::env::temp_dir().join(format!("voc-mobile-test-{tag}-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&codes);
    for _ in 0..10 {
        let port = {
            let t = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            t.local_addr().unwrap().port()
        };
        if std::net::UdpSocket::bind(("127.0.0.1", port)).is_err() {
            continue;
        }
        let mut child = Command::new(&exe)
            .args(["--bind", &format!("127.0.0.1:{port}"), "--codes"])
            .arg(&codes)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(5) {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                std::thread::sleep(Duration::from_millis(300));
                if child.try_wait().ok().flatten().is_none() {
                    return Some(Server { child, port, codes, exe });
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
    }
    panic!("test server did not start");
}

impl Server {
    /// 停掉再在同一个端口开（模拟服务器重启 / 断线）
    fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
    fn start_again(&mut self) {
        self.child = Command::new(&self.exe)
            .args(["--bind", &format!("127.0.0.1:{}", self.port), "--codes"])
            .arg(&self.codes)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
    }
    fn gen_codes(&self, n: usize) -> Vec<String> {
        let out = Command::new(&self.exe).args(["gen-code", "-n", &n.to_string(), "--note", "mobile-test", "--codes"]).arg(&self.codes).output().unwrap();
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.starts_with("KH-")).map(String::from).collect()
    }
}

/// 手机端的「在看谁 / 在共享」是整个进程共用的（一个 App 只有一个会话）：测试一个一个跑，免得一个退出登录清掉另一个的观看
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn snap(h: &Handle) -> Value {
    // 刚启动、第一份快照还没出来：等一下
    let t = Instant::now();
    loop {
        let s = h.snapshot_since(u64::MAX).unwrap();
        if !s.is_empty() {
            return serde_json::from_str(&s).unwrap();
        }
        assert!(t.elapsed() < Duration::from_secs(15), "no snapshot after start");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// 等到 f 成立（最多 15 秒）
fn wait(what: &str, f: impl FnMut() -> bool) {
    wait_on(&[], what, f)
}

/// 同 wait；等不到时把这几台手机的聊天、成员打印出来，看得出卡在哪
fn wait_on(hs: &[&Handle], what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        if t.elapsed() >= Duration::from_secs(15) {
            for (i, h) in hs.iter().enumerate() {
                let s = snap(h);
                eprintln!("phone {i}: screen={} error={} users={}\nroom={:#}\nchat={:#}", s["screen"], s["error"], s["users"], s["room"], s["chat"]);
            }
            panic!("timed out waiting for {what}");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn two_phones_login_join_and_chat() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("VOC_TEST_NO_AUDIO", "1");
    std::env::set_var("VOC_NO_LOG", "1");
    let Some(srv) = start_server("chat") else {
        eprintln!("skip: voc-server not built");
        return;
    };
    let codes = srv.gen_codes(2);
    assert_eq!(codes.len(), 2);
    let addr = format!("127.0.0.1:{}", srv.port);
    let base = std::env::temp_dir().join(format!("voc-mobile-test-dirs-{}", std::process::id()));
    let a = session::start(base.join("a"), "zh");
    let b = session::start(base.join("b"), "zh");

    for (h, name, code) in [(&a, "手机甲", &codes[0]), (&b, "手机乙", &codes[1])] {
        h.cmd(Cmd::Login { server: addr.clone(), name: name.into(), code: code.clone(), takeover: false }).unwrap();
    }
    wait("both signed in", || [&a, &b].iter().all(|h| {
        let s = snap(h);
        s["screen"] == "main" && s["me"].as_u64().unwrap_or(0) > 0 && !s["channels"].as_array().unwrap().is_empty()
    }));
    let ch = snap(&a)["channels"][0]["id"].as_u64().unwrap() as u32;
    let (ida, idb) = (snap(&a)["me"].as_u64().unwrap(), snap(&b)["me"].as_u64().unwrap());
    a.cmd(Cmd::Join { channel: ch }).unwrap();
    b.cmd(Cmd::Join { channel: ch }).unwrap();
    wait("both in the channel", || {
        let s = snap(&a);
        let users = s["users"].as_array().unwrap();
        [ida, idb].iter().all(|id| users.iter().any(|u| u["id"].as_u64() == Some(*id) && u["channel"].as_u64() == Some(ch as u64)))
    });
    // 名字：对方看到的是端到端收到的昵称
    wait("names", || snap(&b)["users"].as_array().unwrap().iter().any(|u| u["name"] == "手机甲"));

    // 线路（第 104 项）：同频道的人有线路信息；手动选的会记住；P2P / 中转 / 共享只走 P2P 开关
    let route_of = |h: &Handle, id: u64| snap(h)["users"].as_array().unwrap().iter().find(|u| u["id"].as_u64() == Some(id)).map(|u| u["route"].clone()).unwrap();
    wait("route info", || route_of(&b, ida).is_object());
    assert!(["direct", "via", "punching", "server"].contains(&route_of(&b, ida)["now"].as_str().unwrap()));
    b.cmd(Cmd::SetRoute { user: ida as u32, voice: "server".into(), video: "direct".into(), hide_ip: false }).unwrap();
    assert_eq!(route_of(&b, ida)["voice"], "server");
    assert_eq!(route_of(&b, ida)["video"], "direct");
    b.cmd(Cmd::SetRoute { user: ida as u32, voice: "auto".into(), video: "auto".into(), hide_ip: false }).unwrap();
    assert_eq!(route_of(&b, ida)["voice"], "auto");
    assert_eq!(snap(&b)["p2p"], true);
    assert_eq!(snap(&b)["relay"], false, "phones don't relay by default");
    b.cmd(Cmd::SetShareP2pOnly { on: true }).unwrap();
    assert_eq!(snap(&b)["share_p2p_only"], true);
    b.cmd(Cmd::SetShareP2pOnly { on: false }).unwrap();

    // 频道消息：加密通道建立前会报「还没准备好」，重试到能发
    wait("channel chat sent", || a.cmd(Cmd::Chat { text: "你好，乙".into(), reply: None, all: false }).is_ok());
    wait("channel chat received", || snap(&b)["room"].as_array().unwrap().iter().any(|l| l["text"] == "你好，乙" && l["from"] == "手机甲" && l["mine"] == false));

    // 私聊
    wait("dm sent", || b.cmd(Cmd::Dm { to: ida as u32, text: "收到".into(), reply: None }).is_ok());
    wait("dm received", || {
        snap(&a)["dms"].as_array().unwrap().iter().any(|d| d["peer"].as_u64() == Some(idb) && d["unread"] == 1 && d["lines"][0]["text"] == "收到")
    });
    a.cmd(Cmd::ReadDm { peer: idb as u32 }).unwrap();
    assert_eq!(snap(&a)["dms"][0]["unread"], 0);

    // 屏幕共享：甲推编好的帧（假的 H.264），乙看，取出来的应该一字不差（经过端到端加密、切片、冗余、转发）
    a.cmd(Cmd::ShareStart { camera: false, height: 720, fps: 30, bps: 2_000_000, audio: true }).unwrap();
    wait("sharing visible", || snap(&b)["users"].as_array().unwrap().iter().any(|u| u["id"].as_u64() == Some(ida) && u["sharing"] == true));
    assert_eq!(snap(&a)["my_share"], "screen");
    b.cmd(Cmd::Watch { user: ida as u32, on: true }).unwrap();
    assert!(snap(&b)["watching"].as_array().unwrap().iter().any(|x| x.as_u64() == Some(ida)));
    let frame: Vec<u8> = [0u8, 0, 0, 1, 0x67].iter().copied().chain((0..3000u32).map(|i| (i * 7 % 251) as u8)).collect();
    let mut buf = vec![0u8; 64 * 1024];
    let t = Instant::now();
    let got = loop {
        assert!(t.elapsed() < Duration::from_secs(15), "no video frame arrived");
        let key = voc_mobile::voc_share_key_requested();
        unsafe { voc_mobile::voc_share_push(frame.as_ptr(), frame.len(), key, voc_proto::udp::CODEC_H264, 1280, 720) };
        let n = unsafe { voc_mobile::voc_video_pull(ida as u32, buf.as_mut_ptr(), buf.len(), 50) };
        if n > 0 {
            break buf[..n as usize].to_vec();
        }
    };
    assert_eq!(got, frame);
    assert_eq!(voc_mobile::voc_video_meta(ida as u32) >> 48, voc_proto::udp::CODEC_H264 as u64);
    assert!(voc_mobile::voc_share_target_bps() > 0);

    // 共享声音（第 106 项）：甲推 44.1 kHz 的手机声音，乙（在看）收到、解出来的是 48 kHz 立体声、有声音
    let prefix = base.join("share-audio");
    std::fs::create_dir_all(&base).unwrap();
    std::env::set_var("VOC_TEST_DUMP_STREAM", &prefix);
    let dump = base.join("share-audio-share.pcm");
    let tone: Vec<i16> = (0..441).flat_map(|i| {
        let v = ((i as f32 * 440.0 * std::f32::consts::TAU / 44_100.0).sin() * 12_000.0) as i16;
        [v, v]
    }).collect();
    let t = Instant::now();
    while std::fs::metadata(&dump).map(|m| m.len()).unwrap_or(0) < 48_000 * 4 / 2 {
        assert!(t.elapsed() < Duration::from_secs(15), "no share audio arrived");
        unsafe { voc_mobile::voc_share_audio_push(tone.as_ptr(), tone.len(), 2, 44_100) };
        std::thread::sleep(Duration::from_millis(10));
    }
    std::env::remove_var("VOC_TEST_DUMP_STREAM");
    let pcm: Vec<i16> = std::fs::read(&dump).unwrap().chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    let rms = (pcm.iter().map(|&x| (x as f64).powi(2)).sum::<f64>() / pcm.len() as f64).sqrt();
    assert!(rms > 2_000.0, "share audio too quiet: {rms}");
    b.cmd(Cmd::Watch { user: ida as u32, on: false }).unwrap();
    assert_eq!(unsafe { voc_mobile::voc_video_pull(ida as u32, buf.as_mut_ptr(), buf.len(), 0) }, -1);
    a.cmd(Cmd::ShareStop).unwrap();
    wait("share stopped", || snap(&b)["users"].as_array().unwrap().iter().any(|u| u["id"].as_u64() == Some(ida) && u["sharing"] == false));

    // 闭麦会告诉服务器，对方看得到
    a.cmd(Cmd::Mute { on: true }).unwrap();
    wait("mute visible", || snap(&b)["users"].as_array().unwrap().iter().any(|u| u["id"].as_u64() == Some(ida) && u["muted"] == true));

    // 离开频道、退出登录
    a.cmd(Cmd::Leave).unwrap();
    wait("left", || snap(&b)["users"].as_array().unwrap().iter().any(|u| u["id"].as_u64() == Some(ida) && u["channel"].is_null()));
    a.cmd(Cmd::Logout).unwrap();
    wait("logged out", || snap(&a)["screen"] == "login");
    let _ = std::fs::remove_dir_all(&base);
}

/// 第 103 项：甲从「电脑」换到「手机」（同一个授权码、新的加密身份），乙那边暂停加密通信、标出 changed；
/// 乙在手机上点「信任」后恢复；甲再换回原来的设备，乙不再暂停（记住了两个身份）。
#[test]
fn switching_devices_needs_trust_once() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("VOC_TEST_NO_AUDIO", "1");
    std::env::set_var("VOC_NO_LOG", "1");
    let Some(srv) = start_server("trust") else {
        eprintln!("skip: voc-server not built");
        return;
    };
    let codes = srv.gen_codes(2);
    let addr = format!("127.0.0.1:{}", srv.port);
    let base = std::env::temp_dir().join(format!("voc-mobile-trust-dirs-{}", std::process::id()));
    let b = session::start(base.join("b"), "zh");
    b.cmd(Cmd::Login { server: addr.clone(), name: "乙".into(), code: codes[1].clone(), takeover: false }).unwrap();
    wait("b signed in", || snap(&b)["screen"] == "main" && !snap(&b)["channels"].as_array().unwrap().is_empty());
    let ch = snap(&b)["channels"][0]["id"].as_u64().unwrap() as u32;
    b.cmd(Cmd::Join { channel: ch }).unwrap();

    // 甲用某台设备登录、进频道、发一条消息（乙记住这个身份）；返回甲在乙那边的编号
    let sign_in = |dir: &str| -> (Handle, u64) {
        let a = session::start(base.join(dir), "zh");
        a.cmd(Cmd::Login { server: addr.clone(), name: "甲".into(), code: codes[0].clone(), takeover: true }).unwrap();
        wait("a signed in", || snap(&a)["screen"] == "main" && snap(&a)["me"].as_u64().unwrap_or(0) > 0);
        let id = snap(&a)["me"].as_u64().unwrap();
        a.cmd(Cmd::Join { channel: ch }).unwrap();
        wait("b sees a", || snap(&b)["users"].as_array().unwrap().iter().any(|u| u["id"].as_u64() == Some(id) && u["channel"].as_u64() == Some(ch as u64) && u["name"] == "甲"));
        (a, id)
    };
    // 加密通道刚（重新）建立时也只发一次，必须到（第 108-1 项）
    let chat_arrives = |a: &Handle, text: &str| {
        a.cmd(Cmd::Chat { text: text.into(), reply: None, all: false }).unwrap();
        wait(text, || snap(&b)["room"].as_array().unwrap().iter().any(|l| l["text"] == text && l["from"] == "甲"));
    };
    let changed = |id: u64| snap(&b)["users"].as_array().unwrap().iter().any(|u| u["id"].as_u64() == Some(id) && u["changed"] == true);
    let sign_out = |a: Handle| {
        a.cmd(Cmd::Logout).unwrap();
        wait("a signed out", || snap(&a)["screen"] == "login");
    };

    // 「电脑」：第一次见，自动记住
    let (pc, id) = sign_in("pc");
    chat_arrives(&pc, "从电脑发的");
    assert!(!changed(id));
    sign_out(pc);

    // 换到「手机」：新身份，乙那边暂停，安全码给出来
    let (phone, id) = sign_in("phone");
    wait("b flags the new identity", || changed(id));
    let u = snap(&b)["users"].as_array().unwrap().iter().find(|u| u["id"].as_u64() == Some(id)).cloned().unwrap();
    assert_eq!(u["safety"].as_str().unwrap().len(), 30 + 5, "safety code shown");
    assert!(!snap(&b)["my_safety"].as_str().unwrap().is_empty());
    phone.cmd(Cmd::Chat { text: "暂停时发的".into(), reply: None, all: false }).unwrap();
    let seen = |text: &str| snap(&b)["room"].as_array().unwrap().iter().any(|l| l["text"] == text);
    std::thread::sleep(Duration::from_millis(500));
    assert!(!seen("暂停时发的"), "nothing decrypted while paused");
    b.cmd(Cmd::Trust { user: id as u32 }).unwrap();
    assert!(!changed(id));
    chat_arrives(&phone, "从手机发的");
    sign_out(phone);

    // 换回「电脑」：两个身份都记住了，不再暂停
    let (pc, id) = sign_in("pc");
    chat_arrives(&pc, "又从电脑发的");
    assert!(!changed(id), "a device trusted before is still trusted");
    assert!(seen("暂停时发的"), "kept while paused, shown after the identity is trusted");
    sign_out(pc);
    let _ = std::fs::remove_dir_all(&base);
}

/// 第 108-1 项：刚进频道就双向连着发，一条不丢、一条不重、顺序不变；退出再登录后立即发的第一条也要到
#[test]
fn first_messages_are_not_lost() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("VOC_TEST_NO_AUDIO", "1");
    std::env::set_var("VOC_NO_LOG", "1");
    let Some(srv) = start_server("first") else {
        eprintln!("skip: voc-server not built");
        return;
    };
    let codes = srv.gen_codes(2);
    let addr = format!("127.0.0.1:{}", srv.port);
    let base = std::env::temp_dir().join(format!("voc-mobile-first-dirs-{}", std::process::id()));
    let texts = |h: &Handle| -> Vec<String> { snap(h)["room"].as_array().unwrap().iter().filter(|l| l["mine"] == false && l["kind"] == "user").map(|l| l["text"].as_str().unwrap_or("").to_string()).collect() };
    let a = session::start(base.join("a"), "zh");
    let mut b = session::start(base.join("b"), "zh");
    let login = |h: &Handle, name: &str, code: &str| h.cmd(Cmd::Login { server: addr.clone(), name: name.into(), code: code.into(), takeover: true }).unwrap();
    // 连上就进频道
    let join = |h: &Handle| {
        wait("channel list", || !snap(h)["channels"].as_array().unwrap().is_empty());
        let ch = snap(h)["channels"][0]["id"].as_u64().unwrap() as u32;
        h.cmd(Cmd::Join { channel: ch }).unwrap();
    };
    // 进频道之前发会被拒绝；被接受的那一刻起就必须送到
    let send_now = |h: &Handle, text: String| {
        let t = Instant::now();
        while let Err(e) = h.cmd(Cmd::Chat { text: text.clone(), reply: None, all: false }) {
            assert!(t.elapsed() < Duration::from_secs(15), "chat never accepted: {e} (screen {}, error {})", snap(h)["screen"], snap(h)["error"]);
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    login(&a, "甲", &codes[0]);
    wait("a signed in", || snap(&a)["screen"] == "main" && !snap(&a)["users"].as_array().unwrap().is_empty());
    login(&b, "乙", &codes[1]);
    join(&a);
    join(&b);
    // 「本频道」只发给那时已经在频道里的人：互相看得到对方进来了再开始
    let sees = |h: &Handle, name: &str| snap(h)["users"].as_array().unwrap().iter().any(|u| u["name"] == name && u["channel"].is_u64());
    wait_on(&[&a, &b], "both in the channel", || sees(&b, "甲") && sees(&a, "乙"));
    for k in 1..=8 {
        send_now(&a, format!("甲 {k}"));
        send_now(&b, format!("乙 {k}"));
    }
    let want = |n: &str| (1..=8).map(|k| format!("{n} {k}")).collect::<Vec<_>>();
    wait_on(&[&a, &b], "all of the first messages", || texts(&a).len() >= 8 && texts(&b).len() >= 8);
    assert_eq!((texts(&a), texts(&b)), (want("乙"), want("甲")));

    // 新会话立即发第一条，连做 5 次
    for k in 1..=5 {
        b.cmd(Cmd::Logout).unwrap();
        wait("a sees b leave", || snap(&a)["users"].as_array().unwrap().len() == 1);
        b = session::start(base.join("b"), "zh");
        login(&b, "乙", &codes[1]);
        join(&b);
        send_now(&b, format!("重连 {k}"));
        wait("first message of a new session", || texts(&a).last().map(String::as_str) == Some(format!("重连 {k}").as_str()));
        assert_eq!(texts(&a).len(), 8 + k);
        assert!(!snap(&b)["room"].as_array().unwrap().iter().any(|l| l["text"].as_str().is_some_and(|t| t.contains("没有送到"))));
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// 第 104 项（手机聊天补齐）：回复、编辑、表情回应、投票、/roll、撤回、发图片，两个手机会话之间端到端走一遍
#[test]
fn chat_features_between_phones() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("VOC_TEST_NO_AUDIO", "1");
    std::env::set_var("VOC_NO_LOG", "1");
    let Some(srv) = start_server("chatx") else {
        eprintln!("skip: voc-server not built");
        return;
    };
    let codes = srv.gen_codes(2);
    let addr = format!("127.0.0.1:{}", srv.port);
    let base = std::env::temp_dir().join(format!("voc-mobile-chatx-dirs-{}", std::process::id()));
    let a = session::start(base.join("a"), "zh");
    let b = session::start(base.join("b"), "zh");
    for (h, name, code) in [(&a, "甲", &codes[0]), (&b, "乙", &codes[1])] {
        h.cmd(Cmd::Login { server: addr.clone(), name: name.into(), code: code.clone(), takeover: false }).unwrap();
    }
    wait_on(&[&a, &b], "signed in", || [&a, &b].iter().all(|h| snap(h)["screen"] == "main" && !snap(h)["channels"].as_array().unwrap().is_empty()));
    let ch = snap(&a)["channels"][0]["id"].as_u64().unwrap() as u32;
    let idb = snap(&b)["me"].as_u64().unwrap();
    a.cmd(Cmd::Join { channel: ch }).unwrap();
    b.cmd(Cmd::Join { channel: ch }).unwrap();
    // 互相看得到对方在频道里才算数：「本频道」只发给那时已经在频道里的人
    let sees = |h: &Handle, name: &str| snap(h)["users"].as_array().unwrap().iter().any(|u| u["name"] == name && u["channel"] == ch);
    wait_on(&[&a, &b], "both in the channel", || sees(&b, "甲") && sees(&a, "乙"));

    let line = |h: &Handle, pred: &dyn Fn(&Value) -> bool| snap(h)["room"].as_array().unwrap().iter().find(|l| pred(l)).cloned();
    // 和界面一样：从 JSON 里取出来，原样传回去
    let key = |l: &Value| serde_json::from_value::<Key>(l["key"].clone()).unwrap();

    // 第一条：加密通道可能还没建好，也只发一次，必须到，而且带编号（第 108-1 项）
    a.cmd(Cmd::Chat { text: "第一条".into(), reply: None, all: false }).unwrap();
    wait_on(&[&a, &b], "first message", || line(&b, &|l| l["text"] == "第一条" && l["key"].is_array()).is_some());
    let first = key(&line(&b, &|l| l["text"] == "第一条" && l["key"].is_array()).unwrap());

    // 回复
    b.cmd(Cmd::Chat { text: "收到".into(), reply: Some(first), all: false }).unwrap();
    wait_on(&[&a, &b], "reply", || line(&a, &|l| l["text"] == "收到").is_some_and(|l| l["reply"]["name"] == "甲" && l["reply"]["text"] == "第一条"));

    // 编辑
    a.cmd(Cmd::Edit { key: first, text: "第一条（改）".into(), to: None }).unwrap();
    wait_on(&[&a, &b], "edit", || line(&b, &|l| l["text"] == "第一条（改）").is_some_and(|l| l["edited"] == true));

    // 表情回应
    b.cmd(Cmd::React { key: first, emoji: "👍".into(), on: true, to: None }).unwrap();
    wait_on(&[&a, &b], "reaction", || line(&a, &|l| l["text"] == "第一条（改）").is_some_and(|l| l["reactions"][0][0] == "👍" && l["reactions"][0][1][0].as_u64() == Some(idb)));

    // 投票：乙投第 2 项，甲结束
    a.cmd(Cmd::Poll { question: "今晚打哪个".into(), options: vec!["甲图".into(), "乙图".into()], multi: false, to: None, all: false }).unwrap();
    wait_on(&[&a, &b], "poll", || line(&b, &|l| l["poll"]["question"] == "今晚打哪个").is_some());
    let poll = key(&line(&b, &|l| l["poll"]["question"] == "今晚打哪个").unwrap());
    b.cmd(Cmd::Vote { key: poll, choices: vec![1], to: None }).unwrap();
    wait_on(&[&a, &b], "vote", || line(&a, &|l| l["key"][1].as_u64() == Some(poll.1)).is_some_and(|l| l["poll"]["votes"][idb.to_string()][0] == 1));
    a.cmd(Cmd::ClosePoll { key: poll, to: None }).unwrap();
    wait_on(&[&a, &b], "poll closed", || line(&b, &|l| l["key"][1].as_u64() == Some(poll.1)).is_some_and(|l| l["poll"]["closed"] == true));

    // 小命令
    a.cmd(Cmd::Chat { text: "/roll 2d6".into(), reply: None, all: false }).unwrap();
    wait_on(&[&a, &b], "roll", || line(&b, &|l| l["text"].as_str().is_some_and(|t| t.contains("🎲") && t.contains("2d6"))).is_some());
    assert!(a.cmd(Cmd::Chat { text: "/nope".into(), reply: None, all: false }).is_err(), "unknown command is not sent");

    // 撤回
    a.cmd(Cmd::Recall { key: first, to: None }).unwrap();
    wait_on(&[&a, &b], "recall", || line(&b, &|l| l["kind"] == "system" && l["text"].as_str().is_some_and(|t| t.contains("撤回"))).is_some());
    assert!(line(&b, &|l| l["text"] == "第一条（改）").is_none());

    // 图片：原生那边放好的临时文件，发完就删
    let png = {
        let img = image::RgbImage::from_fn(64, 48, |x, y| image::Rgb([x as u8 * 3, y as u8 * 5, 120]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    };
    std::fs::create_dir_all(&base).unwrap();
    let pick = base.join("voc-pick-test.png");
    std::fs::write(&pick, &png).unwrap();
    a.cmd(Cmd::SendImage { path: pick.to_string_lossy().into(), to: None }).unwrap();
    assert!(!pick.exists(), "temporary file removed after reading");
    wait_on(&[&a, &b], "image received", || line(&b, &|l| l["kind"] == "image").is_some_and(|l| l["image"]["state"] == "ready" && l["image"]["width"] == 64));
    let img = key(&line(&b, &|l| l["kind"] == "image").unwrap());
    let got = b.cmd(Cmd::Image { key: img }).unwrap();
    assert_eq!(voc_proto::e2e::unb64(got["b64"].as_str().unwrap()).unwrap(), png, "image bytes match end to end");
    wait_on(&[&a, &b], "sender sees sent", || line(&a, &|l| l["kind"] == "image").is_some_and(|l| l["image"]["state"] == "ready"));

    a.cmd(Cmd::Logout).unwrap();
    b.cmd(Cmd::Logout).unwrap();
    let _ = std::fs::remove_dir_all(&base);
}

/// 第 108-2 / 3 项：设置存不下要说出来；设置文件坏了用备份恢复，坏文件留着，不悄悄变回默认
/// 第 109 项：降噪、灵敏度、每个人的音量——立刻生效，对方重新登录（编号变了）、自己重开 App 后都还在；坏的数值不出错
#[test]
fn sound_settings_are_remembered() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("VOC_TEST_NO_AUDIO", "1");
    std::env::set_var("VOC_NO_LOG", "1");
    let Some(srv) = start_server("sound") else {
        eprintln!("skip: voc-server not built");
        return;
    };
    let codes = srv.gen_codes(2);
    let addr = format!("127.0.0.1:{}", srv.port);
    let base = std::env::temp_dir().join(format!("voc-mobile-sound-dirs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let sign_in = |dir: &str, name: &str, code: &str| -> Handle {
        let h = session::start(base.join(dir), "zh");
        h.cmd(Cmd::Login { server: addr.clone(), name: name.into(), code: code.into(), takeover: true }).unwrap();
        wait("signed in", || snap(&h)["screen"] == "main" && snap(&h)["me"].as_u64().unwrap_or(0) > 0);
        h
    };
    let live = |h: &Handle| serde_json::from_str::<Value>(&h.live()).unwrap();
    let near = |v: &Value, want: [f64; 3]| (0..3).all(|i| (v[i].as_f64().unwrap() - want[i]).abs() < 1e-3);
    let vol_of = |h: &Handle, id: u64| snap(h)["users"].as_array().unwrap().iter().find(|u| u["id"].as_u64() == Some(id)).map(|u| u["vol"].clone());

    let a = sign_in("a", "甲", &codes[0]);
    let b = sign_in("b", "乙", &codes[1]);
    let (ida, idb) = (snap(&a)["me"].as_u64().unwrap(), snap(&b)["me"].as_u64().unwrap());
    wait("a sees b", || vol_of(&a, idb).is_some());

    // 默认：降噪开、自动灵敏度、100%
    let s = snap(&a);
    assert_eq!((&s["denoise"], &s["vad_auto"], &s["vad_db"]), (&Value::Bool(true), &Value::Bool(true), &serde_json::json!(-45.0)));
    assert!(near(&vol_of(&a, idb).unwrap(), [1.0; 3]));

    assert_eq!((&s["lang"], &s["speaker"]), (&Value::String(String::new()), &Value::Bool(true)), "follows the system, loudspeaker");
    a.cmd(Cmd::Lang { code: "ja".into() }).unwrap();
    a.cmd(Cmd::Speaker { on: false }).unwrap();
    a.cmd(Cmd::Denoise { on: false }).unwrap();
    a.cmd(Cmd::Sensitivity { auto: false, db: Some(-30.0), save: true }).unwrap();
    assert_eq!(live(&a)["line_db"], -30.0, "applies at once");
    a.cmd(Cmd::Sensitivity { auto: false, db: Some(500.0), save: true }).unwrap();
    assert_eq!(live(&a)["line_db"], -10.0, "out of range is clamped");
    a.cmd(Cmd::Sensitivity { auto: false, db: Some(-32.0), save: true }).unwrap();
    // 界面发来的 JSON：没写的用默认
    a.cmd(serde_json::from_value(serde_json::json!({"op": "volume", "user": idb, "vol": 0.4})).unwrap()).unwrap();
    a.cmd(Cmd::Volume { user: idb as u32, vol: 9.0, kind: "music".into(), save: false }).unwrap();
    a.cmd(Cmd::Volume { user: idb as u32, vol: f32::NAN, kind: "share".into(), save: true }).unwrap();
    assert!(near(&vol_of(&a, idb).unwrap(), [0.4, 1.0, 2.0]), "{:?}", vol_of(&a, idb));
    assert!(a.cmd(Cmd::Volume { user: ida as u32, vol: 0.5, kind: String::new(), save: true }).is_err(), "not for myself");
    assert!(near(&vol_of(&b, ida).unwrap(), [1.0; 3]), "only on my side");

    // 乙改了名字重新登录：编号变了，音量还在
    drop(b);
    let b = sign_in("b", "乙改名了", &codes[1]);
    let idb2 = snap(&b)["me"].as_u64().unwrap();
    wait("a sees b again", || vol_of(&a, idb2).is_some());
    assert!(near(&vol_of(&a, idb2).unwrap(), [0.4, 1.0, 2.0]));

    // 甲重开 App
    drop(a);
    let a = sign_in("a", "甲", &codes[0]);
    wait("a sees b after restart", || vol_of(&a, idb2).is_some());
    let s = snap(&a);
    assert_eq!((&s["denoise"], &s["vad_auto"], &s["vad_db"]), (&Value::Bool(false), &Value::Bool(false), &serde_json::json!(-32.0)));
    assert_eq!((&s["lang"], &s["speaker"]), (&Value::String("ja".into()), &Value::Bool(false)));
    a.cmd(Cmd::Lang { code: "zh".into() }).unwrap();
    assert_eq!(live(&a)["line_db"], -32.0);
    assert!(near(&vol_of(&a, idb2).unwrap(), [0.4, 1.0, 2.0]));
    // 调回 100% 就不用记了
    for kind in ["voice", "music"] {
        a.cmd(Cmd::Volume { user: idb2 as u32, vol: 1.0, kind: kind.into(), save: true }).unwrap();
    }
    drop(a);
    let file = base.join("a").join("VOC").join("mobile.json");
    let mut j: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(j["volumes"], serde_json::json!({}));

    // 文件里的坏数值：不出错，回到能用的范围
    j["vad_db"] = serde_json::json!(-9999.0);
    std::fs::write(&file, serde_json::to_vec(&j).unwrap()).unwrap();
    let a = session::start(base.join("a"), "zh");
    assert_eq!(snap(&a)["vad_db"], -80.0);
    drop((a, b));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn settings_survive_damage_and_report_failed_saves() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("VOC_TEST_NO_AUDIO", "1");
    std::env::set_var("VOC_NO_LOG", "1");
    let base = std::env::temp_dir().join(format!("voc-mobile-cfg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();

    // 存储路径是个文件：存不进去
    let bad = base.join("not-a-folder");
    std::fs::write(&bad, "x").unwrap();
    let h = session::start(bad, "zh");
    assert!(h.cmd(Cmd::PttMode { on: true }).is_err(), "must not claim it was saved");
    wait("the save error on screen", || snap(&h)["save_error"].is_string());
    assert_eq!(snap(&h)["ptt"], true, "still applies for now");
    drop(h);

    let dir = base.join("ok");
    let h = session::start(dir.clone(), "zh");
    h.cmd(Cmd::PttMode { on: true }).unwrap();
    assert!(snap(&h)["save_error"].is_null());
    let id = snap(&h)["my_safety"].clone();
    drop(h);
    let h = session::start(dir.clone(), "zh"); // 正常启动一次：留下备份
    assert_eq!(snap(&h)["ptt"], true);
    drop(h);

    let file = dir.join("VOC").join("mobile.json");
    let good = std::fs::read(&file).unwrap();
    std::fs::write(&file, &good[..good.len() / 2]).unwrap();
    let h = session::start(dir.clone(), "zh");
    let s = snap(&h);
    assert_eq!((&s["ptt"], &s["my_safety"]), (&Value::Bool(true), &id), "restored from the backup, same identity");
    assert!(s["error"].is_string(), "the user is told");
    assert!(std::fs::read_dir(dir.join("VOC")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains(".broken-")));
    drop(h);
    let _ = std::fs::remove_dir_all(&base);
}

/// 第 110-C-16 条：「本频道」只有频道里的人收得到，「大家」所有人都收得到；未读、主题、头像颜色、谁进来了
#[test]
fn channel_chat_stays_in_the_channel() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("VOC_TEST_NO_AUDIO", "1");
    std::env::set_var("VOC_NO_LOG", "1");
    let Some(srv) = start_server("rooms") else {
        eprintln!("skip: voc-server not built");
        return;
    };
    let codes = srv.gen_codes(3);
    let addr = format!("127.0.0.1:{}", srv.port);
    let base = std::env::temp_dir().join(format!("voc-mobile-rooms-dirs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let hs: Vec<Handle> = ["a", "b", "c"].iter().map(|d| session::start(base.join(d), "zh")).collect();
    for (h, (name, code)) in hs.iter().zip(["甲", "乙", "丙"].iter().zip(&codes)) {
        h.cmd(Cmd::Login { server: addr.clone(), name: name.to_string(), code: code.clone(), takeover: false }).unwrap();
    }
    let (a, b, c) = (&hs[0], &hs[1], &hs[2]);
    let all = [a, b, c];
    let names = |h: &Handle| -> Vec<String> { snap(h)["users"].as_array().unwrap().iter().map(|u| u["name"].as_str().unwrap().to_string()).collect() };
    wait_on(&all, "everyone knows everyone", || all.iter().all(|h| ["甲", "乙", "丙"].iter().all(|n| names(h).iter().any(|x| x == n))));
    assert!(a.cmd(Cmd::Chat { text: "没进频道".into(), reply: None, all: false }).is_err(), "no channel to send to");
    let chans = snap(a)["channels"].as_array().unwrap().iter().map(|c| c["id"].as_u64().unwrap() as u32).collect::<Vec<_>>();
    a.cmd(Cmd::Join { channel: chans[0] }).unwrap();
    wait_on(&all, "a joined", || !snap(a)["users"].as_array().unwrap().iter().find(|u| u["id"] == snap(a)["me"]).unwrap()["channel"].is_null());
    b.cmd(Cmd::Join { channel: chans[0] }).unwrap();

    let has = |h: &Handle, place: &str, text: &str| snap(h)[place].as_array().unwrap().iter().any(|l| l["text"] == text);
    wait_on(&all, "a is told that b came in", || has(a, "room", "乙 进来了"));
    assert!(!has(b, "room", "甲 进来了"), "people already there are not announced");

    wait_on(&all, "channel message", || a.cmd(Cmd::Chat { text: "只给频道".into(), reply: None, all: false }).is_ok());
    wait_on(&all, "b gets it", || has(b, "room", "只给频道"));
    // 大家：没进频道的丙也能发、能收
    c.cmd(Cmd::Chat { text: "给大家".into(), reply: None, all: true }).unwrap();
    wait_on(&all, "everyone gets it", || [a, b].iter().all(|h| has(h, "chat", "给大家")));
    assert!(!has(a, "room", "给大家") && !has(b, "chat", "只给频道"));
    assert!(!snap(c).to_string().contains("只给频道"), "outside the channel: not delivered at all");
    assert!(snap(c)["room"].as_array().unwrap().is_empty());
    let unread = |h: &Handle| (snap(h)["unread_room"].as_u64().unwrap(), snap(h)["unread_all"].as_u64().unwrap());
    assert_eq!(unread(b), (1, 1));
    b.cmd(Cmd::ReadChat { all: false }).unwrap();
    assert_eq!(unread(b), (0, 1));
    b.cmd(Cmd::ReadChat { all: true }).unwrap();
    assert_eq!((unread(b), unread(c)), ((0, 0), (0, 0)), "my own message is not unread");

    // 在「大家」里回应丙的消息：按编号找得到在哪段聊天
    let key = |h: &Handle, place: &str, text: &str| {
        let s = snap(h);
        let l = s[place].as_array().unwrap().iter().find(|l| l["text"] == text).cloned().unwrap();
        serde_json::from_value::<Key>(l["key"].clone()).unwrap()
    };
    a.cmd(Cmd::React { key: key(a, "chat", "给大家"), emoji: "👍".into(), on: true, to: None }).unwrap();
    wait_on(&all, "reaction in everyone", || snap(c)["chat"].as_array().unwrap().iter().any(|l| l["text"] == "给大家" && l["reactions"][0][0] == "👍"));

    // 乙走了：甲看到一行提示，还能撤回发给他的那条
    b.cmd(Cmd::Leave).unwrap();
    wait_on(&all, "a is told that b left", || has(a, "room", "乙 走了"));
    a.cmd(Cmd::Recall { key: key(a, "room", "只给频道"), to: None }).unwrap();
    b.cmd(Cmd::Join { channel: chans[0] }).unwrap();
    wait_on(&all, "recalled for someone who left", || has(b, "room", "甲 撤回了一条消息"));
    assert!(!has(b, "room", "只给频道"));

    // 头像颜色：同一个频道里不重复；三个人在每台手机上都有颜色
    let hue = |h: &Handle, n: &str| snap(h)["users"].as_array().unwrap().iter().find(|u| u["name"] == n).unwrap()["hue"].as_u64().unwrap();
    assert_ne!(hue(a, "甲"), hue(a, "乙"));

    // 主题：默认黑白、跟系统；选过的重开还在；乱写的回到默认
    assert_eq!((snap(a)["theme"].clone(), snap(a)["mode"].clone()), (serde_json::json!(2), serde_json::json!(0)));
    a.cmd(Cmd::Theme { id: 7, mode: 2 }).unwrap();
    b.cmd(Cmd::Theme { id: 99, mode: 9 }).unwrap();
    assert_eq!((snap(b)["theme"].clone(), snap(b)["mode"].clone()), (serde_json::json!(2), serde_json::json!(2)));
    drop(hs);
    let a = session::start(base.join("a"), "zh");
    assert_eq!((snap(&a)["theme"].clone(), snap(&a)["mode"].clone()), (serde_json::json!(7), serde_json::json!(2)));
    drop(a);
    let _ = std::fs::remove_dir_all(&base);
}

/// 第 110-C-15 条：断线时频道和人照旧显示，连上后自动回到原来的频道；断线时点了离开就不再回去
#[test]
fn the_screen_stays_while_reconnecting() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("VOC_TEST_NO_AUDIO", "1");
    std::env::set_var("VOC_NO_LOG", "1");
    let Some(mut srv) = start_server("again") else {
        eprintln!("skip: voc-server not built");
        return;
    };
    let codes = srv.gen_codes(1);
    let base = std::env::temp_dir().join(format!("voc-mobile-again-dirs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let a = session::start(base.join("a"), "zh");
    a.cmd(Cmd::Login { server: format!("127.0.0.1:{}", srv.port), name: "甲".into(), code: codes[0].clone(), takeover: false }).unwrap();
    wait("signed in", || snap(&a)["screen"] == "main" && !snap(&a)["channels"].as_array().unwrap().is_empty());
    let ch = snap(&a)["channels"][0]["id"].as_u64().unwrap();
    a.cmd(Cmd::Join { channel: ch as u32 }).unwrap();
    let mine = || {
        let s = snap(&a);
        s["users"].as_array().unwrap().iter().find(|u| u["id"] == s["me"]).and_then(|u| u["channel"].as_u64())
    };
    wait("in the channel", || mine() == Some(ch));
    for leave in [false, true] {
        srv.stop();
        wait("connection lost", || snap(&a)["screen"] == "reconnecting");
        assert_eq!(mine(), Some(ch), "still shown in the channel");
        assert!(!snap(&a)["channels"].as_array().unwrap().is_empty() && !snap(&a)["server_name"].as_str().unwrap().is_empty());
        if leave {
            a.cmd(Cmd::Leave).unwrap();
            assert_eq!(mine(), None);
        }
        srv.start_again();
        wait("connected again", || snap(&a)["screen"] == "main");
        if !leave {
            assert_eq!(mine(), Some(ch), "never shown outside the channel in between");
            assert!(snap(&a)["room"].as_array().unwrap().iter().any(|l| l["text"] == "已重新连接"));
        } else {
            std::thread::sleep(Duration::from_millis(400));
            assert_eq!(mine(), None, "does not go back after leaving");
        }
    }
    a.cmd(Cmd::Logout).unwrap();
    drop(a);
    let _ = std::fs::remove_dir_all(&base);
}
