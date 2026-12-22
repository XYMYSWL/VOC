//! VOC 电脑版和手机版共用的核心（第 100 项）：网络、端到端加密、语音引擎、音频、降噪、文件传输、屏幕共享收发。
//!
//! 电脑版（voc-client，egui 界面）和手机版（voc-mobile，Flutter 界面）都用这里的代码；
//! Windows 专用的部分（声卡低延迟、按程序录音、截屏和显卡编解码、摄像头、文件对话框）只在 Windows 上编译，
//! 别的平台用同名的替身模块，接口一样、功能由手机系统自己的接口补上。

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

pub mod aec;
pub mod avatar;
pub mod codec;
pub mod chatcmd;
pub mod applog;
pub mod audio;
pub mod denoise;
pub mod e2e;
pub mod filexfer;
pub mod images;
pub mod net;
pub mod netcheck;
pub mod opusx;
pub mod pathcache;
pub mod portmap;
pub mod safefile;
pub mod secret;
pub mod streams;
pub mod sysmsg;
pub mod traffic;
pub mod video;
pub mod voice;
pub mod vrecv;

#[cfg(windows)]
pub mod camera;
#[cfg(windows)]
pub mod loopback;
/// 手机版：系统录到的声音由手机端推进来
#[cfg(not(windows))]
#[path = "loopback_push.rs"]
pub mod loopback;
#[cfg(windows)]
pub mod mf;
#[cfg(windows)]
pub mod wasapi_ll;

/// 有新东西要显示时叫醒界面（电脑版：egui 的 request_repaint；手机版：通知 Flutter）
pub type Wake = Arc<dyn Fn() + Send + Sync>;

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// 手机版启动时设：应用自己的数据文件夹（日志、缓存放在它下面的 VOC 里）。电脑版不设，用 %LOCALAPPDATA%
pub fn set_data_dir(dir: PathBuf) {
    let _ = DATA_DIR.set(dir);
}

/// 放 VOC 文件夹的地方：手机版设过的，否则测试 / 开发版自己的，否则 %LOCALAPPDATA%
pub fn local_data_dir() -> Option<PathBuf> {
    DATA_DIR.get().cloned().or_else(data_override).or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
}

/// 不用真实数据文件夹的情况（第 108-7 项：以前忘了设测试用的环境变量，就会读写用户真实的设置、去查更新）：
/// - 设了 VOC_DATA_DIR：设置、日志、缓存都放那里
/// - 从 cargo 的 target 文件夹里直接跑的（开发、自动测试）：放 `target/voc-dev-data`。真要用真实设置时设 VOC_REAL_DATA=1
pub fn data_override() -> Option<PathBuf> {
    static O: OnceLock<Option<PathBuf>> = OnceLock::new();
    O.get_or_init(|| {
        if let Some(d) = std::env::var_os("VOC_DATA_DIR").filter(|d| !d.is_empty()) {
            return Some(PathBuf::from(d));
        }
        if std::env::var_os("VOC_REAL_DATA").is_some() {
            return None;
        }
        // cargo 会在 target 里放一个 CACHEDIR.TAG；发给用户的程序旁边没有
        let exe = std::env::current_exe().ok()?;
        let target = exe.ancestors().skip(1).find(|d| d.join("CACHEDIR.TAG").is_file()).map(|t| t.join("voc-dev-data"));
        // 测试程序被复制到别处运行：也不碰真实数据
        target.or_else(|| cfg!(test).then(|| std::env::temp_dir().join("voc-dev-data")))
    })
    .clone()
}

/// 自动登录 / 演示 / 截图这些测试环境：不读写真实的配置和缓存
pub fn test_env() -> bool {
    ["VOC_AUTOLOGIN", "VOC_DEMO", "VOC_SHOT"].iter().any(|k| std::env::var_os(k).is_some())
}
