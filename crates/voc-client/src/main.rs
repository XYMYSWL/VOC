#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod aec;
mod app;
mod applog;
mod audio;
mod autostart;
mod camera;
mod denoise;
mod glass;
mod speedtest;
mod hotkey;
mod icons;
mod images;
mod loopback;
mod streams;
mod e2e;
mod filexfer;
mod mf;
mod net;
mod netcheck;
mod notify;
mod nv12view;
mod opusx;
mod overlay;
mod pathcache;
mod portmap;
mod rcinject;
mod secret;
mod theme;
mod traffic;
mod tray;
mod update;
mod vrecv;
mod wasapi_ll;
mod wifi;
mod video;
mod voice;

use eframe::egui;
use std::sync::Arc;

/// egui 自带字体不含中文，这里从系统字体里加载一个作为后备。
/// 日本語界面（第 94 项）先用日文字体（汉字是日文字形），再用中文字体补简体字（别人的昵称、聊天）。
/// 换语言时再调一次。
pub fn setup_fonts(ctx: &egui::Context) {
    // 日文字体 + 往下挪多少（字号的比例）：Yu Gothic / Meiryo 的行距参数和微软雅黑差很多，
    // egui 按各自的参数摆字，不挪的话假名、日文汉字会比旁边的中文 / 英文高一截（0.5 ×（雅黑 − 该字体）的 (ascent+descent−lineGap)/em）
    let japanese = [
        ("C:\\Windows\\Fonts\\YuGothM.ttc", 0.319),
        ("C:\\Windows\\Fonts\\meiryo.ttc", 0.088),
        ("C:\\Windows\\Fonts\\msgothic.ttc", 0.039),
        ("/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc", 0.0),
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0.0),
    ];
    let candidates = [
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\msyh.ttf",
        "C:\\Windows\\Fonts\\simhei.ttf",
        "C:\\Windows\\Fonts\\simsun.ttc",
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    ];
    let mut fonts = egui::FontDefinitions::default();
    let mut names = Vec::new();
    if voc_i18n::current() == voc_i18n::Lang::Ja {
        if let Some((bytes, dy)) = japanese.iter().find_map(|(p, dy)| std::fs::read(p).ok().map(|b| (b, *dy))) {
            let tweak = egui::FontTweak { y_offset_factor: dy, ..Default::default() };
            fonts.font_data.insert("ja".into(), Arc::new(egui::FontData::from_owned(bytes).tweak(tweak)));
            names.push("ja");
        }
    }
    match candidates.iter().find_map(|p| std::fs::read(p).ok()) {
        Some(bytes) => {
            fonts.font_data.insert("cjk".into(), Arc::new(egui::FontData::from_owned(bytes)));
            names.push("cjk");
        }
        None => eprintln!("未找到中文字体，中文可能显示为方块"),
    }
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        let list = fonts.families.entry(family).or_default();
        list.extend(names.iter().map(|n| n.to_string()));
    }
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
    applog::init();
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
    let persistence_path = test_env().then(|| std::env::temp_dir().join("voc-test-data"));
    // 第 88 项：界面用 DX12 画（Windows 自己的图形接口；打游戏把显卡占满、驱动重置时一般比默认挑到的 Vulkan 稳），没有 DX12 时用 OpenGL；
    // 设了 WGPU_BACKEND 环境变量就照它的
    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(c) = &mut wgpu_options.wgpu_setup {
        if eframe::egui_wgpu::wgpu::Backends::from_env().is_none() {
            c.instance_descriptor.backends = eframe::egui_wgpu::wgpu::Backends::DX12 | eframe::egui_wgpu::wgpu::Backends::GL;
        }
    }
    let options = eframe::NativeOptions { viewport, persist_window, persistence_path, wgpu_options, ..Default::default() };
    applog::step("建窗口、初始化显卡");
    eframe::run_native("voc", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

/// 测试 / 演示 / 截图模式（VOC_AUTOLOGIN / VOC_DEMO / VOC_SHOT）：不读写真实电脑上的配置和缓存
pub(crate) fn test_env() -> bool {
    ["VOC_AUTOLOGIN", "VOC_DEMO", "VOC_SHOT"].iter().any(|k| std::env::var_os(k).is_some())
}
