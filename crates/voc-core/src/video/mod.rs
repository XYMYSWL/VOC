//! 屏幕共享。发送端在 share.rs（只有 Windows 版）；这里是接收端，电脑版和手机版共用（第 100 项）。
//!
//! 发送：Windows Graphics Capture 采集 → 缩放 + 色彩转换 → 编码（优先显卡硬件编码 AV1 > HEVC > H.264，
//!      按所有观看者都能解码的格式协商；没有硬件编码器时用 openh264 软件编码 H.264）
//!      → 端到端加密整帧（发送者视频密钥）→ 切片 → 能直连的观看者 P2P 直发，其余经服务器中转。
//! 接收：按帧重组 → 端到端解密 → 解码（Media Foundation 软解 / 硬解，或 openh264）→ RGBA → 界面贴图。
//! 丢包不重传（保证低延迟）：发现缺帧就丢弃到下一个关键帧，并向共享者请求关键帧。

use voc_i18n::{tn, tr};
pub use crate::codec::Codec;
#[cfg(windows)]
use crate::mf::dec::MfDecoder;
use openh264::formats::YUVSource;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Condvar, Mutex};
#[cfg(not(windows))]
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use voc_proto::udp::{self, VIDEO_KEY};

#[cfg(windows)]
mod share;
#[cfg(windows)]
pub use share::*;
mod ext;
mod srcthumb;
pub use srcthumb::{source_thumb, Thumb, ThumbSource};
pub use ext::ExtSharer;

/// 手机版能解的格式（第 100 项）：手机端启动时按系统的硬件解码器设好；没设就只有 H.264
#[cfg(not(windows))]
static MOBILE_DECODERS: OnceLock<Vec<Codec>> = OnceLock::new();

#[cfg(not(windows))]
pub fn set_local_decoders(v: Vec<Codec>) {
    let _ = MOBILE_DECODERS.set(v);
}

#[cfg(not(windows))]
pub fn local_decoders() -> &'static [Codec] {
    MOBILE_DECODERS.get().map(|v| v.as_slice()).filter(|v| !v.is_empty()).unwrap_or(&[Codec::H264])
}

/// 共享说明里的「摄像头」标记（第 98-120 项；协议里传中文，显示时翻译）
pub const CAMERA_TAG: &str = tn!(" · 摄像头");

/// 这个共享是摄像头
pub fn is_camera(desc: &str) -> bool {
    desc.contains(CAMERA_TAG) || desc.contains(tr(CAMERA_TAG))
}

/// 手机版（第 100 项）：收到的画面不在这里解码，拆掉尺寸头原样交给手机系统的硬件解码器
/// （Android MediaCodec / iOS VideoToolbox），由它直接画到界面上
pub static EXTERNAL_DECODE: AtomicBool = AtomicBool::new(false);

/// 交给外部解码器的一帧（H.264 不带尺寸，宽高为 0）
pub struct EncodedIn {
    pub codec: Codec,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// 观看时用硬件解码（DXVA）；否则 CPU 软解
pub static HW_DECODE: AtomicBool = AtomicBool::new(false);
/// 界面能在显卡上画 NV12（解码线程据此决定交 NV12 还是 RGBA；电脑版 nv12view 设置）
pub static GPU_NV12: AtomicBool = AtomicBool::new(false);
/// 新开的观看窗口默认的播放方式：true = 流畅优先（默认），false = 延迟优先（设置里记住上次的选择）
pub static SMOOTH_PLAYBACK: AtomicBool = AtomicBool::new(true);
/// 观看缓冲（第 78 项）：0 = 关（默认），1 = 自动，2 = 固定。所有观看窗口共用，随时生效
pub static BUFFER_MODE: AtomicU8 = AtomicU8::new(0);
/// 最多缓冲多少毫秒（用户自己设，50～1000）：「自动」在 60 ms 和它之间调，「固定」就用它
pub static BUFFER_MAX_MS: AtomicU32 = AtomicU32::new(300);
pub const BUFFER_RANGE_MS: (u32, u32) = (50, 1000);

/// 丢了帧先要几次恢复帧（只参考确认过的长期参考帧，比关键帧小得多），都没接上再要整张关键帧（第 69-c 项：恢复帧要得快了，次数也放宽，
/// 不然重丢包时很快就退到大关键帧，关键帧本身又容易丢，画面会停一阵）
const RECOVER_TRIES: u32 = 6;

// ------------------------------------------------------------ 色彩转换

/// BGRA (sw×sh) → I420 (dw×dh)。亮度最近邻取样，色度 2×2 平均；BT.601 有限范围。按行分块多线程。
pub fn bgra_to_i420(src: &[u8], sw: usize, sh: usize, dw: usize, dh: usize, out: &mut Vec<u8>) {
    out.resize(dw * dh * 3 / 2, 0);
    let xs: Vec<usize> = (0..dw).map(|x| (x * sw / dw).min(sw - 1) * 4).collect();
    let ys: Vec<usize> = (0..dh).map(|y| (y * sh / dh).min(sh - 1) * sw * 4).collect();
    let (yp, uv) = out.split_at_mut(dw * dh);
    let (up, vp) = uv.split_at_mut(dw * dh / 4);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
    let rows_per = (dh / 2).div_ceil(threads).max(1) * 2;
    std::thread::scope(|s| {
        let (mut yrest, mut urest, mut vrest) = (&mut yp[..], &mut up[..], &mut vp[..]);
        let mut y0 = 0;
        while y0 < dh {
            let rows = rows_per.min(dh - y0);
            let (yc, yr) = yrest.split_at_mut(rows * dw);
            yrest = yr;
            let (uc, ur) = urest.split_at_mut(rows / 2 * dw / 2);
            urest = ur;
            let (vc, vr) = vrest.split_at_mut(rows / 2 * dw / 2);
            vrest = vr;
            let (xs, ys) = (&xs, &ys);
            s.spawn(move || {
                for r in 0..rows {
                    let row = ys[y0 + r];
                    let yrow = &mut yc[r * dw..(r + 1) * dw];
                    for (x, yv) in yrow.iter_mut().enumerate() {
                        let p = row + xs[x];
                        let (b, g, rr) = (src[p] as i32, src[p + 1] as i32, src[p + 2] as i32);
                        *yv = (((66 * rr + 129 * g + 25 * b + 128) >> 8) + 16) as u8;
                    }
                    if r % 2 == 0 {
                        let row2 = ys[(y0 + r + 1).min(dh - 1)];
                        let base = r / 2 * dw / 2;
                        for cx in 0..dw / 2 {
                            let (mut sb, mut sg, mut sr) = (0i32, 0i32, 0i32);
                            for p in [row + xs[cx * 2], row + xs[cx * 2 + 1], row2 + xs[cx * 2], row2 + xs[cx * 2 + 1]] {
                                sb += src[p] as i32;
                                sg += src[p + 1] as i32;
                                sr += src[p + 2] as i32;
                            }
                            let (b, g, rr) = (sb / 4, sg / 4, sr / 4);
                            uc[base + cx] = (((-38 * rr - 74 * g + 112 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
                            vc[base + cx] = (((112 * rr - 94 * g - 18 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
                        }
                    }
                }
            });
            y0 += rows;
        }
    });
}

/// I420 → NV12（UV 交织），硬件编码器要 NV12
pub fn i420_to_nv12(i420: &[u8], w: usize, h: usize, out: &mut Vec<u8>) {
    out.resize(w * h * 3 / 2, 0);
    out[..w * h].copy_from_slice(&i420[..w * h]);
    let q = w * h / 4;
    let (u, v) = (&i420[w * h..w * h + q], &i420[w * h + q..w * h + 2 * q]);
    for (i, d) in out[w * h..].chunks_exact_mut(2).enumerate() {
        d[0] = u[i];
        d[1] = v[i];
    }
}

/// NV12 → RGBA（BT.601 有限范围），多线程
pub fn nv12_to_rgba(nv12: &[u8], w: usize, h: usize, out: &mut Vec<u8>) {
    out.resize(w * h * 4, 0);
    let (yp, uv) = nv12.split_at(w * h);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
    let rows_per = (h / 2).div_ceil(threads).max(1) * 2;
    std::thread::scope(|s| {
        for (ci, chunk) in out.chunks_mut(rows_per * w * 4).enumerate() {
            let y0 = ci * rows_per;
            s.spawn(move || {
                for (r, row) in chunk.chunks_mut(w * 4).enumerate() {
                    let y = y0 + r;
                    for x in 0..w {
                        let yy = yp[y * w + x] as i32 - 16;
                        let ci = (y / 2) * w + (x & !1);
                        let (u, v) = (uv[ci] as i32 - 128, uv[ci + 1] as i32 - 128);
                        let c = 298 * yy;
                        let px = &mut row[x * 4..x * 4 + 4];
                        px[0] = ((c + 409 * v + 128) >> 8).clamp(0, 255) as u8;
                        px[1] = ((c - 100 * u - 208 * v + 128) >> 8).clamp(0, 255) as u8;
                        px[2] = ((c + 516 * u + 128) >> 8).clamp(0, 255) as u8;
                        px[3] = 255;
                    }
                }
            });
        }
    });
}

/// 缩略图多久一张
pub const THUMB_EVERY: Duration = Duration::from_secs(3);

/// BGRA 画面 → 缩略图 JPEG：宽 320（按比例），压到不超过服务器转发的上限（第 98-59 项）
pub fn make_thumb(w: usize, h: usize, bgra: &[u8]) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || bgra.len() < w * h * 4 {
        return None;
    }
    for tw in [320usize, 256, 192] {
        let th = (h * tw / w).clamp(1, tw);
        // 盒式缩小（每个目标像素取对应区域的平均）：比最近邻清楚，够快
        let mut rgb = vec![0u8; tw * th * 3];
        for ty in 0..th {
            let (y0, y1) = (ty * h / th, ((ty + 1) * h / th).max(ty * h / th + 1));
            for tx in 0..tw {
                let (x0, x1) = (tx * w / tw, ((tx + 1) * w / tw).max(tx * w / tw + 1));
                let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
                let step_y = ((y1 - y0) / 4).max(1);
                let step_x = ((x1 - x0) / 4).max(1);
                let mut y = y0;
                while y < y1 {
                    let mut x = x0;
                    while x < x1 {
                        let i = (y * w + x) * 4;
                        b += bgra[i] as u32;
                        g += bgra[i + 1] as u32;
                        r += bgra[i + 2] as u32;
                        n += 1;
                        x += step_x;
                    }
                    y += step_y;
                }
                let o = (ty * tw + tx) * 3;
                rgb[o] = (r / n) as u8;
                rgb[o + 1] = (g / n) as u8;
                rgb[o + 2] = (b / n) as u8;
            }
        }
        let img = image::RgbImage::from_raw(tw as u32, th as u32, rgb)?;
        for q in [70u8, 55, 40] {
            let mut out = Vec::new();
            let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, q);
            if img.write_with_encoder(enc).is_ok() && out.len() <= voc_proto::e2e::AVATAR_MAX_BYTES {
                return Some(out);
            }
        }
    }
    None
}

/// 拆出 (宽, 高, 码流)；H.264 没有尺寸头
fn split_dims(codec: Codec, data: &[u8]) -> Option<(u32, u32, &[u8])> {
    if codec == Codec::H264 {
        return Some((0, 0, data));
    }
    if data.len() < 4 {
        return None;
    }
    let w = u16::from_le_bytes([data[0], data[1]]) as u32;
    let h = u16::from_le_bytes([data[2], data[3]]) as u32;
    Some((w, h, &data[4..]))
}

// ------------------------------------------------------------ 接收

pub struct DecodedFrame {
    pub width: usize,
    pub height: usize,
    /// CPU 上转好的 RGBA；nv12 有值时为空
    pub rgba: Vec<u8>,
    /// 硬解出来的 NV12，界面在显卡上转颜色（第 53-2 项）
    pub nv12: Option<Arc<Vec<u8>>>,
    pub seq: u64,
    /// 交给界面的时间（算「从解码交出到画上屏幕」等了多久，第 56-a 项）
    pub at: Instant,
}

/// 一路正在观看的视频（界面读取）
#[derive(Default)]
pub struct View {
    /// 外部解码时（EXTERNAL_DECODE）等着交给解码器的帧
    encoded: Mutex<VecDeque<EncodedIn>>,
    encoded_cv: Condvar,
    pub frame: Mutex<Option<DecodedFrame>>,
    pub fps: AtomicU32,
    seq: AtomicU64,
    decode_failed: AtomicBool,
    /// 当前解码方式，例如 "AV1 硬解"
    pub decoder: Mutex<String>,
    /// 共享者单独发来的鼠标：(x, y 0–1, 形状, 显示着, 收到时间)
    pub cursor: Mutex<Option<(f32, f32, u8, bool, Instant)>>,
    /// 共享者每秒发来的状态（采集 / 编码帧数等）和收到的时间
    pub sharer_info: Mutex<Option<(udp::ShareInfo, Instant)>>,
    /// 观看端这一秒：收到完整的帧、解码失败 / 等不到放弃的帧、从收到到显示的平均耗时（ms）
    pub rx_fps: AtomicU32,
    pub show_ms: AtomicU32,
    /// 平均每帧解码耗时（微秒，含从显卡拷回内存；测试日志用）
    pub decode_us: AtomicU32,
    /// 弹出成独立窗口时那个窗口的编号：新帧到了直接唤醒它，不唤醒主窗口（第 56-b 项）
    pub repaint_target: Mutex<Option<crate::Wake>>,
    /// 播放方式（第 36 项）：true = 流畅优先（默认）：帧成串到达时按原来的间隔匀速显示，缓冲自动伸缩（网络稳时一两帧）；
    /// false = 延迟优先：到了就显示，积压时直接跳到最新一帧（0.5.x 的做法）
    pub smooth: AtomicBool,
    /// 观看缓冲（第 78 项）：现在缓冲多长（ms，0 = 没开）；画面比到达多等了多久（ms，平均，共享声音跟着延迟这么多来对齐）
    pub buffer_ms: AtomicU32,
    pub av_wait_ms: AtomicU32,
    /// 画面停住超过 150 ms 的次数（累计；测试日志 / 对比用）
    pub stalls: AtomicU32,
}

impl View {
    /// 外部解码器取下一帧（最多等 timeout）
    pub fn pull_encoded(&self, timeout: Duration) -> Option<EncodedIn> {
        let q = self.encoded.lock().unwrap();
        let (mut q, _) = self.encoded_cv.wait_timeout_while(q, timeout, |q| q.is_empty()).unwrap();
        q.pop_front()
    }

    /// 外部解码器解不了、或刚换了解码器：向共享者要关键帧
    pub fn mark_decode_failed(&self) {
        self.decode_failed.store(true, Ordering::Relaxed);
    }
}

/// 外部解码（手机版）：收到的帧拆掉尺寸头放进队列，解码器线程来取；积压太多（解码器跟不上 / 界面在后台）就清空、要关键帧
fn forward_loop(rx: Receiver<(u8, Vec<u8>, Option<u32>)>, view: Arc<View>, ctx: Option<crate::Wake>) {
    const MAX_QUEUE: usize = 30;
    let (mut sec_start, mut sec_frames) = (Instant::now(), 0u32);
    while let Ok((cid, bits, _cap)) = rx.recv() {
        let codec = Codec::from_id(cid);
        let Some((width, height, data)) = split_dims(codec, &bits) else { continue };
        {
            let mut q = view.encoded.lock().unwrap();
            if q.len() >= MAX_QUEUE {
                q.clear();
                view.decode_failed.store(true, Ordering::Relaxed);
            }
            q.push_back(EncodedIn { codec, width, height, data: data.to_vec() });
        }
        view.encoded_cv.notify_one();
        sec_frames += 1;
        if sec_start.elapsed() >= Duration::from_secs(1) {
            let fps = (sec_frames as f64 / sec_start.elapsed().as_secs_f64()).round() as u32;
            view.rx_fps.store(fps, Ordering::Relaxed);
            view.fps.store(fps, Ordering::Relaxed);
            (sec_start, sec_frames) = (Instant::now(), 0);
            if let Some(c) = &ctx {
                c();
            }
        }
    }
}

/// 观看缓冲（第 78 项）：按共享者的截屏时间排播放。每一帧在「截屏时间 + 基准 + 缓冲」那一刻显示：
/// 基准 = 最近 10 秒里「到达时间 − 截屏时间」的最小值（网络最快那次的单程 + 两台电脑的时钟差）。
/// 停顿不超过缓冲长度时，补发 / 恢复帧来得及，画面照常匀速走；超过了就晚一点显示，「自动」档顺便把缓冲加长一点。
pub struct Playout {
    origin: Instant,
    /// 最近 10 秒的 (到达时间 ms, 到达 − 截屏 ms)
    samples: std::collections::VecDeque<(f64, f64)>,
    base: Option<f64>,
    /// 现在的缓冲长度（ms）
    pub delay_ms: f64,
    /// 上次有帧来晚的时间（ms，自动档用）；上次往回减缓冲的时间
    last_late: f64,
    last_decay: f64,
    mode: u8,
}

/// 自动档：最少缓冲多少、一开始多少；一切顺利多久之后开始往回减、每秒减多少（共享声音每秒最多跟 5 ms，减得比它慢）。
/// 本机测（往返 90 ms、丢包 40%、抖动 80 ms）：卡一次只加到刚好接住、5 秒后就减的话，同样的停顿过一会儿又来；
/// 所以加到这次停顿的 1.5 倍、稳 15 秒才开始减
const AUTO_MIN_MS: f64 = 60.0;
const AUTO_START_MS: f64 = 150.0;
const AUTO_CALM_MS: f64 = 15_000.0;
const AUTO_DECAY_PER_S: f64 = 3.0;
const AUTO_GROW: f64 = 1.5;

impl Playout {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
            samples: Default::default(),
            base: None,
            delay_ms: 0.0,
            last_late: 0.0,
            last_decay: 0.0,
            mode: 0,
        }
    }

    fn ms(&self, t: Instant) -> f64 {
        t.saturating_duration_since(self.origin).as_secs_f64() * 1000.0
    }

    /// 档位 / 上限改了、或者按时间往回减缓冲
    fn update(&mut self, now_ms: f64, mode: u8, max_ms: u32) {
        let max = (max_ms.clamp(BUFFER_RANGE_MS.0, BUFFER_RANGE_MS.1)) as f64;
        let floor = AUTO_MIN_MS.min(max);
        if mode != self.mode {
            self.mode = mode;
            self.delay_ms = if mode == 1 { AUTO_START_MS.clamp(floor, max) } else { max };
            self.last_late = now_ms;
            self.last_decay = now_ms;
        }
        match mode {
            1 => {
                if now_ms - self.last_late > AUTO_CALM_MS {
                    let secs = (now_ms - self.last_decay) / 1000.0;
                    self.delay_ms -= secs * AUTO_DECAY_PER_S;
                }
                self.last_decay = now_ms;
                self.delay_ms = self.delay_ms.clamp(floor, max);
            }
            _ => self.delay_ms = max,
        }
    }

    /// 一帧到了（带截屏时间 cap，共享开始后的毫秒数）：返回它该显示的时刻
    pub fn on_arrival(&mut self, arrival: Instant, cap: u32, mode: u8, max_ms: u32) -> Instant {
        let a = self.ms(arrival);
        self.update(a, mode, max_ms);
        let off = a - cap as f64;
        // 偏差一下子差了好几秒：共享者重新开了共享（截屏时间从 0 重来），重新估
        if self.base.is_some_and(|b| (off - b).abs() > 3000.0) {
            self.samples.clear();
            self.base = None;
        }
        self.samples.push_back((a, off));
        while self.samples.front().is_some_and(|s| a - s.0 > 10_000.0) {
            self.samples.pop_front();
        }
        let base = self.samples.iter().map(|s| s.1).fold(f64::INFINITY, f64::min);
        self.base = Some(base);
        let mut due = cap as f64 + base + self.delay_ms;
        // 来晚了（停顿比缓冲还长）：自动档把缓冲加长（晚了多少的 1.5 倍 + 20 ms），之后的帧按新的缓冲排，画面接着匀速走，不跳
        if a > due + 5.0 && mode == 1 {
            let max = (max_ms.clamp(BUFFER_RANGE_MS.0, BUFFER_RANGE_MS.1)) as f64;
            self.delay_ms = (self.delay_ms + (a - due) * AUTO_GROW + 20.0).min(max);
            self.last_late = a;
            due = cap as f64 + base + self.delay_ms;
        }
        self.origin + Duration::from_secs_f64(due.max(0.0) / 1000.0)
    }
}

/// 流畅优先时最多攒几帧匀速放（再多就跳过旧的，延迟不会越积越大）
const SMOOTH_MAX_BACKLOG: usize = 4;

struct Stream {
    /// 帧重组缓冲（乱序、补发、冗余校验包都在这里处理）
    asm: crate::vrecv::Assembler,
    need_key: bool,
    last_req: Option<Instant>,
    /// 请求过几次关键帧（统计）
    key_requests: u32,
    /// 确认过共享者的长期参考帧（之后丢了帧可以要恢复帧，不用等关键帧）；这一轮已经要过几次恢复帧
    ltr_ok: bool,
    recover_reqs: u32,
    /// 已经为哪一帧卡住提前要过恢复帧（每帧只要一次）
    early_recover_for: Option<u32>,
    /// 统计：靠恢复帧接上的次数
    recovered: u32,
    /// 上次回报丢包率的时间
    last_report: Instant,
    dec_tx: SyncSender<(u8, Vec<u8>, Option<u32>)>,
    view: Arc<View>,
}

/// 收包 / 定时检查后要做的事
#[derive(Default, Debug, PartialEq)]
pub struct RxActions {
    /// 要向这些共享者请求关键帧
    pub keyframes: Vec<u32>,
    /// 要请求补发：(共享者, 画质层, 帧号, 缺的分片号)
    pub nacks: Vec<(u32, u8, u32, Vec<u16>)>,
    /// 回报给共享者的原始丢包率：(共享者, 千分之几, 往返估计 ms)
    pub reports: Vec<(u32, u16, u32)>,
    /// 解码成功的长期参考帧：(共享者, 帧号)
    pub ltr_acks: Vec<(u32, u32)>,
    /// 请求恢复帧（代替关键帧）的共享者
    pub recovers: Vec<u32>,
}

/// 处理某个共享者的画面时需要的外部信息
#[derive(Default, Debug, Clone, Copy)]
pub struct SenderInfo {
    /// 他支持补发
    pub rtx: bool,
    /// 线路往返时间参考（ms，0 = 不知道）
    pub rtt_hint: u32,
}

#[derive(Default)]
pub struct VideoRx {
    streams: Mutex<HashMap<u32, Stream>>,
    ctx: Mutex<Option<crate::Wake>>,
}

impl VideoRx {
    pub fn set_wake(&self, wake: crate::Wake) {
        *self.ctx.lock().unwrap() = Some(wake);
    }

    /// 开始 / 停止观看某人
    pub fn watch(&self, from: u32, on: bool) -> Option<Arc<View>> {
        let mut s = self.streams.lock().unwrap();
        if !on {
            s.remove(&from); // 解码线程随通道关闭退出
            return None;
        }
        if let Some(st) = s.get(&from) {
            return Some(st.view.clone());
        }
        let view = Arc::new(View::default());
        view.smooth.store(SMOOTH_PLAYBACK.load(Ordering::Relaxed), Ordering::Relaxed);
        let (tx, rx) = mpsc::sync_channel::<(u8, Vec<u8>, Option<u32>)>(64);
        let (v, ctx) = (view.clone(), self.ctx.lock().unwrap().clone());
        let ext = EXTERNAL_DECODE.load(Ordering::Relaxed);
        std::thread::Builder::new()
            .name("video-decode".into())
            .spawn(move || if ext { forward_loop(rx, v, ctx) } else { decode_loop(rx, v, ctx) })
            .ok()?;
        s.insert(
            from,
            Stream {
                asm: Default::default(),
                need_key: true,
                last_req: None,
                key_requests: 0,
                ltr_ok: false,
                recover_reqs: 0,
                early_recover_for: None,
                recovered: 0,
                last_report: Instant::now(),
                dec_tx: tx,
                view: view.clone(),
            },
        );
        Some(view)
    }

    pub fn clear(&self) {
        self.streams.lock().unwrap().clear();
    }

    /// 收到一个视频分片（服务器中转 / P2P / TCP 隧道）。rtx(共享者) = 他支持补发
    pub fn on_packet(
        &self,
        payload: &[u8],
        info: impl Fn(u32) -> SenderInfo,
        mut decrypt: impl FnMut(u32, &[u8]) -> Option<Vec<u8>>,
    ) -> RxActions {
        let mut acts = RxActions::default();
        let Some((from, f, data)) = udp::read_server_video(payload) else { return acts };
        let mut streams = self.streams.lock().unwrap();
        let Some(s) = streams.get_mut(&from) else { return acts }; // 没在看就丢弃
        let now = Instant::now();
        if s.asm.add(f, data, now) {
            s.need_key = true;
        }
        s.pump(from, now, info(from), &mut decrypt, &mut acts);
        acts
    }

    /// 定时检查（没有新包时也要发现尾巴丢片、超时放弃）
    pub fn tick(&self, info: impl Fn(u32) -> SenderInfo, mut decrypt: impl FnMut(u32, &[u8]) -> Option<Vec<u8>>) -> RxActions {
        let mut acts = RxActions::default();
        let now = Instant::now();
        for (from, s) in self.streams.lock().unwrap().iter_mut() {
            s.pump(*from, now, info(*from), &mut decrypt, &mut acts);
        }
        acts
    }

    /// 统计：(校验包恢复的片数, 补发收回的片数)
    /// 收某人画面的统计：(累计统计, 请求关键帧次数, 当前往返估计 ms)
    pub fn rx_stats(&self, from: u32) -> Option<(crate::vrecv::RxStats, u32, u32)> {
        self.streams.lock().unwrap().get(&from).map(|s| (s.asm.stats, s.key_requests, s.asm.rtt() as u32))
    }

    /// 收到共享者的鼠标位置（和每秒一次的共享状态）
    pub fn set_cursor(&self, from: u32, x: u16, y: u16, shape: u8, visible: bool, info: Option<udp::ShareInfo>) {
        if let Some(s) = self.streams.lock().unwrap().get(&from) {
            if let Some(i) = info {
                *s.view.sharer_info.lock().unwrap() = Some((i, Instant::now()));
            }
            *s.view.cursor.lock().unwrap() = Some((x as f32 / 65535.0, y as f32 / 65535.0, shape, visible, Instant::now()));
            if let Some(c) = &*self.ctx.lock().unwrap() {
                c();
            }
        }
    }

    /// 靠恢复帧（长期参考帧）接上的次数
    pub fn recovered_count(&self, from: u32) -> u32 {
        self.streams.lock().unwrap().get(&from).map(|s| s.recovered).unwrap_or(0)
    }
}

impl Stream {
    fn pump(
        &mut self,
        from: u32,
        now: Instant,
        info: SenderInfo,
        decrypt: &mut impl FnMut(u32, &[u8]) -> Option<Vec<u8>>,
        acts: &mut RxActions,
    ) {
        let rtx = info.rtx;
        self.asm.set_rtt_hint(info.rtt_hint);
        // 观看端开了缓冲：缓冲里来得及补的帧多等等补发（第 78 项）
        self.asm.set_hold_ms(self.view.buffer_ms.load(Ordering::Relaxed));
        if self.view.decode_failed.swap(false, Ordering::Relaxed) {
            self.need_key = true;
        }
        let before_layer = self.asm.layer();
        // 断档后能接着解的：关键帧；确认过长期参考帧的话，恢复帧也行
        let restart = if self.need_key { VIDEO_KEY | if self.ltr_ok { udp::VIDEO_RECOVER } else { 0 } } else { 0 };
        let out = self.asm.poll(now, restart, rtx);
        if out.gap {
            self.need_key = true; // 中间丢了帧，之后的非关键帧解不对
        }
        // 队头的帧卡了一个多来回：先要一张恢复帧，和补发并行（第 69-c 项）。等到放弃再要，画面要多停一个来回
        if let (Some(f), true, false) = (out.stalled, self.ltr_ok, self.need_key) {
            if self.early_recover_for != Some(f) {
                self.early_recover_for = Some(f);
                self.last_req = Some(now);
                acts.recovers.push(from);
            }
        }
        if self.asm.layer() != before_layer {
            self.ltr_ok = false; // 换了画质层：长期参考帧是另一层的
        }
        for (frame_id, flags, blob) in out.frames {
            let key = flags & VIDEO_KEY != 0;
            let recover = flags & udp::VIDEO_RECOVER != 0 && self.ltr_ok;
            match decrypt(from, &blob) {
                Some(bits) if key || recover || !self.need_key => {
                    if (key || recover) && self.need_key {
                        self.need_key = false;
                        self.recover_reqs = 0;
                        if recover && !key {
                            self.recovered += 1;
                        }
                    }
                    // 帧里带了截屏时间（第 56-c 项）：拆出来交给播放的节奏
                    let (bits, cap) = if flags & udp::VIDEO_TS != 0 && bits.len() >= 4 {
                        (bits[4..].to_vec(), Some(u32::from_le_bytes([bits[0], bits[1], bits[2], bits[3]])))
                    } else {
                        (bits, None)
                    };
                    if self.dec_tx.try_send((udp::flags_codec(flags), bits, cap)).is_err() {
                        self.need_key = true; // 解码跟不上，丢帧后要从关键帧重新开始
                    } else if flags & udp::VIDEO_LTR != 0 {
                        // 长期参考帧解了：告诉共享者，以后丢帧可以从它恢复
                        self.ltr_ok = true;
                        acts.ltr_acks.push((from, frame_id));
                    }
                }
                Some(_) => {} // 等关键帧 / 恢复帧
                None => self.need_key = true,
            }
        }
        let layer = self.asm.layer();
        acts.nacks.extend(out.nacks.into_iter().map(|(frame, idxs)| (from, layer, frame, idxs)));
        // 需要关键帧时按往返时间限速请求（至少 300 ms 一次；高延迟时更慢，免得共享者连发大关键帧把线路挤满）
        // 恢复帧很小：按实际往返时间要（第 69-c 项，往返短就早点再要，最少隔 60 ms）；整张关键帧大，照旧慢一点
        let rtt = self.asm.rtt();
        let gap = if self.ltr_ok && self.recover_reqs < RECOVER_TRIES {
            Duration::from_millis((rtt * 1.3 + 30.0).clamp(60.0, 300.0) as u64)
        } else {
            Duration::from_millis((rtt * 2.0 + 100.0).max(300.0) as u64)
        };
        if self.need_key && self.last_req.is_none_or(|t| now.duration_since(t) > gap) {
            self.last_req = Some(now);
            // 确认过长期参考帧：先要恢复帧（只有关键帧的零头大小）；要了 3 次还没接上再要关键帧
            if self.ltr_ok && self.recover_reqs < RECOVER_TRIES {
                self.recover_reqs += 1;
                acts.recovers.push(from);
            } else {
                self.key_requests += 1;
                acts.keyframes.push(from);
            }
        }
        // 每秒回报一次原始丢包率（共享者据此调冗余）
        if now.duration_since(self.last_report) >= Duration::from_secs(1) {
            self.last_report = now;
            if let Some(loss) = self.asm.take_loss() {
                acts.reports.push((from, loss, self.asm.rtt() as u32));
            }
        }
    }
}

enum Dec {
    Open(openh264::decoder::Decoder),
    #[cfg(windows)]
    Mf(MfDecoder),
}

/// 手机版（第 100 项）：先用内置 openh264 软解 H.264；系统硬解（MediaCodec / VideoToolbox）以后接
#[cfg(not(windows))]
fn make_decoder(codec: Codec, _hw: bool, _w: u32, _h: u32) -> Option<Dec> {
    (codec == Codec::H264).then(|| openh264::decoder::Decoder::new().ok().map(Dec::Open)).flatten()
}

#[cfg(windows)]
fn make_decoder(codec: Codec, hw: bool, w: u32, h: u32) -> Option<Dec> {
    // AV1 一律硬解（系统 AV1 扩展的软解对非满尺寸画面不可靠；不支持硬解的电脑不会上报 AV1）
    let hw = hw || codec == Codec::Av1;
    // 全部优先走 Media Foundation（系统 H.264 解码器支持显卡编码器常用的 High 档次）；
    // 系统没有解码器（例如 Windows N 版）时 H.264 退回内置 openh264（只支持 Baseline，配合 openh264 编码）
    if crate::mf::enc::mf_init().is_err() {
        return (codec == Codec::H264).then(|| openh264::decoder::Decoder::new().ok().map(Dec::Open)).flatten();
    }
    match MfDecoder::new(codec, hw, w, h) {
        Ok(d) => Some(Dec::Mf(d)),
        Err(_) if hw => MfDecoder::new(codec, false, w, h).ok().map(Dec::Mf), // 硬解不行就退回软解
        Err(_) if codec == Codec::H264 => openh264::decoder::Decoder::new().ok().map(Dec::Open),
        Err(_) => None,
    }
}

fn decode_loop(rx: Receiver<(u8, Vec<u8>, Option<u32>)>, view: Arc<View>, ctx: Option<crate::Wake>) {
    let mut dec: Option<(Codec, bool, (u32, u32), Dec)> = None;
    let (mut sec_start, mut sec_frames) = (Instant::now(), 0u32);
    let (mut sec_dec, mut sec_dec_n) = (Duration::ZERO, 0u32);
    // 上一帧（不管显没显示）的截屏时间
    let mut prev_cap: Option<u32> = None;
    // 这一秒收到了几帧、显示的帧从交给解码到显示一共等了多久
    let (mut sec_rx, mut sec_show) = (0u32, Duration::ZERO);
    let mut spare: Vec<u8> = Vec::new();
    // 硬解连续出错这么多次：这一路改用软解（有的显卡驱动对某些码流解不了）
    #[cfg_attr(not(windows), allow(dead_code))]
    const HW_FAIL_LIMIT: u32 = 5;
    #[cfg_attr(not(windows), allow(unused_mut, unused_variables))]
    let (mut hw_fails, mut hw_broken) = (0u32, false);
    // 匀速播放：帧间隔的估计（按收到的节奏）、下一帧最早什么时候显示
    let mut interval = Duration::from_millis(33);
    let mut last_arrival: Option<Instant> = None;
    let mut next_present: Option<Instant> = None;
    // 按截屏时间放（第 56-c 项）：上一帧的截屏时间和显示时间
    let mut last_cap: Option<(u32, Instant)> = None;
    // 观看缓冲（第 78 项）：收到的帧先放在这里，到了排好的时刻再解码显示。(格式, 数据, 截屏时间, 到达时间, 该显示的时刻)
    let mut held: std::collections::VecDeque<(u8, Vec<u8>, Option<u32>, Instant, Instant)> = Default::default();
    let mut playout = Playout::new();
    let mut wait_ema = 0.0f32;
    let mut last_shown: Option<Instant> = None;
    loop {
        let (mode, max_ms) = (BUFFER_MODE.load(Ordering::Relaxed), BUFFER_MAX_MS.load(Ordering::Relaxed));
        let buffering = mode != 0;
        // 这一批要解码的帧（, 该显示的时刻）
        let mut batch: Vec<(u8, Vec<u8>, Option<u32>)> = Vec::new();
        let mut dues: Vec<Option<Instant>> = Vec::new();
        if !buffering && held.is_empty() {
            let Ok(first) = rx.recv() else { break };
            batch.push(first);
            batch.extend(rx.try_iter());
            dues.resize(batch.len(), None);
            view.buffer_ms.store(0, Ordering::Relaxed);
            view.av_wait_ms.store(0, Ordering::Relaxed);
            wait_ema = 0.0;
        } else {
            // 等到队头该显示、或者来了新帧
            let wait = held.front().map(|h| h.4.saturating_duration_since(Instant::now())).unwrap_or(Duration::from_millis(200));
            let mut incoming = Vec::new();
            match rx.recv_timeout(wait) {
                Ok(x) => incoming.push(x),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            incoming.extend(rx.try_iter());
            for (cid, bits, cap) in incoming {
                let arrival = Instant::now();
                let due = match (buffering, cap) {
                    (true, Some(c)) => playout.on_arrival(arrival, c, mode, max_ms),
                    _ => arrival, // 共享者是旧版本（不带截屏时间）：没法排，到了就放
                };
                held.push_back((cid, bits, cap, arrival, due));
            }
            if buffering {
                view.buffer_ms.store(playout.delay_ms.round() as u32, Ordering::Relaxed);
            }
            // 到时间的（提前 2 ms，留给解码）都拿出来；关了缓冲就把剩下的一次放完
            let now = Instant::now();
            while let Some(h) = held.front() {
                if buffering && h.4 > now + Duration::from_millis(2) {
                    break;
                }
                let (cid, bits, cap, arrival, due) = held.pop_front().unwrap();
                if buffering && cap.is_some() {
                    // 画面比到达多等了多久（平均）：共享声音跟着晚这么多，音画对齐
                    let w = now.saturating_duration_since(arrival).as_secs_f32() * 1000.0;
                    wait_ema = if wait_ema == 0.0 { w } else { wait_ema * 0.95 + w * 0.05 };
                    view.av_wait_ms.store(wait_ema.round() as u32, Ordering::Relaxed);
                }
                batch.push((cid, bits, cap));
                dues.push(buffering.then_some(due));
            }
            if batch.is_empty() {
                continue;
            }
        }
        // 必须每帧都解码（P 帧依赖前一帧）。延迟优先：积压时只把最新一帧转成 RGBA 显示；
        // 流畅优先：最后几帧按间隔匀速显示，更早的跳过；开了缓冲：按排好的时刻显示，晚了一个半间隔以上的跳过（只解码）
        let last = batch.len() - 1;
        let now = Instant::now();
        let has_cap = batch.iter().all(|b| b.2.is_some());
        if let (Some(t), false) = (last_arrival, has_cap) {
            let dt = now.duration_since(t).as_secs_f32() / batch.len() as f32;
            if dt < 0.2 {
                let est = interval.as_secs_f32() * 0.9 + dt * 0.1;
                interval = Duration::from_secs_f32(est.clamp(0.005, 0.1));
            }
        }
        last_arrival = Some(now);
        sec_rx += batch.len() as u32;
        let smooth = view.smooth.load(Ordering::Relaxed) && !buffering;
        // 帧间隔（第 69-a 项）：优先按共享者每秒报的「发出几帧」算——丢帧、等恢复帧时扔掉的帧都不会把间隔估长
        let sent_fps = view.sharer_info.lock().unwrap().filter(|(_, t)| t.elapsed() < Duration::from_secs(3)).map(|(i, _)| i.sent_fps as f32).filter(|f| *f >= 5.0);
        if let Some(f) = sent_fps {
            let est = interval.as_secs_f32() * 0.7 + (1.0 / f) * 0.3;
            interval = Duration::from_secs_f32(est.clamp(0.004, 0.1));
        }
        for (i, (cid, bits, cap)) in batch.iter().enumerate() {
            let cap = *cap;
            // 没有共享者的帧数时：按相邻两帧的截屏时间估（第 56-c 项：网络一串一串到时，按到达时间估会被带偏）。
            // 按收到的每一帧算（不按显示出来的帧，第 64 项）；中间缺了帧（间隔比现在估的长 1.7 倍以上）只慢慢往上调，免得丢帧把间隔估长
            if let (None, Some(c), Some(pc)) = (sent_fps, cap, prev_cap) {
                let d = c.wrapping_sub(pc);
                if d > 0 && d < 1000 {
                    let dt = (d as f32).clamp(4.0, 100.0) / 1000.0;
                    let w = if dt > interval.as_secs_f32() * 1.7 { 0.02 } else { 0.1 };
                    let est = interval.as_secs_f32() * (1.0 - w) + dt * w;
                    interval = Duration::from_secs_f32(est.clamp(0.004, 0.1));
                }
            }
            if cap.is_some() {
                prev_cap = cap;
            }
            let codec = Codec::from_id(*cid);
            let Some((w0, h0, bits)) = split_dims(codec, bits) else { continue };
            let hw = HW_DECODE.load(Ordering::Relaxed) && !hw_broken;
            // 格式 / 尺寸 / 软硬解设置变了就换解码器（H.264 不带尺寸，尺寸恒为 0）
            if !matches!(&dec, Some((c, h, dims, _)) if *c == codec && *h == hw && *dims == (w0, h0)) {
                dec = make_decoder(codec, hw, w0, h0).map(|d| (codec, hw, (w0, h0), d));
                *view.decoder.lock().unwrap() = match &dec {
                    #[cfg(windows)]
                    Some((c, _, _, Dec::Mf(m))) => format!("{} {}", c.label(), if m.hardware { tr("硬解") } else { tr("软解") }),
                    Some((c, _, _, Dec::Open(_))) => tr!("{0} 软解（OpenH264）", "0" => c.label()),
                    None => tr!("本机无法解码 {0}", "0" => codec.label()),
                };
                view.decode_failed.store(true, Ordering::Relaxed); // 新解码器要从关键帧开始
            }
            let Some((_, _, _, d)) = dec.as_mut() else { continue };
            let show = match dues[i] {
                Some(due) => i == last || now.saturating_duration_since(due) < interval.mul_f32(1.5),
                None if smooth => i + SMOOTH_MAX_BACKLOG > last,
                None => i == last,
            };
            let mut publish = |w: usize, h: usize, nv12: Option<Vec<u8>>, fill: &mut dyn FnMut(&mut Vec<u8>)| {
                let mut rgba = std::mem::take(&mut spare);
                if nv12.is_none() {
                    rgba.resize(w * h * 4, 0);
                    fill(&mut rgba);
                }
                if smooth {
                    // 按估计的帧间隔匀速放（略快一点，缓冲会慢慢消掉、延迟不会越积越多）。帧间隔在下面按每一帧的截屏时间估
                    if let Some(p) = next_present {
                        let now = Instant::now();
                        if p > now {
                            std::thread::sleep(p - now);
                        }
                    }
                    next_present = Some(Instant::now() + interval.mul_f32(0.85));
                }
                last_cap = cap.map(|c| (c, Instant::now()));
                // 画面停住超过 150 ms（而且比正常间隔长得多）记一次（对比用）
                let t = Instant::now();
                if let Some(p) = last_shown {
                    let gap = t.duration_since(p);
                    if gap > Duration::from_millis(150) && gap > interval * 4 {
                        view.stalls.fetch_add(1, Ordering::Relaxed);
                    }
                }
                last_shown = Some(t);
                let seq = view.seq.fetch_add(1, Ordering::Relaxed) + 1;
                let nv12 = nv12.map(Arc::new);
                if let Some(o) = view.frame.lock().unwrap().replace(DecodedFrame { width: w, height: h, rgba, nv12, seq, at: Instant::now() }) {
                    spare = o.rgba; // 复用缓冲
                }
                sec_frames += 1;
                sec_show += now.elapsed();
                if let Some(c) = &ctx {
                    // 弹出成独立窗口时只叫醒那个窗口
                    match &*view.repaint_target.lock().unwrap() {
                        Some(w) => w(),
                        None => c(),
                    }
                }
            };
            match d {
                Dec::Open(o) => match o.decode(bits) {
                    Ok(Some(yuv)) if show => {
                        let (w, h) = yuv.dimensions();
                        publish(w, h, None, &mut |buf| yuv.write_rgba8(buf));
                    }
                    Ok(_) => {}
                    Err(_) => view.decode_failed.store(true, Ordering::Relaxed),
                },
                #[cfg(windows)]
                Dec::Mf(m) => match {
                    let t = Instant::now();
                    let r = m.decode(bits);
                    sec_dec += t.elapsed();
                    sec_dec_n += 1;
                    r
                } {
                    Ok(mut frames) => {
                        if !frames.is_empty() {
                            hw_fails = 0;
                        }
                        if let (true, Some(mut f)) = (show, frames.pop()) {
                            // 界面能在显卡上转颜色：直接交 NV12（第 53-2 项）；否则在这里用 CPU 转成 RGBA
                            if GPU_NV12.load(Ordering::Relaxed) && f.width % 2 == 0 && f.height % 2 == 0 && f.data.len() >= f.width * f.height * 3 / 2 {
                                let data = std::mem::take(&mut f.data);
                                publish(f.width, f.height, Some(data), &mut |_| {});
                            } else {
                                publish(f.width, f.height, None, &mut |buf| nv12_to_rgba(&f.data, f.width, f.height, buf));
                            }
                        }
                    }
                    Err(_) => {
                        view.decode_failed.store(true, Ordering::Relaxed);
                        if m.hardware {
                            hw_fails += 1;
                            if hw_fails >= HW_FAIL_LIMIT && !hw_broken {
                                hw_broken = true; // 下一帧起换成软解
                                crate::applog::log(format!("观看：{} 硬解连续出错，改用软解", codec.label()));
                            }
                        }
                    }
                },
            }
        }
        if sec_start.elapsed() >= Duration::from_secs(1) {
            let secs = sec_start.elapsed().as_secs_f64();
            view.fps.store((sec_frames as f64 / secs).round() as u32, Ordering::Relaxed);
            view.rx_fps.store((sec_rx as f64 / secs).round() as u32, Ordering::Relaxed);
            view.show_ms.store((sec_show.as_secs_f64() * 1000.0 / sec_frames.max(1) as f64).round() as u32, Ordering::Relaxed);
            view.decode_us.store((sec_dec.as_micros() as u64 / sec_dec_n.max(1) as u64) as u32, Ordering::Relaxed);
            (sec_dec, sec_dec_n) = (Duration::ZERO, 0);
            (sec_start, sec_frames, sec_rx, sec_show) = (Instant::now(), 0, 0, Duration::ZERO);
        }
    }
}

#[cfg(test)]
mod thumb_tests {
    #[test]
    fn thumb_is_small_jpeg() {
        let (w, h) = (1920usize, 1080usize);
        let bgra: Vec<u8> = (0..w * h).flat_map(|i| {
            let (x, y) = (i % w, i / w);
            [(x * 7 % 256) as u8, (y * 3 % 256) as u8, ((x ^ y) % 256) as u8, 255]
        }).collect();
        let j = super::make_thumb(w, h, &bgra).unwrap();
        assert!(j.len() <= voc_proto::e2e::AVATAR_MAX_BYTES, "{}", j.len());
        let img = image::load_from_memory(&j).unwrap();
        assert!(img.width() <= 320 && img.width() >= 192 && img.height() * 16 / img.width() == 9);
        assert!(super::make_thumb(0, 0, &[]).is_none());
    }
}
