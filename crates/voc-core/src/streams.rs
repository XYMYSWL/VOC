//! 伴奏和屏幕共享声音的发送端：按程序录音 → Opus（音乐模式）→ 端到端加密 → 发送。
//! 伴奏发给整个频道（不受闭麦影响），屏幕共享声音只发给观看者。程序没声音时不发，省流量。
//! 录音线程只管录（「Pro Audio」优先级），压缩、加密、发送在另一个线程做：发送卡一下也不会让录音丢数据（第 54-c 项）。

use crate::audio::AtomicF32;
use crate::loopback::{self, Target};
use crate::voice::VoiceState;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use voc_proto::e2e::{STREAM_MUSIC, STREAM_SHARE};
use voc_proto::udp;

/// 码率（第 55-b 项）：单声道 96 kbps、立体声 128 kbps；低带宽模式 32 / 48 kbps
const BITRATE_MONO: i32 = 96_000;
const BITRATE_STEREO: i32 = 128_000;
const LOW_BITRATE_MONO: i32 = 32_000;
const LOW_BITRATE_STEREO: i32 = 48_000;
/// 连续这么多帧（20 ms × 100 = 2 秒）几乎没声音就不发了（第 90 项：以前 0.5 秒，歌里安静的地方会一断一断）
const QUIET_FRAMES: u32 = 100;
/// 「几乎没声音」：-70 dB（第 90 项：以前 -60 dB，轻柔的段落也被当成没声音）
const QUIET_RMS: f32 = 3.16e-4;
/// 冗余（第 90 / 91 项）：听的人那头丢包 ≥ 2% 带上一帧原包，≥ 10% 带前两帧，≥ 20% 带前三帧。
/// 本机模拟（突发丢 10%）：不带冗余要猜 52 帧，带两帧 11 帧，带三帧更少；
/// 整包（带冗余后）不超过 RED_MAX_BYTES，免得走 VPN 这种小 MTU 的线路时包太大被丢（立体声 128 kbps 一帧约 320 字节，最多带两帧）
const RED1_LOSS: u8 = 2;
const RED2_LOSS: u8 = 10;
const RED3_LOSS: u8 = 20;
const RED_MAX_BYTES: usize = 1100;
/// 恢复发送的第一帧淡入（样本数，每声道）
const FADE_IN: usize = 240;

/// 正在发送的一路声音；drop 即停止
pub struct Source {
    _cap: loopback::Capture,
    pub stereo: bool,
}

pub fn bitrate(stereo: bool, low: bool) -> i32 {
    match (stereo, low) {
        (true, true) => LOW_BITRATE_STEREO,
        (true, false) => BITRATE_STEREO,
        (false, true) => LOW_BITRATE_MONO,
        (false, false) => BITRATE_MONO,
    }
}

/// 平滑限幅（第 90 项）：0.8 以下原样，以上慢慢压向 1.0，不再硬削平（以前调大音量就破音）
fn soft_limit(v: f32) -> f32 {
    let a = v.abs();
    if a <= 0.8 {
        v
    } else {
        v.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh())
    }
}

/// 一帧立体声（左右交错）→ 要发的 PCM（单声道时混成一路），乘上增益；返回 RMS
fn prepare(frame: &[f32], stereo: bool, g: f32, out: &mut Vec<i16>) -> f32 {
    out.clear();
    let mut energy = 0.0f32;
    let mut push = |v: f32, out: &mut Vec<i16>| {
        let v = soft_limit(v * g);
        energy += v * v;
        // 四舍五入（原来直接截掉小数）
        out.push((v * 32767.0).round() as i16);
    };
    if stereo {
        for &x in frame {
            push(x, out);
        }
    } else {
        for lr in frame.chunks(2) {
            push((lr[0] + lr.get(1).copied().unwrap_or(lr[0])) * 0.5, out);
        }
    }
    (energy / out.len().max(1) as f32).sqrt()
}

/// kind = udp::MUSIC（伴奏）或 udp::SHARE_AUDIO（屏幕共享声音）。gain：发送前的增益（本地监听补偿用）。
/// stereo：立体声发送（旧版本客户端收到会自动混成单声道）
pub fn start(kind: u8, target: Target, state: Arc<VoiceState>, gain: Arc<AtomicF32>, stereo: bool) -> Result<Source, String> {
    let tx = sender(kind, state, gain, stereo)?;
    let cap = loopback::start(target, move |frame| {
        let _ = tx.try_send(frame.to_vec());
    })?;
    Ok(Source { _cap: cap, stereo })
}

/// 压缩、加密、发送的线程；送进来的是 20 ms 一帧的 48 kHz 交错立体声。tx 全部丢掉后线程结束
fn sender(kind: u8, state: Arc<VoiceState>, gain: Arc<AtomicF32>, stereo: bool) -> Result<std::sync::mpsc::SyncSender<Vec<f32>>, String> {
    let ch = if stereo { opus::Channels::Stereo } else { opus::Channels::Mono };
    let mut enc = opus::Encoder::new(voc_proto::SAMPLE_RATE, ch, opus::Application::Audio).map_err(|e| e.to_string())?;
    let mut low = crate::audio::LOW_BANDWIDTH.load(Ordering::Relaxed);
    let _ = enc.set_bitrate(opus::Bitrate::Bits(bitrate(stereo, low)));
    let _ = enc.set_inband_fec(true);
    let _ = enc.set_packet_loss_perc(5);
    let stream = if kind == udp::MUSIC { STREAM_MUSIC } else { STREAM_SHARE };
    // 录音线程 → 发送线程：最多排 25 帧（0.5 秒），发送线程卡住时丢最新的，不让录音线程等
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<f32>>(25);
    std::thread::Builder::new()
        .name(if kind == udp::MUSIC { "music-send".into() } else { "share-audio-send".into() })
        .spawn(move || {
            let mut out = vec![0u8; 1500];
            let mut pcm: Vec<i16> = Vec::with_capacity(loopback::FRAME * 2);
            let mut quiet = 0u32;
            let mut pkt = Vec::with_capacity(udp::MAX_PACKET);
            // 最近发的两包（带冗余用）
            let mut recent: std::collections::VecDeque<Vec<u8>> = std::collections::VecDeque::new();
            while let Ok(frame) = rx.recv() {
                let rms = prepare(&frame, stereo, gain.get(), &mut pcm);
                let was_quiet = quiet > QUIET_FRAMES;
                quiet = if rms < QUIET_RMS { quiet + 1 } else { 0 };
                if quiet > QUIET_FRAMES {
                    recent.clear();
                    continue;
                }
                if was_quiet {
                    // 停了一阵又有声音：第一帧淡入，接收端不会「啪」一声
                    let chs = if stereo { 2 } else { 1 };
                    for (i, s) in pcm.iter_mut().take(FADE_IN * chs).enumerate() {
                        *s = (*s as f32 * (i / chs) as f32 / FADE_IN as f32) as i16;
                    }
                }
                let Some(link) = state.current_link() else { continue };
                if !link.in_channel.load(Ordering::Relaxed) || (kind == udp::SHARE_AUDIO && !link.has_watchers()) {
                    continue;
                }
                let l = crate::audio::LOW_BANDWIDTH.load(Ordering::Relaxed);
                if l != low {
                    low = l;
                    let _ = enc.set_bitrate(opus::Bitrate::Bits(bitrate(stereo, low)));
                }
                let Ok(n) = enc.encode(&pcm, &mut out) else { continue };
                let Some(e2e) = state.e2e.lock().unwrap().clone() else { continue };
                // 冗余（第 90 / 91 项）：大家都认识时，按听的人那头的丢包把前一两帧的原包顺带发；
                // 音乐码率高，Opus 自带的冗余在这种码率下不起作用，丢一包就只能「猜」（杂音），带上原包就能原样还原
                let loss = if kind == udp::MUSIC {
                    link.stream_loss_pct()
                } else {
                    link.stream_loss_pct().max((link.layer_loss(false) / 10).min(100) as u8)
                };
                // 测试：VOC_TEST_NO_STREAM_RED=1 不带冗余（对比用）
                let loss = if std::env::var_os("VOC_TEST_NO_STREAM_RED").is_some() { 0 } else { loss };
                let mut k = match (crate::voice::STREAM_RED_OK.load(Ordering::Relaxed), loss) {
                    (false, _) => 0,
                    (true, l) if l >= RED3_LOSS => 3,
                    (true, l) if l >= RED2_LOSS => 2,
                    (true, l) if l >= RED1_LOSS => 1,
                    _ => 0,
                }
                .min(recent.len());
                // 每个听众丢了包都能补到（服务器或直连补发，第 104 项 / 95-4）：冗余少带一档，省上行
                if k > 0 && link.audio_resend_ok(kind) {
                    k -= 1;
                }
                while k > 0 && n + recent.iter().rev().take(k).map(|v| v.len() + 2).sum::<usize>() + 2 > RED_MAX_BYTES {
                    k -= 1;
                }
                let blob = if k > 0 {
                    let older: Vec<&[u8]> = recent.iter().skip(recent.len() - k).map(|v| v.as_slice()).collect();
                    e2e.lock().unwrap().encrypt_stream(stream, &udp::voice_red(&out[..n], &older))
                } else {
                    e2e.lock().unwrap().encrypt_stream(stream, &out[..n])
                };
                link.send_stream(kind, &blob, &mut pkt);
                recent.push_back(out[..n].to_vec());
                if recent.len() > 3 {
                    recent.pop_front();
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(tx)
}

/// 外部送来的声音（第 106 项：手机共享屏幕时的手机声音——安卓的「播放内容录制」、iPhone 录屏扩展给的 App 声音）。
/// 什么采样率、几个声道都行：这里转成 48 kHz 立体声、攒够 20 ms 一帧交给发送线程。drop 即停止
pub struct External {
    tx: std::sync::mpsc::SyncSender<Vec<f32>>,
    resampler: Resampler,
    buf: Vec<f32>,
}

impl External {
    pub fn start(kind: u8, state: Arc<VoiceState>) -> Result<External, String> {
        let tx = sender(kind, state, Arc::new(AtomicF32::new(1.0)), true)?;
        Ok(External { tx, resampler: Resampler::default(), buf: Vec::with_capacity(loopback::FRAME * 4) })
    }

    /// data：16 位交错样本，channels 个声道（1 或 2，多于 2 只取前两个），rate 采样率
    pub fn push_i16(&mut self, data: &[i16], channels: usize, rate: u32) {
        if channels == 0 || rate == 0 {
            return;
        }
        let frames = data.chunks_exact(channels).map(|f| {
            let l = f[0] as f32 / 32768.0;
            let r = if channels > 1 { f[1] as f32 / 32768.0 } else { l };
            [l, r]
        });
        let frames: Vec<[f32; 2]> = frames.collect();
        self.resampler.run(&frames, rate, &mut self.buf);
        while self.buf.len() >= loopback::FRAME * 2 {
            let frame: Vec<f32> = self.buf.drain(..loopback::FRAME * 2).collect();
            // 发送线程跟不上就丢这一帧（和电脑的录音一样，不让送声音的一方等）
            let _ = self.tx.try_send(frame);
        }
    }
}

/// 线性插值转 48 kHz（共享的是游戏 / 视频的声音，线性插值够用；44.1 kHz → 48 kHz 是最常见的情况）
#[derive(Default)]
struct Resampler {
    rate: u32,
    /// 下一个输出样本在输入里的位置：-1 = 上一批的最后一个样本（prev），0 = 这一批的第一个
    t: f64,
    prev: [f32; 2],
}

impl Resampler {
    fn run(&mut self, input: &[[f32; 2]], rate: u32, out: &mut Vec<f32>) {
        if rate != self.rate {
            *self = Resampler { rate, t: -1.0, prev: [0.0; 2] };
        }
        if input.is_empty() {
            return;
        }
        let step = rate as f64 / loopback::RATE as f64;
        let n = input.len() as f64;
        let at = |i: isize| if i < 0 { self.prev } else { input[i as usize] };
        let mut t = self.t;
        while t <= n - 1.0 {
            let i = t.floor();
            let frac = (t - i) as f32;
            let a = at(i as isize);
            // 正好落在这一批最后一个样本上：没有下一个，frac = 0 也用不到
            let b = if (i as usize) + 1 < input.len() || i < 0.0 { at(i as isize + 1) } else { a };
            out.push(a[0] + (b[0] - a[0]) * frac);
            out.push(a[1] + (b[1] - a[1]) * frac);
            t += step;
        }
        self.t = t - n;
        self.prev = input[input.len() - 1];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_mono_and_stereo() {
        let frame: Vec<f32> = (0..loopback::FRAME).flat_map(|_| [0.5f32, -0.5]).collect();
        let mut pcm = Vec::new();
        // 左右相反的声音混成单声道 = 0（单声道是两边平均）
        let rms = prepare(&frame, false, 1.0, &mut pcm);
        assert_eq!(pcm.len(), loopback::FRAME);
        assert!(rms < 1e-6 && pcm.iter().all(|&x| x == 0));
        let rms = prepare(&frame, true, 1.0, &mut pcm);
        assert_eq!(pcm.len(), loopback::FRAME * 2);
        assert_eq!((pcm[0], pcm[1]), (16384, -16384));
        assert!((rms - 0.5).abs() < 1e-3);
        assert!(bitrate(true, false) > bitrate(false, false) && bitrate(false, true) < bitrate(false, false));
    }

    /// 第 106 项：44.1 kHz → 48 kHz 的样本数对得上，48 kHz 原样（只晚一个样本），分几批送和一次送结果一样
    #[test]
    fn resample_to_48k() {
        let tone: Vec<[f32; 2]> = (0..44_100).map(|i| { let v = (i as f32 * 0.01).sin(); [v, -v] }).collect();
        let mut r = Resampler::default();
        let mut out = Vec::new();
        r.run(&tone, 44_100, &mut out);
        let frames = out.len() / 2;
        assert!((47_995..=48_001).contains(&frames), "{frames}");
        let mut r2 = Resampler::default();
        let mut out2 = Vec::new();
        for c in tone.chunks(441) {
            r2.run(c, 44_100, &mut out2);
        }
        assert_eq!(out.len(), out2.len());
        assert!(out.iter().zip(&out2).all(|(a, b)| (a - b).abs() < 1e-5));
        let same: Vec<[f32; 2]> = (0..960).map(|i| [i as f32, -(i as f32)]).collect();
        let mut r3 = Resampler::default();
        let mut out3 = Vec::new();
        r3.run(&same, 48_000, &mut out3);
        assert_eq!(out3.len(), 961 * 2); // 开头多一个上一批的样本（第一次是静音）
        assert_eq!((out3[2], out3[3]), (0.0, 0.0));
        assert_eq!((out3[4], out3[5]), (1.0, -1.0));
    }

    /// 第 90 项：调大音量不再硬削平
    #[test]
    fn soft_limit_never_clips() {
        assert_eq!(soft_limit(0.5), 0.5);
        assert!(soft_limit(3.0) <= 1.0 && soft_limit(3.0) > 0.95);
        assert!(soft_limit(-3.0) >= -1.0);
        assert!(soft_limit(0.9) > 0.85 && soft_limit(0.9) < 0.9);
    }
}
