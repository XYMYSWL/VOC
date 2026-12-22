//! 测试机器人（第 100 项）：在电脑上用手机版的会话代码登录，当另一个成员，给手机版测试用。
//! 进第一个频道；别人在频道里发消息、私聊它，它都回一句；加 `--share` 时共享一段程序画的测试画面（OpenH264 编的 H.264，
//! 默认 640x360、15 帧，`--size 1920x1080 --fps 30` 可以改，大画面要用 --release 编）；
//! 有人共享时自动去看，用 OpenH264 解出来，打印收到了多少帧、多大（验证手机发出来的画面能解）。
//! 不开麦克风和扬声器。
//!
//!   cargo run -p voc-mobile --example bot -- --server 127.0.0.1:7878 --code KH-... --name bot --share

use openh264::encoder::{BitRate, Encoder, EncoderConfig, FrameRate, FrameType, RateControlMode, UsageType};
use openh264::formats::YUVBuffer;
use openh264::OpenH264API;
use serde_json::Value;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use voc_mobile::session::{self, Cmd};

fn arg(name: &str) -> Option<String> {
    let a: Vec<String> = std::env::args().collect();
    a.iter().position(|x| x == name).and_then(|i| a.get(i + 1).cloned())
}

fn main() {
    std::env::set_var("VOC_TEST_NO_AUDIO", "1");
    std::env::set_var("VOC_NO_LOG", "1");
    let server = arg("--server").expect("--server");
    let code = arg("--code").expect("--code");
    let name = arg("--name").unwrap_or_else(|| "bot".into());
    let dir = arg("--dir").map(Into::into).unwrap_or_else(|| std::env::temp_dir().join("voc-bot"));
    let share = std::env::args().any(|a| a == "--share");
    let h = session::start(dir, "zh");
    h.cmd(Cmd::Login { server, name, code, takeover: true }).expect("login");

    let snap = |h: &session::Handle| -> Value { serde_json::from_str(&h.snapshot_since(u64::MAX).unwrap()).unwrap() };
    let t = Instant::now();
    loop {
        let s = snap(&h);
        if s["screen"] == "main" && !s["channels"].as_array().unwrap().is_empty() {
            break;
        }
        if s["screen"] == "login" && s["error"].is_string() {
            panic!("login failed: {}", s["error"]);
        }
        assert!(t.elapsed() < Duration::from_secs(20), "login timeout");
        std::thread::sleep(Duration::from_millis(100));
    }
    let ch = snap(&h)["channels"][0]["id"].as_u64().unwrap() as u32;
    h.cmd(Cmd::Join { channel: ch }).unwrap();
    println!("BOT ready, me={} channel={ch}", snap(&h)["me"]);
    if share {
        let (w, hh) = arg("--size").and_then(|v| v.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))).unwrap_or((640, 360));
        let fps = arg("--fps").and_then(|v| v.parse().ok()).unwrap_or(15u32);
        let bps = (w * hh) as u32 * fps / 5;
        h.cmd(Cmd::ShareStart { camera: false, height: hh as u32, fps, bps, audio: false }).unwrap();
        std::thread::spawn(move || share_loop(w, hh, fps, bps));
        println!("BOT sharing test pattern");
    }

    let mut seen: HashSet<String> = HashSet::new();
    let mut last_users = String::new();
    let mut watching: HashSet<u32> = HashSet::new();
    loop {
        let s = snap(&h);
        let me = s["me"].as_u64().unwrap_or(0);
        // 停了共享的：不看了（再开时重新看）
        let sharing: HashSet<u32> = s["users"].as_array().unwrap().iter().filter(|u| u["sharing"] == true).map(|u| u["id"].as_u64().unwrap() as u32).collect();
        for id in watching.iter().copied().filter(|id| !sharing.contains(id)).collect::<Vec<_>>() {
            watching.remove(&id);
            let _ = h.cmd(Cmd::Watch { user: id, on: false });
        }
        for u in s["users"].as_array().unwrap() {
            let id = u["id"].as_u64().unwrap() as u32;
            if id as u64 != me && u["sharing"] == true && u["channel"].as_u64() == Some(ch as u64) && watching.insert(id) {
                h.cmd(Cmd::Watch { user: id, on: true }).unwrap();
                println!("BOT start watching #{id} ({})", u["name"]);
                std::thread::spawn(move || watch_loop(id));
            }
        }
        let users: Vec<String> = s["users"].as_array().unwrap().iter().map(|u| format!("{}#{}@{}{}", u["name"].as_str().unwrap_or("?"), u["id"], u["channel"], if u["sharing"] == true { "+share" } else { "" })).collect();
        let users = users.join(", ");
        if users != last_users {
            println!("BOT users: {users}");
            last_users = users;
        }
        // 本频道、大家：在哪发的就在哪回
        for (place, all) in [("room", false), ("chat", true)] {
            for l in s[place].as_array().unwrap() {
                let key = format!("{place}{}{}{}", l["from_id"], l["ts"], l["text"]);
                if l["kind"] == "user" && l["mine"] == false && seen.insert(key) {
                    println!("BOT {place} from {}: {}", l["from"], l["text"]);
                    // 频道里有两个机器人时，别互相回来回去
                    if l["text"].as_str().is_some_and(|t| t.starts_with("bot got: ")) {
                        continue;
                    }
                    let _ = h.cmd(Cmd::Chat { text: format!("bot got: {}", l["text"].as_str().unwrap_or("")), reply: None, all });
                }
            }
        }
        for d in s["dms"].as_array().unwrap() {
            for l in d["lines"].as_array().unwrap() {
                let key = format!("d{}{}{}", l["from_id"], l["ts"], l["text"]);
                if l["mine"] == false && seen.insert(key) {
                    println!("BOT dm from {}: {}", l["from"], l["text"]);
                    let _ = h.cmd(Cmd::Dm { to: d["peer"].as_u64().unwrap() as u32, text: format!("bot dm got: {}", l["text"].as_str().unwrap_or("")), reply: None });
                }
            }
        }
        if s["screen"] != "main" {
            println!("BOT screen={} reason={}", s["screen"], s["reconnect_reason"]);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// 看 peer 的画面：取帧、用 OpenH264 解，每 15 帧打印一次
fn watch_loop(peer: u32) {
    let mut dec = openh264::decoder::Decoder::new().expect("decoder");
    let mut buf = vec![0u8; 8 << 20];
    let (mut frames, mut decoded, mut bytes) = (0u64, 0u64, 0u64);
    loop {
        let n = unsafe { voc_mobile::voc_video_pull(peer, buf.as_mut_ptr(), buf.len(), 200) };
        if n == -1 {
            println!("BOT stopped watching #{peer}: {frames} frames, {decoded} decoded");
            return;
        }
        if n <= 0 {
            continue;
        }
        frames += 1;
        bytes += n as u64;
        match dec.decode(&buf[..n as usize]) {
            Ok(Some(yuv)) => {
                decoded += 1;
                if decoded % 15 == 1 {
                    use openh264::formats::YUVSource;
                    let (w, h) = yuv.dimensions();
                    println!("BOT video #{peer}: frame {frames}, decoded {decoded}, {w}x{h}, avg {} B", bytes / frames);
                }
            }
            Ok(None) => {}
            Err(e) => {
                println!("BOT video #{peer}: decode error {e}");
                voc_mobile::voc_video_failed(peer);
            }
        }
    }
}

/// 共享一段测试画面：渐变底 + 移动的方块，640×360，15 帧
fn share_loop(w: usize, h: usize, fps: u32, bps: u32) {
    let cfg = EncoderConfig::new()
        .usage_type(UsageType::CameraVideoRealTime)
        .rate_control_mode(RateControlMode::Bitrate)
        .bitrate(BitRate::from_bps(bps))
        .max_frame_rate(FrameRate::from_hz(fps as f32));
    let mut enc = Encoder::with_api_config(OpenH264API::from_source(), cfg).expect("openh264");
    let mut bgra = vec![0u8; w * h * 4];
    let mut yuv = Vec::new();
    let mut n = 0usize;
    loop {
        let start = Instant::now();
        let bx = (n * 6) % (w - 80);
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                let inside = x >= bx && x < bx + 80 && y >= 140 && y < 220;
                let (b, g, r) = if inside { (255, 255, 255) } else { ((x * 255 / w) as u8, (y * 255 / h) as u8, ((n * 4) % 255) as u8) };
                bgra[i] = b;
                bgra[i + 1] = g;
                bgra[i + 2] = r;
                bgra[i + 3] = 255;
            }
        }
        voc_core::video::bgra_to_i420(&bgra, w, h, w, h, &mut yuv);
        if voc_mobile::voc_share_key_requested() {
            enc.force_intra_frame();
        }
        if let Ok(bs) = enc.encode(&YUVBuffer::from_vec(yuv.clone(), w, h)) {
            let key = matches!(bs.frame_type(), FrameType::IDR | FrameType::I);
            let data = bs.to_vec();
            if !data.is_empty() {
                unsafe { voc_mobile::voc_share_push(data.as_ptr(), data.len(), key, voc_proto::udp::CODEC_H264, w as u32, h as u32) };
            }
        }
        n += 1;
        if let Some(rest) = Duration::from_millis(1000 / fps as u64).checked_sub(start.elapsed()) {
            std::thread::sleep(rest);
        }
    }
}
