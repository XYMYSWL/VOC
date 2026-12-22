#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autostart;
mod glass;
mod speedtest;
mod hotkey;
mod icons;
mod images;
mod notify;
mod nv12view;
mod overlay;
mod rcinject;
mod theme;
mod tray;
mod update;
mod wifi;

// 网络、加密、语音、音频、降噪、文件传输、屏幕共享收发都在 voc-core 里（第 100 项，手机版共用）
use voc_core::{applog, audio, camera, denoise, e2e, filexfer, loopback, mf, net, netcheck, pathcache, secret, streams, test_env, traffic, video, voice, vrecv};

use eframe::egui;
use std::sync::Arc;

/// 一个系统字体文件：只映射进来，用到哪页系统才读哪页（微软雅黑一个就 19 MB，全读进内存太占地方）
struct FontFile(memmap2::Mmap);
impl AsRef<[u8]> for FontFile {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}
fn system_font(path: &str, dy: f32) -> Option<Arc<egui::FontData>> {
    let f = std::fs::File::open(path).ok()?;
    // SAFETY: 系统字体文件，运行中不会被改写（Windows 更新字体要重启才换）
    let map = unsafe { memmap2::Mmap::map(&f) }.ok()?;
    let tweak = egui::FontTweak { y_offset_factor: dy, ..Default::default() };
    Some(Arc::new(egui::FontData::from_blob(Arc::new(FontFile(map)), 0).tweak(tweak)))
}

/// 界面字体（第 110-C-3 项）。egui 自带字体不含中文，也没有粗体，都从系统字体里取：
/// - 正文：中文、英文界面用微软雅黑（它的英文数字就是 Segoe UI 的样子）；日文界面英文用 Segoe UI，假名汉字用 Yu Gothic，简体字（别人的昵称、聊天）用雅黑补
/// - 「bold」：同一组字体的粗体；「num」：航站主题的数字用 Bahnschrift
///
/// 换语言时再调一次。
pub fn setup_fonts(ctx: &egui::Context) {
    // 往下挪多少（字号的比例）：Yu Gothic / Meiryo 的行距参数和微软雅黑差很多，
    // egui 按各自的参数摆字，不挪的话假名、日文汉字会比旁边的中文 / 英文高一截（0.5 ×（雅黑 − 该字体）的 (ascent+descent−lineGap)/em）
    type List = &'static [(&'static str, f32)];
    const JA: List = &[
        ("C:\\Windows\\Fonts\\YuGothM.ttc", 0.319),
        ("C:\\Windows\\Fonts\\meiryo.ttc", 0.088),
        ("C:\\Windows\\Fonts\\msgothic.ttc", 0.039),
        ("/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc", 0.0),
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0.0),
    ];
    const JA_BOLD: List = &[("C:\\Windows\\Fonts\\YuGothB.ttc", 0.319), ("C:\\Windows\\Fonts\\meiryob.ttc", 0.088)];
    const CJK: List = &[
        ("C:\\Windows\\Fonts\\msyh.ttc", 0.0),
        ("C:\\Windows\\Fonts\\msyh.ttf", 0.0),
        ("C:\\Windows\\Fonts\\simhei.ttf", 0.0),
        ("C:\\Windows\\Fonts\\simsun.ttc", 0.0),
        ("/System/Library/Fonts/PingFang.ttc", 0.0),
        ("/System/Library/Fonts/STHeiti Medium.ttc", 0.0),
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0.0),
        ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 0.0),
        ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0.0),
    ];
    const CJK_BOLD: List = &[("C:\\Windows\\Fonts\\msyhbd.ttc", 0.0), ("C:\\Windows\\Fonts\\msyhbd.ttf", 0.0)];
    const LATIN: List = &[("C:\\Windows\\Fonts\\segoeui.ttf", 0.0)];
    const LATIN_BOLD: List = &[("C:\\Windows\\Fonts\\seguisb.ttf", 0.0), ("C:\\Windows\\Fonts\\segoeuib.ttf", 0.0)];
    const NUM: List = &[("C:\\Windows\\Fonts\\bahnschrift.ttf", 0.204)];

    let mut fonts = egui::FontDefinitions::default();
    let ja = voc_i18n::current() == voc_i18n::Lang::Ja;
    let mut load = |name: &str, list: List| -> Option<String> {
        let d = list.iter().find_map(|(p, dy)| system_font(p, *dy))?;
        fonts.font_data.insert(name.into(), d);
        Some(name.to_string())
    };
    let (mut regular, mut bold) = (Vec::new(), Vec::new());
    if ja {
        regular.extend(load("latin", LATIN));
        regular.extend(load("ja", JA));
        bold.extend(load("latin-bold", LATIN_BOLD));
        bold.extend(load("ja-bold", JA_BOLD));
    }
    match load("cjk", CJK) {
        Some(n) => regular.push(n),
        None => eprintln!("未找到中文字体，中文可能显示为方块"),
    }
    bold.extend(load("cjk-bold", CJK_BOLD));
    let num = load("num", NUM);

    // egui 自带的排在后面：补表情和少见的符号
    let builtin = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
    let mono = fonts.families.get(&egui::FontFamily::Monospace).cloned().unwrap_or_default();
    let regular: Vec<String> = regular.into_iter().chain(builtin).collect();
    let chain = |head: Vec<String>, tail: &[String]| head.into_iter().chain(tail.iter().cloned()).collect::<Vec<_>>();
    fonts.families.insert(egui::FontFamily::Monospace, chain(mono, &regular));
    fonts.families.insert(egui::FontFamily::Name("bold".into()), chain(bold, &regular));
    fonts.families.insert(egui::FontFamily::Name("num".into()), chain(num.into_iter().collect(), &regular));
    fonts.families.insert(egui::FontFamily::Proportional, regular);
    ctx.set_fonts(fonts);
}

/// 托盘图标（第 99-5 项）：32 px、不带底板、五根竖线，任务栏右下角小尺寸也认得出
pub fn tray_icon() -> egui::IconData {
    let bytes: &[u8] = include_bytes!("../../../deploy/windows/Assets/tray-32.png");
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let Ok(mut reader) = dec.read_info() else { return window_icon() };
    let mut buf = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let Ok(info) = reader.next_frame(&mut buf) else { return window_icon() };
    buf.truncate(info.buffer_size());
    egui::IconData { rgba: buf, width: info.width, height: info.height }
}

/// 窗口 / 任务栏图标（与 MSIX 包里的图标相同）
pub fn window_icon() -> egui::IconData {
    let bytes: &[u8] = include_bytes!("../../../deploy/windows/Assets/icon-256.png");
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let Ok(mut reader) = dec.read_info() else { return egui::IconData::default() };
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(256 * 256 * 4)];
    let Ok(info) = reader.next_frame(&mut buf) else { return egui::IconData::default() };
    buf.truncate(info.buffer_size());
    egui::IconData { rgba: buf, width: info.width, height: info.height }
}

fn main() -> eframe::Result {
    applog::init(if update::is_packaged() { "安装版" } else { "绿色版" });
    voice::set_ptt_probe(|p| hotkey::Hotkey::unpack(p).held_now());
    applog::install_crash_restart();
    applog::start_watchdog();
    if applog::crash_count() > 0 {
        applog::log(format!("这是崩溃后自动重开的（第 {} 次）", applog::crash_count()));
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("VOC")
        .with_icon(window_icon())
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([220.0, 180.0]);
    // VOC_TEST_OFFSCREEN=1：测试客户端放到屏幕外、不抢焦点（不打扰正在用电脑的人）
    if std::env::var("VOC_SHOT").is_ok() || std::env::var_os("VOC_TEST_OFFSCREEN").is_some() {
        // 截图模式：窗口放到屏幕外、不抢焦点
        viewport = viewport.with_position([-4000.0, -4000.0]).with_active(false);
    } else if autostart::launched_at_startup() {
        // 开机自启：直接缩到托盘
        viewport = viewport.with_visible(false);
    }
    // 毛玻璃（第 59 项）：窗口要创建时就透明，云母背景才透得出来
    // VOC_SHOT_SIZE=宽x高：截图时的窗口大小（测试窄 / 矮窗口的排版）
    if let Some((w, h)) = std::env::var("VOC_SHOT_SIZE").ok().and_then(|v| {
        let (w, h) = v.split_once('x')?;
        Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))
    }) {
        viewport = viewport.with_inner_size([w, h]);
    }
    if glass::startup_enabled() {
        viewport = viewport.with_transparent(true);
    }
    // 截图指定了窗口大小时不用上次记住的窗口大小；测试 / 演示模式也不记（第 93-13 项）
    let persist_window = std::env::var_os("VOC_SHOT_SIZE").is_none() && !test_env();
    // 测试 / 演示 / 截图模式：界面状态（窗口位置、egui 内存）存到临时目录，不读也不写真实的 app.ron
    // 开发版（在 cargo 的 target 文件夹里跑）、设了 VOC_DATA_DIR 时也不碰真实的（第 108-7 项）
    let persistence_path = app::cfgstore::eframe_path();
    // 第 88 项：界面用 DX12 画（Windows 自己的图形接口；打游戏把显卡占满、驱动重置时一般比默认挑到的 Vulkan 稳），没有 DX12 时用 OpenGL；
    // 设了 WGPU_BACKEND 环境变量就照它的
    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(c) = &mut wgpu_options.wgpu_setup {
        if eframe::egui_wgpu::wgpu::Backends::from_env().is_none() {
            c.instance_descriptor.backends = eframe::egui_wgpu::wgpu::Backends::DX12 | eframe::egui_wgpu::wgpu::Backends::GL;
        }
        // 少占显存（第 113 项）：默认一次预留 128～256 MB 一大块，刚打开就占 300 多 MB；改成按需要一小块一小块地要，
        // 显存小的显卡打游戏时更不容易被挤爆
        let base = c.device_descriptor.clone();
        c.device_descriptor = std::sync::Arc::new(move |a| {
            let mut d = base(a);
            d.memory_hints = eframe::egui_wgpu::wgpu::MemoryHints::MemoryUsage;
            d
        });
    }
    let options = eframe::NativeOptions { viewport, persist_window, persistence_path, wgpu_options, ..Default::default() };
    applog::step("建窗口、初始化显卡");
    eframe::run_native("voc", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

