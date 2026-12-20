//! 手机版的「按程序录音」（第 100 项）：接口和 Windows 版 loopback.rs 一样，但录音由手机系统自己做
//! （Android：AudioPlaybackCapture；iOS：ReplayKit），录到的声音由手机端代码按 20 ms 一帧
//! （48 kHz 立体声，左右交错，960 × 2 个样本）调 [`push`] 推进来，伴奏和屏幕共享声音照常发送。

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;

/// 采集哪些声音（手机上由系统决定，这里只为和 Windows 版接口一致）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Include(u32),
    Exclude(u32),
}

pub const RATE: u32 = 48_000;
/// 每帧每个声道的样本数（20 ms）
pub const FRAME: usize = 960;
/// 录音不连续的累计次数（手机端报告）
pub static GLITCHES: AtomicU32 = AtomicU32::new(0);
/// 手机端现在能录（用户允许了录屏 / 录音）
pub static AVAILABLE: AtomicBool = AtomicBool::new(false);

type Sink = Box<dyn FnMut(&[f32]) + Send>;
static SINKS: Mutex<Vec<(u64, Sink)>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);

/// 正在采集；drop 即停止
pub struct Capture {
    id: u64,
}

impl Drop for Capture {
    fn drop(&mut self) {
        SINKS.lock().unwrap().retain(|(i, _)| *i != self.id);
    }
}

pub fn supported() -> bool {
    AVAILABLE.load(Ordering::Relaxed)
}

pub fn os_build() -> u32 {
    0
}

/// 开始接收手机端推来的声音
pub fn start(_target: Target, on_frame: impl FnMut(&[f32]) + Send + 'static) -> Result<Capture, String> {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    SINKS.lock().unwrap().push((id, Box::new(on_frame)));
    Ok(Capture { id })
}

/// 手机端录到一帧时调
pub fn push(frame: &[f32]) {
    for (_, s) in SINKS.lock().unwrap().iter_mut() {
        s(frame);
    }
}

/// 手机上不能按程序挑
pub fn audio_apps() -> Vec<(u32, String)> {
    Vec::new()
}
