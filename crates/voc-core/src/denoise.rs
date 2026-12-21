//! 麦克风降噪。
//!
//! 所有降噪器处理同一种格式：48 kHz 单声道、480 采样（10 ms）、f32 ∈ [-1, 1]。
//!
//! - [`Rnnoise`]：内置，免费开源的 RNNoise（纯 Rust 移植 nnnoiseless）。
//! - [`Plugin`]：从 DLL 动态加载第三方降噪（例如 Krisp）。DLL 需要导出
//!   `plugins/voc_denoise.h` 里定义的 C 接口；Krisp 的适配层见 `plugins/krisp_shim/`。

use voc_i18n::{tn, tr};
use crate::audio::{CAPTURE_FRAME, CAPTURE_RATE};
use serde::{Deserialize, Serialize};
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;
#[cfg(feature = "dfn")]
use std::time::{Duration, Instant};
use std::sync::{Arc, Mutex};

pub const PLUGIN_ABI_VERSION: u32 = 1;

pub trait Denoiser: Send {
    /// 原地降噪一帧（CAPTURE_FRAME 个样本）
    fn process(&mut self, frame: &mut [f32]);
    fn name(&self) -> String;
    /// 中途出错、已经停用时的说明（第 108-12 项：以前只打印到控制台，用户和日志都看不到）
    fn error(&self) -> Option<String> {
        None
    }
}

/// 编码线程每帧读取；UI 线程替换
pub type DenoiseSlot = Arc<Mutex<Option<Box<dyn Denoiser>>>>;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DenoiseMode {
    Off,
    /// 老版 RNNoise（nnnoiseless，2017 年的模型）
    Rnnoise,
    /// RNNoise 0.2（2024 年的新模型，第 68 项；默认）
    #[default]
    Rnnoise2,
    /// DeepFilterNet3（第 67 / 68 项）：效果更好、更费 CPU，强度见 DFN_LEVELS
    Dfn3,
    /// 外部插件（Krisp 等）
    Plugin,
}

/// DeepFilterNet3 降噪强度：(名字, 噪音最多压低多少 dB, 后置滤波强度（0 = 不开）)
pub const DFN_LEVELS: [(&str, f32, f32); 4] = [(tn!("标准"), 12.0, 0.0), (tn!("高"), 24.0, 0.0), (tn!("极高"), 100.0, 0.0), (tn!("暴力"), 100.0, 0.03)];


pub fn create(mode: DenoiseMode, plugin_path: &str, model_path: &str, dfn_level: u8) -> Result<Option<Box<dyn Denoiser>>, String> {
    Ok(match mode {
        #[cfg(feature = "dfn")]
        DenoiseMode::Dfn3 => Some(Box::new(Dfn3::new(dfn_level)?)),
        #[cfg(not(feature = "dfn"))]
        DenoiseMode::Dfn3 => {
            let _ = dfn_level;
            Some(Box::new(Rnnoise2::new()?))
        }
        DenoiseMode::Off => None,
        DenoiseMode::Rnnoise => Some(Box::new(Rnnoise::new())),
        DenoiseMode::Rnnoise2 => Some(Box::new(Rnnoise2::new()?)),
        DenoiseMode::Plugin => {
            if plugin_path.trim().is_empty() {
                return Err(tr("请先填写降噪插件 DLL 路径").into());
            }
            Some(Box::new(Plugin::load(Path::new(plugin_path.trim()), model_path.trim())?))
        }
    })
}

// ------------------------------------------------------------ DeepFilterNet3（crates/deep_filter，v0.5.6）
// 手机版不带（第 100 项：模型和推理库占 20 多 MB；选了 DeepFilterNet3 时用 RNNoise 新版代替）
#[cfg(feature = "dfn")]
mod dfn {
use super::*;

/// DeepFilterNet3 的模型对象不能跨线程搬：放在自己的线程里加载、处理，每帧通过通道送过去拿回来（只多几微秒）。
/// 加载要一两秒，加载好之前先用 RNNoise 新版；一帧 8 ms 还没回来就这一帧用 RNNoise 新版，处理平均超过 7 ms（一帧 10 ms）就整个退回
pub struct Dfn3 {
    tx: std::sync::mpsc::Sender<Vec<f32>>,
    rx: std::sync::mpsc::Receiver<Vec<f32>>,
    /// 模型线程加载的结果（第 82 项：界面随时能读到，不用等处理声音）：None = 还在加载
    status: Arc<Mutex<Option<Result<(), String>>>>,
    ready: bool,
    fallback: Rnnoise2,
    level: u8,
    /// 退回 RNNoise 的原因
    gave_up: Option<String>,
    timing: (Duration, u32),
    late: u32,
    /// 一帧最多等模型多久（平时 8 ms，超过就用 RNNoise 顶上）
    pub(super) wait: Duration,
}

impl Dfn3 {
    pub fn new(level: u8) -> Result<Self, String> {
        let level = level.min(DFN_LEVELS.len() as u8 - 1);
        let (_, lim, pf) = DFN_LEVELS[level as usize];
        let (tx, frames_rx) = std::sync::mpsc::channel::<Vec<f32>>();
        let (out_tx, rx) = std::sync::mpsc::channel::<Vec<f32>>();
        let status: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));
        let st_tx = status.clone();
        std::thread::Builder::new()
            .name("dfn3".into())
            .spawn(move || {
                use deep_filter::tract::{DfParams, DfTract, RuntimeParams};
                let mut rp = RuntimeParams::default_with_ch(1).with_atten_lim(lim);
                if pf > 0.0 {
                    rp = rp.with_post_filter(pf);
                }
                let m = std::panic::catch_unwind(|| DfTract::new(DfParams::default(), &rp).map_err(|e| e.to_string()))
                    .unwrap_or_else(|_| Err(tr("模型加载出错").into()))
                    .and_then(|m| if m.hop_size == CAPTURE_FRAME && m.sr == 48_000 { Ok(m) } else { Err(tr!("模型帧长 {0} / 采样率 {1} 不对", "0" => m.hop_size, "1" => m.sr)) });
                let mut m = match m {
                    Ok(m) => {
                        *st_tx.lock().unwrap() = Some(Ok(()));
                        m
                    }
                    Err(e) => {
                        *st_tx.lock().unwrap() = Some(Err(e));
                        return;
                    }
                };
                let mut inb = ndarray::Array2::<f32>::zeros((1, CAPTURE_FRAME));
                let mut outb = ndarray::Array2::<f32>::zeros((1, CAPTURE_FRAME));
                // 降噪器被换掉（发送端没了）就结束
                while let Ok(mut f) = frames_rx.recv() {
                    for (d, s) in inb.iter_mut().zip(f.iter()) {
                        *d = *s;
                    }
                    if m.process(inb.view(), outb.view_mut()).is_err() {
                        return;
                    }
                    for (d, s) in f.iter_mut().zip(outb.iter()) {
                        *d = s.clamp(-1.0, 1.0);
                    }
                    if out_tx.send(f).is_err() {
                        return;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { tx, rx, status, ready: false, fallback: Rnnoise2::new()?, level, gave_up: None, timing: (Duration::ZERO, 0), late: 0, wait: Duration::from_millis(8) })
    }
}

impl Denoiser for Dfn3 {
    fn process(&mut self, frame: &mut [f32]) {
        if !self.ready && self.gave_up.is_none() {
            match self.status.lock().unwrap().clone() {
                Some(Ok(())) => self.ready = true,
                Some(Err(e)) => self.gave_up = Some(e),
                None => {}
            }
        }
        if !self.ready || self.gave_up.is_some() {
            self.fallback.process(frame);
            return;
        }
        let t = Instant::now();
        if self.tx.send(frame.to_vec()).is_err() {
            self.gave_up = Some(tr("处理出错").into());
            self.fallback.process(frame);
            return;
        }
        match self.rx.recv_timeout(self.wait) {
            Ok(out) => frame.copy_from_slice(&out[..frame.len()]),
            Err(_) => {
                // 这一帧没赶上：用 RNNoise 新版顶上（之后晚到的那一帧丢掉）
                self.late += 1;
                self.fallback.process(frame);
                while self.rx.try_recv().is_ok() {}
            }
        }
        // 太慢（电脑跑不过来，会让声音断断续续）：退回 RNNoise 新版
        self.timing.0 += t.elapsed();
        self.timing.1 += 1;
        if self.timing.1 >= 300 {
            let avg = self.timing.0 / self.timing.1;
            if avg > self.wait * 7 / 8 || self.late > 15 {
                self.gave_up = Some(tr!("这台电脑跑不过来（每 10 ms 一帧要 {0} ms）", "0" => format!("{:.1}", avg.as_secs_f32() * 1000.0)));
            }
            self.timing = (Duration::ZERO, 0);
            self.late = 0;
        }
    }
    fn name(&self) -> String {
        let lv = tr(DFN_LEVELS[self.level as usize].0);
        // 还没处理过声音（没进语音频道）时也按模型线程的结果显示（第 82 项）
        let loaded = self.status.lock().unwrap().clone();
        match (&self.gave_up, self.ready, loaded) {
            (Some(e), _, _) => tr!("RNNoise 新版（DeepFilterNet3 退回了：{e}）", "e" => e),
            (None, _, Some(Err(e))) => tr!("RNNoise 新版（DeepFilterNet3 加载失败：{e}）", "e" => e),
            (None, true, _) | (None, false, Some(Ok(()))) => format!("DeepFilterNet3 · {lv}"),
            (None, false, None) => tr!("DeepFilterNet3 · {lv}（加载中，先用 RNNoise 新版）", "lv" => lv),
        }
    }
}
}
#[cfg(feature = "dfn")]
pub use dfn::Dfn3;

// ------------------------------------------------------------ RNNoise 0.2（C 库，build.rs 编进来）

#[repr(C)]
struct DenoiseStateC {
    _p: [u8; 0],
}

unsafe extern "C" {
    fn rnnoise_get_frame_size() -> i32;
    fn rnnoise_create(model: *mut core::ffi::c_void) -> *mut DenoiseStateC;
    fn rnnoise_destroy(st: *mut DenoiseStateC);
    fn rnnoise_process_frame(st: *mut DenoiseStateC, out: *mut f32, input: *const f32) -> f32;
}

pub struct Rnnoise2 {
    st: *mut DenoiseStateC,
    buf: Vec<f32>,
    out: Vec<f32>,
}

// 只在降噪那一个线程里用
unsafe impl Send for Rnnoise2 {}

impl Rnnoise2 {
    pub fn new() -> Result<Self, String> {
        let n = unsafe { rnnoise_get_frame_size() } as usize;
        if n != CAPTURE_FRAME {
            return Err(tr!("RNNoise 新版一帧 {n} 个采样，和 VOC 的 {CAPTURE_FRAME} 不一样", "n" => n, "CAPTURE_FRAME" => CAPTURE_FRAME));
        }
        let st = unsafe { rnnoise_create(std::ptr::null_mut()) };
        if st.is_null() {
            return Err(tr("RNNoise 新版初始化失败").into());
        }
        Ok(Self { st, buf: vec![0.0; CAPTURE_FRAME], out: vec![0.0; CAPTURE_FRAME] })
    }
}

impl Drop for Rnnoise2 {
    fn drop(&mut self) {
        unsafe { rnnoise_destroy(self.st) };
    }
}

impl Denoiser for Rnnoise2 {
    fn process(&mut self, frame: &mut [f32]) {
        // 和老版一样，期望 i16 量级的浮点数
        for (b, x) in self.buf.iter_mut().zip(frame.iter()) {
            *b = x * 32767.0;
        }
        unsafe { rnnoise_process_frame(self.st, self.out.as_mut_ptr(), self.buf.as_ptr()) };
        for (x, o) in frame.iter_mut().zip(&self.out) {
            *x = (o / 32767.0).clamp(-1.0, 1.0);
        }
    }
    fn name(&self) -> String {
        "RNNoise 0.2".into()
    }
}

// ------------------------------------------------------------ RNNoise（老版，nnnoiseless）

pub struct Rnnoise {
    st: Box<nnnoiseless::DenoiseState<'static>>,
    buf: Vec<f32>,
    out: Vec<f32>,
}

impl Rnnoise {
    pub fn new() -> Self {
        assert_eq!(nnnoiseless::DenoiseState::FRAME_SIZE, CAPTURE_FRAME);
        Self {
            st: nnnoiseless::DenoiseState::new(),
            buf: vec![0.0; CAPTURE_FRAME],
            out: vec![0.0; CAPTURE_FRAME],
        }
    }
}

impl Denoiser for Rnnoise {
    fn process(&mut self, frame: &mut [f32]) {
        // nnnoiseless 期望 i16 量级的浮点数
        for (b, x) in self.buf.iter_mut().zip(frame.iter()) {
            *b = x * 32767.0;
        }
        self.st.process_frame(&mut self.out, &self.buf);
        for (x, o) in frame.iter_mut().zip(&self.out) {
            *x = (o / 32767.0).clamp(-1.0, 1.0);
        }
    }
    fn name(&self) -> String {
        "RNNoise".into()
    }
}

// ------------------------------------------------------------ DLL 插件

type AbiVersionFn = unsafe extern "C" fn() -> u32;
type NameFn = unsafe extern "C" fn() -> *const c_char;
type CreateFn = unsafe extern "C" fn(*const c_char, u32, u32, *mut c_char, u32) -> *mut c_void;
type ProcessFn = unsafe extern "C" fn(*mut c_void, *const f32, *mut f32, u32) -> i32;
type DestroyFn = unsafe extern "C" fn(*mut c_void);

pub struct Plugin {
    handle: *mut c_void,
    process: ProcessFn,
    destroy: DestroyFn,
    name: String,
    out: Vec<f32>,
    /// 出错停用时插件返回的错误码
    failed: Option<i32>,
    // 必须最后释放：函数指针依赖它
    _lib: libloading::Library,
}

// 句柄只会被持有它的那一个线程使用（通过 DenoiseSlot 的 Mutex 串行访问）
unsafe impl Send for Plugin {}

fn open_library(path: &Path) -> Result<libloading::Library, libloading::Error> {
    #[cfg(windows)]
    unsafe {
        // 让插件依赖的其他 DLL（比如 Krisp SDK 本体）从插件所在目录加载
        libloading::os::windows::Library::load_with_flags(
            path,
            libloading::os::windows::LOAD_WITH_ALTERED_SEARCH_PATH,
        )
        .map(Into::into)
    }
    #[cfg(not(windows))]
    unsafe {
        libloading::Library::new(path)
    }
}

impl Plugin {
    pub fn load(path: &Path, model_path: &str) -> Result<Self, String> {
        let lib = open_library(path).map_err(|e| tr!("加载插件失败：{e}", "e" => e))?;
        unsafe {
            let abi: AbiVersionFn = *lib
                .get(b"voc_denoise_abi_version\0")
                .map_err(|_| tr("这不是VOC的降噪插件（缺少 voc_denoise_abi_version）").to_string())?;
            let v = abi();
            if v != PLUGIN_ABI_VERSION {
                return Err(tr!("插件接口版本 {v} 与客户端 {PLUGIN_ABI_VERSION} 不兼容", "v" => v, "PLUGIN_ABI_VERSION" => PLUGIN_ABI_VERSION));
            }
            let create: CreateFn = *lib.get(b"voc_denoise_create\0").map_err(|e| e.to_string())?;
            let process: ProcessFn = *lib.get(b"voc_denoise_process\0").map_err(|e| e.to_string())?;
            let destroy: DestroyFn = *lib.get(b"voc_denoise_destroy\0").map_err(|e| e.to_string())?;
            let name = match lib.get::<NameFn>(b"voc_denoise_name\0") {
                Ok(f) => {
                    let p = f();
                    if p.is_null() { tr("插件").into() } else { CStr::from_ptr(p).to_string_lossy().into_owned() }
                }
                Err(_) => tr("插件").into(),
            };

            let model = CString::new(model_path).map_err(|_| tr("模型路径包含非法字符"))?;
            let mut err = vec![0u8; 512];
            let handle = create(
                model.as_ptr(),
                CAPTURE_RATE,
                CAPTURE_FRAME as u32,
                err.as_mut_ptr() as *mut c_char,
                err.len() as u32,
            );
            if handle.is_null() {
                let msg = CStr::from_bytes_until_nul(&err)
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                return Err(tr!("{name} 初始化失败：{0}", "name" => name, "0" => if msg.is_empty() { tr("未知错误") } else { &msg }));
            }
            Ok(Self { handle, process, destroy, name, out: vec![0.0; CAPTURE_FRAME], failed: None, _lib: lib })
        }
    }
}

impl Denoiser for Plugin {
    fn process(&mut self, frame: &mut [f32]) {
        if self.failed.is_some() {
            return; // 出错后直接透传原声，保证还能说话
        }
        let rc = unsafe { (self.process)(self.handle, frame.as_ptr(), self.out.as_mut_ptr(), frame.len() as u32) };
        if rc == 0 {
            frame.copy_from_slice(&self.out[..frame.len()]);
        } else {
            crate::applog::log(format!("降噪插件 {} 返回错误 {rc}，已停用，之后发的是没降噪的原声", self.name));
            self.failed = Some(rc);
        }
    }
    fn name(&self) -> String {
        self.name.clone()
    }
    fn error(&self) -> Option<String> {
        self.failed.map(|rc| tr!("降噪插件「{name}」出错（错误码 {rc}），已经停用，现在发出去的是没降噪的原声。可以在设置里重新加载插件，或者换成内置的降噪", "name" => self.name, "rc" => rc))
    }
}

impl Drop for Plugin {
    fn drop(&mut self) {
        unsafe { (self.destroy)(self.handle) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rnnoise_removes_fan_noise() {
        let mut d = Rnnoise::new();
        let mut seed = 1u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        };
        let (mut e_in, mut e_out) = (0.0f32, 0.0f32);
        let mut lp = 0.0f32;
        for i in 0..600 {
            let mut f: Vec<f32> = (0..CAPTURE_FRAME)
                .map(|_| {
                    lp += (rnd() - lp) * 0.05; // 低通，模拟风扇/空调这类低频噪声
                    lp * 0.1
                })
                .collect();
            let before: f32 = f.iter().map(|x| x * x).sum();
            d.process(&mut f);
            if i > 300 {
                e_in += before;
                e_out += f.iter().map(|x| x * x).sum::<f32>();
            }
        }
        eprintln!("noise in={e_in} out={e_out} ({:.1} dB)", 10.0 * (e_out / e_in).log10());
        assert!(e_out < e_in * 0.1, "noise not reduced: in={e_in} out={e_out}");
    }

    /// 需要先 `cargo build -p voc-denoise-example`，再设置 VOC_TEST_PLUGIN 为生成的 DLL 路径
    #[test]
    fn example_plugin_loads() {
        let Ok(path) = std::env::var("VOC_TEST_PLUGIN") else {
            eprintln!("跳过：未设置 VOC_TEST_PLUGIN");
            return;
        };
        let mut p = Plugin::load(Path::new(&path), "").expect("load plugin");
        assert_eq!(p.name(), "示例插件（音量减半）");
        let mut f = vec![0.5f32; CAPTURE_FRAME];
        p.process(&mut f);
        assert!(f.iter().all(|x| (*x - 0.25).abs() < 1e-6));
        drop(p);
        assert!(Plugin::load(Path::new(&path), "fail").err().unwrap().contains("故意失败"));
        // 用到一半出错：换回原声，而且说得出来
        let mut p = Plugin::load(Path::new(&path), "break").expect("load plugin");
        assert!(p.error().is_none());
        let mut f = vec![0.5f32; CAPTURE_FRAME];
        p.process(&mut f);
        p.process(&mut f);
        assert!(f.iter().all(|x| *x == 0.5));
        assert!(p.error().unwrap().contains("-7"), "{:?}", p.error());
    }

    /// 用 MSVC 编译 plugins/krisp_shim 模板后，设置 VOC_TEST_KRISP_SHIM 指向 DLL
    #[test]
    fn krisp_shim_template_loads() {
        let Ok(path) = std::env::var("VOC_TEST_KRISP_SHIM") else {
            eprintln!("跳过：未设置 VOC_TEST_KRISP_SHIM");
            return;
        };
        let err = Plugin::load(Path::new(&path), "").err().unwrap();
        assert!(err.contains("模型文件路径"), "{err}");
        let mut p = Plugin::load(Path::new(&path), "model.kef").expect("load");
        assert_eq!(p.name(), "Krisp");
        let mut f = vec![0.3f32; CAPTURE_FRAME];
        p.process(&mut f);
        assert!(f.iter().all(|x| *x == 0.3)); // 模板未接 SDK，透传
    }
}

#[cfg(test)]
mod rnnoise2_tests {
    use super::*;

    /// 白噪声：新版、老版都应该压下去很多（新版的 C 库确实编进来、能跑）
    #[test]
    fn rnnoise2_suppresses_white_noise() {
        let mut x = 12345u32;
        let mut noise = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as f32 / u32::MAX as f32 - 0.5) * 0.2
        };
        let frames: Vec<Vec<f32>> = (0..300).map(|_| (0..CAPTURE_FRAME).map(|_| noise()).collect()).collect();
        let energy = |d: &mut dyn Denoiser| {
            let mut e = 0.0f64;
            for (i, f) in frames.iter().enumerate() {
                let mut f = f.clone();
                d.process(&mut f);
                if i >= 100 {
                    e += f.iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
                }
            }
            e
        };
        let input: f64 = frames[100..].iter().flatten().map(|v| (*v as f64).powi(2)).sum();
        let new = energy(&mut Rnnoise2::new().unwrap());
        let old = energy(&mut Rnnoise::new());
        eprintln!("白噪声剩下：新版 {:.1} dB，老版 {:.1} dB", 10.0 * (new / input).log10(), 10.0 * (old / input).log10());
        assert!(new < input * 0.1, "new RNNoise should cut white noise by >10 dB");
    }

    /// 第 82 项：没处理过声音（没进语音频道）时，名字也要从「加载中」变成加载好
    #[cfg(feature = "dfn")]
    #[test]
    fn dfn3_status_without_audio() {
        let d = Dfn3::new(1).unwrap();
        assert!(d.name().contains("加载中") || d.name() == "DeepFilterNet3 · 高", "{}", d.name());
        let t = Instant::now();
        while d.name().contains("加载中") {
            assert!(t.elapsed() < Duration::from_secs(30), "{}", d.name());
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(d.name(), "DeepFilterNet3 · 高");
    }

    /// DeepFilterNet3：加载好之后压白噪声，并量每帧多久（一帧 10 ms，要远小于它）
    #[cfg(feature = "dfn")]
    #[test]
    fn dfn3_loads_and_suppresses() {
        let mut x = 777u32;
        let mut noise = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as f32 / u32::MAX as f32 - 0.5) * 0.2
        };
        for level in [0u8, 3] {
            let mut d = Dfn3::new(level).unwrap();
            // 这里测的是模型压不压得住噪声，不是电脑快不快：别的测试占着 CPU 时也等它算完（以前赶不上就退回 RNNoise，偶尔失败）
            d.wait = Duration::from_secs(20);
            let t = Instant::now();
            while !d.name().starts_with("DeepFilterNet3 · ") || d.name().contains("加载中") {
                let mut f: Vec<f32> = (0..CAPTURE_FRAME).map(|_| noise()).collect();
                d.process(&mut f);
                assert!(t.elapsed() < Duration::from_secs(30), "load: {}", d.name());
                std::thread::sleep(Duration::from_millis(5));
            }
            eprintln!("DeepFilterNet3 加载用了 {:.1} 秒", t.elapsed().as_secs_f32());
            let (mut ein, mut eout) = (0f64, 0f64);
            let t = Instant::now();
            for i in 0..400 {
                let mut f: Vec<f32> = (0..CAPTURE_FRAME).map(|_| noise()).collect();
                if i >= 100 {
                    ein += f.iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
                }
                d.process(&mut f);
                if i >= 100 {
                    eout += f.iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
                }
            }
            let per = t.elapsed().as_secs_f32() * 1000.0 / 400.0;
            eprintln!("DeepFilterNet3「{}」：白噪声剩下 {:.1} dB，每帧 {per:.2} ms（{}）", DFN_LEVELS[level as usize].0, 10.0 * (eout / ein).log10(), d.name());
            assert!(d.name().starts_with("DeepFilterNet3"), "{}", d.name());
            assert!(eout < ein * 0.5);
        }
    }
}

// ------------------------------------------------------------ 自动灵敏度用的人声概率（第 98-8 项）

/// 只用来判断「是不是人在说话」的 RNNoise（输出丢掉，只要它算的人声概率）。降噪关着也能用，开销很小
pub struct VadProbe(Rnnoise2);

impl VadProbe {
    pub fn new() -> Option<Self> {
        Rnnoise2::new().ok().map(Self)
    }

    /// 一帧（CAPTURE_FRAME 个样本，48 kHz 单声道）是人声的概率 0～1
    pub fn prob(&mut self, frame: &[f32]) -> f32 {
        let r = &mut self.0;
        for (b, x) in r.buf.iter_mut().zip(frame.iter()) {
            *b = x * 32767.0;
        }
        unsafe { rnnoise_process_frame(r.st, r.out.as_mut_ptr(), r.buf.as_ptr()) }.clamp(0.0, 1.0)
    }
}

// ------------------------------------------------------------ 压键盘 / 鼠标声（第 98-11 项）

/// 瞬态抑制：按 1 ms 一块看能量，突然比最近的平均高 10 dB 以上、而且主要是高频（敲键盘、点鼠标那种「咔」；
/// 说话开头的能量主要在低频，不算）就压下去：
/// 不在说话时压 20 dB，说话时只压 6 dB（不伤人声）；压住约 30 ms，再用约 40 ms 慢慢放开。
/// 没有前瞻（不加延迟），所以冲击声最开头约 1 ms 会漏过去；剩下的大部分能压掉
pub struct KeyClick {
    avg: f32,
    gain: f32,
    target: f32,
    hold: u32,
    /// 上一块最后一个样本（算相邻差分用）
    last: f32,
}

const KC_BLOCK: usize = 48; // 1 ms @ 48 kHz

impl Default for KeyClick {
    fn default() -> Self {
        Self { avg: 1e-6, gain: 1.0, target: 1.0, hold: 0, last: 0.0 }
    }
}

impl KeyClick {
    /// voice_prob：这一帧是人声的概率（[`VadProbe::prob`]）
    pub fn process(&mut self, frame: &mut [f32], voice_prob: f32) {
        for block in frame.chunks_mut(KC_BLOCK) {
            let e = block.iter().map(|x| x * x).sum::<f32>() / block.len() as f32;
            // 高频占比：相邻样本差分的能量 / 能量（纯正弦 = 4·sin²(ω/2)：人声 3 kHz 以下 < 0.15，咔哒声 > 0.35）
            let mut prev = self.last;
            let d = block.iter().map(|x| {
                let v = x - prev;
                prev = *x;
                v * v
            });
            let hf = d.sum::<f32>() / block.len() as f32 / e.max(1e-12);
            self.last = *block.last().unwrap_or(&0.0);
            if e > self.avg * 10.0 && e > 1e-6 && hf > 0.35 {
                self.target = if voice_prob >= 0.5 { 0.5 } else { 0.1 };
                self.hold = 30;
            } else if self.hold > 0 {
                self.hold -= 1;
            } else {
                self.target = 1.0;
            }
            let start = self.gain;
            // 压：立刻；放：每毫秒走剩下的 10%（约 40 ms 回到原样）
            let end = if self.target < self.gain { self.target } else { self.gain + (self.target - self.gain) * 0.1 };
            let n = block.len() as f32;
            for (i, x) in block.iter_mut().enumerate() {
                *x *= start + (end - start) * (i as f32 + 1.0) / n;
            }
            self.gain = end;
            // 平均能量只按「没被当成冲击」的部分慢慢跟，冲击本身不把平均拉高
            let e_for_avg = e.min(self.avg * 3.0);
            self.avg = self.avg * 0.95 + e_for_avg * 0.05;
        }
    }
}

#[cfg(test)]
mod keyclick_tests {
    use super::*;

    #[test]
    fn clicks_are_pushed_down_and_steady_sound_is_not() {
        // 稳定的底噪 + 中间一下「咔」
        let mut kc = KeyClick::default();
        let tone = |i: usize| 0.01 * ((i as f32) * 0.07).sin();
        let mut warm: Vec<f32> = (0..4800).map(tone).collect();
        kc.process(&mut warm, 0.0);
        let mut f: Vec<f32> = (0..480).map(|i| tone(i) + if (100..400).contains(&i) { 0.6 * ((i as f32) * 1.3).sin() } else { 0.0 }).collect();
        let before: f32 = f[150..400].iter().map(|x| x * x).sum();
        kc.process(&mut f, 0.0);
        let after: f32 = f[150..400].iter().map(|x| x * x).sum();
        assert!(after < before * 0.05, "click energy {before} -> {after}");
        // 说话开头（低频、突然变大）不当成咔哒声
        let mut kc4 = KeyClick::default();
        let mut w4: Vec<f32> = (0..4800).map(tone).collect();
        kc4.process(&mut w4, 0.0);
        let mut v: Vec<f32> = (0..480).map(|i| tone(i) + if i >= 100 { 0.5 * ((i as f32) * 0.03).sin() } else { 0.0 }).collect();
        let vb: f32 = v[150..400].iter().map(|x| x * x).sum();
        kc4.process(&mut v, 0.0);
        let va: f32 = v[150..400].iter().map(|x| x * x).sum();
        assert!(va > vb * 0.95, "voice onset kept: {vb} -> {va}");
        // 说话时压得轻
        let mut kc2 = KeyClick::default();
        let mut w2: Vec<f32> = (0..4800).map(tone).collect();
        kc2.process(&mut w2, 0.9);
        let mut g: Vec<f32> = (0..480).map(|i| tone(i) + if (100..400).contains(&i) { 0.6 * ((i as f32) * 1.3).sin() } else { 0.0 }).collect();
        kc2.process(&mut g, 0.9);
        let after2: f32 = g[150..400].iter().map(|x| x * x).sum();
        assert!(after2 > after * 5.0 && after2 < before);
        // 稳定的声音（没有冲击）几乎不变
        let mut kc3 = KeyClick::default();
        let mut s: Vec<f32> = (0..9600).map(|i| 0.3 * ((i as f32) * 0.05).sin()).collect();
        let orig = s.clone();
        kc3.process(&mut s, 0.0);
        let diff: f32 = s[4800..].iter().zip(&orig[4800..]).map(|(a, b)| (a - b).abs()).sum::<f32>() / 4800.0;
        assert!(diff < 1e-3, "{diff}");
    }
}
