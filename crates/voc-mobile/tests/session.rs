//! 手机版会话的端到端测试（第 100 项）：两个手机会话登录本机的测试服务器，进同一个频道，
//! 互相看到对方，发一条端到端加密的频道消息和一条私聊。不开麦克风和扬声器（VOC_TEST_NO_AUDIO）。
//! 要用到工作区编出来的 voc-server（target/debug/voc-server.exe）；没有就跳过。

use serde_json::Value;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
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

fn start_server() -> Option<Server> {
    let exe = server_exe()?;
    let codes = std::env::temp_dir().join(format!("voc-mobile-test-{}.json", std::process::id()));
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
    fn gen_codes(&self, n: usize) -> Vec<String> {
        let out = Command::new(&self.exe).args(["gen-code", "-n", &n.to_string(), "--note", "mobile-test", "--codes"]).arg(&self.codes).output().unwrap();
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.starts_with("KH-")).map(String::from).collect()
    }
}

fn snap(h: &Handle) -> Value {
    serde_json::from_str(&h.snapshot_since(u64::MAX).unwrap()).unwrap()
}

/// 等到 f 成立（最多 15 秒）
fn wait(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(15), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn two_phones_login_join_and_chat() {
    std::env::set_var("VOC_TEST_NO_AUDIO", "1");
    std::env::set_var("VOC_NO_LOG", "1");
    let Some(srv) = start_server() else {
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

    // 频道消息：加密通道建立前会报「还没准备好」，重试到能发
    wait("channel chat sent", || a.cmd(Cmd::Chat { text: "你好，乙".into() }).is_ok());
    wait("channel chat received", || snap(&b)["chat"].as_array().unwrap().iter().any(|l| l["text"] == "你好，乙" && l["from"] == "手机甲" && l["mine"] == false));

    // 私聊
    wait("dm sent", || b.cmd(Cmd::Dm { to: ida as u32, text: "收到".into() }).is_ok());
    wait("dm received", || {
        snap(&a)["dms"].as_array().unwrap().iter().any(|d| d["peer"].as_u64() == Some(idb) && d["unread"] == 1 && d["lines"][0]["text"] == "收到")
    });
    a.cmd(Cmd::ReadDm { peer: idb as u32 }).unwrap();
    assert_eq!(snap(&a)["dms"][0]["unread"], 0);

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
