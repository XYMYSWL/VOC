//! 检查更新：读 GitHub Releases 的最新版本号，比当前版本新就提示。
//! 安装版（MSIX）还可以「一键更新」：下载 Release 里的 VOC-Setup.exe，核对 GitHub 给出的 SHA-256，运行它并退出客户端。
//! 只发匿名的 HTTPS GET（User-Agent 是固定的 "VOC-update-check"），不上传任何本机信息。
//!
//! 中国大陆加速：打开后安装程序也从 GitHub 加速镜像（[`MIRRORS`]，把 GitHub 地址拼在镜像地址后面）下载。
//! 第 107 项起所有地址同时探一下（只要开头 1 KB），谁先应答先用谁，一个不行换下一个；
//! 没开加速时直连 GitHub 优先。Windows 开了系统代理时也经系统代理连 GitHub。版本号和 SHA-256 仍然从 GitHub 官方接口取，
//! 镜像只负责传文件，文件对不上 SHA-256 就丢掉——所以没有 SHA-256 的版本不走镜像。
//! 官方接口连不上时才经镜像问版本号，这时只提示有新版本、给下载链接，不一键安装（版本信息本身没法核对）。

use voc_i18n::tr;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// GitHub 仓库（所有者/仓库名）。编译时可用环境变量 VOC_REPO 覆盖。
const PUBLIC_REPO: &str = "XYMYSWL/VOC";
pub const REPO: &str = match option_env!("VOC_REPO") {
    Some(r) => r,
    None => PUBLIC_REPO,
};
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Release 里安装程序的文件名
pub const SETUP_ASSET: &str = "VOC-Setup.exe";
/// 国内的 GitHub 加速镜像（地址前缀，后面直接拼 https://github.com/... ）。下载时同时探，谁先应答用谁；
/// 排在前面的在同时应答时优先。2026-12-21 在国内实测能下、内容核对得上的（第 107 项）；
/// ghfast.top 有的地方 DNS 直接拒绝解析，放到后面备用。不同运营方的混着排，一家出问题还有别家
pub const MIRRORS: [&str; 9] = [
    "https://gh-proxy.org/",
    "https://edgeone.gh-proxy.com/",
    "https://gh.noki.icu/",
    "https://cdn.gh-proxy.com/",
    "https://ghfile.geekertao.top/",
    "https://hk.gh-proxy.com/",
    "https://gh-proxy.com/",
    "https://ghfast.top/",
    "https://ghproxy.net/",
];

/// 一个地址最多下多久、全部地址加起来最多多久。安装包约 35 MB，1 Mbps 的网也要将近 5 分钟
const SOURCE_BUDGET: Duration = Duration::from_secs(360);
const TOTAL_BUDGET: Duration = Duration::from_secs(900);
/// 这么久一个字节都没收到就算断了，换下一个地址
const STALL: Duration = Duration::from_secs(15);

// 只转发公开 Release 资产。两个不同站点共用 Cloudflare 和 GitHub 上游。
const EXTRA_DOWNLOADS: [&str; 2] = ["https://ghproxy.sectl.cn/", "https://gh-proxy.boiltask.com/"];

/// 一个下载地址：经不经代理（系统代理 / 环境变量里的代理）
#[derive(Clone, Debug, PartialEq)]
struct Source {
    url: String,
    proxy: Option<ureq::Proxy>,
    /// 是 GitHub 自己的地址（不是镜像）
    github: bool,
}

/// 下载安装程序可以用的地址：有代理时先列「经代理连 GitHub」，再列直连 GitHub、各个镜像（镜像不经代理，本来就是国内的）。
/// 镜像只在有 SHA-256 时用（下载的文件要能核对）
fn sources(asset: &SetupAsset, proxy: Option<ureq::Proxy>) -> Vec<Source> {
    let mut v = Vec::new();
    if let Some(p) = proxy {
        v.push(Source { url: asset.url.clone(), proxy: Some(p), github: true });
    }
    v.push(Source { url: asset.url.clone(), proxy: None, github: true });
    if let Some(id) = asset.api_id {
        v.push(Source {
            url: format!("https://api.github.com/repos/{REPO}/releases/assets/{id}"),
            proxy: None, github: true,
        });
    }
    if asset.sha256.is_some() && REPO == PUBLIC_REPO {
        v.extend(MIRRORS.iter().chain(EXTRA_DOWNLOADS.iter()).map(|m| Source { url: format!("{m}{}", asset.url), proxy: None, github: false }));
    }
    v
}

/// 按探测结果排下载顺序（第 107 项）。results：按应答先后的（下标, 成功没有）；
/// 应答成功的按先后排；没应答完的按原来的顺序排后面（可能只是慢）；明确失败的（连不上、被拒、403）去掉。
/// prefer：没开加速时 GitHub 自己的地址优先（应答了就排最前）
fn arrange(n: usize, results: &[(usize, bool)], prefer_github: bool, is_github: impl Fn(usize) -> bool) -> Vec<usize> {
    let mut ok: Vec<usize> = results.iter().filter(|r| r.1).map(|r| r.0).collect();
    if prefer_github {
        let (gh, rest): (Vec<usize>, Vec<usize>) = ok.iter().partition(|&&i| is_github(i));
        ok = gh.into_iter().chain(rest).collect();
    }
    let answered: Vec<usize> = results.iter().map(|r| r.0).collect();
    ok.extend((0..n).filter(|i| !answered.contains(i)));
    ok
}

/// 同时探所有地址：只要开头 1 KB，最多等 wait。拿到想要的（开了加速：随便哪个；没开：GitHub 自己的）就不再等
fn probe_order(srcs: &[Source], accel: bool, wait: Duration) -> Vec<Source> {
    let (tx, rx) = std::sync::mpsc::channel();
    for (i, s) in srcs.iter().enumerate() {
        let (tx, s) = (tx.clone(), s.clone());
        std::thread::spawn(move || {
            let _ = tx.send((i, probe(&s)));
        });
    }
    drop(tx);
    let deadline = std::time::Instant::now() + wait;
    let mut results = Vec::new();
    while results.len() < srcs.len() {
        let Ok((i, ok)) = rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())) else { break };
        results.push((i, ok));
        if ok && (accel || srcs[i].github) {
            break;
        }
    }
    let order = arrange(srcs.len(), &results, !accel, |i| srcs[i].github);
    crate::applog::log(format!(
        "更新下载地址：{}",
        order.iter().map(|&i| short(&srcs[i])).collect::<Vec<_>>().join(" → ")
    ));
    order.into_iter().map(|i| srcs[i].clone()).collect()
}

/// 日志里的简短名字：镜像的域名，或「GitHub」「GitHub（代理）」
fn short(s: &Source) -> String {
    if s.github {
        return if s.proxy.is_some() { "GitHub（代理）".into() } else { "GitHub".into() };
    }
    s.url.split('/').nth(2).unwrap_or("?").to_string()
}

/// 探一下：能不能在几秒内连上、返回文件开头（Range 请求，不支持的会给整个文件，读 1 KB 就断开）
fn probe(s: &Source) -> bool {
    let r = agent(Some(Duration::from_secs(6)), s.proxy.clone(), !s.github)
        .get(&s.url)
        .header("Accept", "application/octet-stream")
        .header("User-Agent", "VOC-update-check")
        .header("Range", "bytes=0-1023")
        .call();
    match r {
        Ok(mut resp) => {
            let mut b = [0u8; 1024];
            resp.body_mut().as_reader().read_exact(&mut b[..2]).is_ok() && &b[..2] == b"MZ"
        }
        Err(e) => {
            if std::env::var_os("VOC_TEST_PROBE_LOG").is_some() {
                eprintln!("probe {}: {e}", short(s));
            }
            false
        }
    }
}

/// 代理：环境变量（HTTPS_PROXY / ALL_PROXY）优先，没有就用 Windows 的系统代理（第 107 项：Clash 之类开「系统代理」时，
/// 浏览器能上 GitHub、VOC 以前却连不上）
fn user_proxy() -> Option<ureq::Proxy> {
    ureq::Proxy::try_from_env().or_else(|| system_proxy().and_then(|p| ureq::Proxy::new(&p).ok()))
}

/// Windows「设置 → 网络 → 代理 → 手动设置代理」（开着才用；只认 HTTP 代理）
#[cfg(windows)]
fn system_proxy() -> Option<String> {
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    if reg_dword(KEY, "ProxyEnable")? == 0 {
        return None;
    }
    parse_proxy_server(&reg_sz(KEY, "ProxyServer")?)
}

#[cfg(not(windows))]
fn system_proxy() -> Option<String> {
    None
}

#[cfg(windows)]
fn reg_dword(key: &str, name: &str) -> Option<u32> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut v = 0u32;
    let mut len = 4u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut len))
    };
    r.is_ok().then_some(v)
}

#[cfg(windows)]
fn reg_sz(key: &str, name: &str) -> Option<String> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let mut buf = vec![0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len))
    };
    if r.is_err() {
        return None;
    }
    let n = (len as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..n]))
}

/// 系统代理的写法：「127.0.0.1:7890」（所有协议同一个），或「http=127.0.0.1:7890;https=127.0.0.1:7890;socks=…」。
/// 取 https 的，没有就 http 的；只有 socks 的不用
fn parse_proxy_server(s: &str) -> Option<String> {
    let s = s.trim();
    let pick = if s.contains('=') {
        let parts: Vec<(&str, &str)> = s.split(';').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.trim(), v.trim())).collect();
        let find = |want: &str| parts.iter().find(|(k, _)| k.eq_ignore_ascii_case(want)).map(|(_, v)| *v);
        find("https").or_else(|| find("http"))?
    } else {
        s
    };
    if pick.is_empty() {
        return None;
    }
    Some(if pick.contains("://") { pick.to_string() } else { format!("http://{pick}") })
}

/// Release 里的安装程序
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupAsset {
    pub url: String,
    /// GitHub 给出的 SHA-256（十六进制小写），老的 Release 可能没有
    pub sha256: Option<String>,
    pub size: u64,
    api_id: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available { version: String, url: String, setup: Option<SetupAsset> },
    /// 一键更新：正在下载（0–100）
    Downloading { version: String, percent: u8 },
    /// 安装程序已启动，客户端应当退出
    Launched,
    Failed(String),
}

#[derive(Clone)]
pub struct Updater {
    pub state: Arc<Mutex<UpdateState>>,
    /// 中国大陆加速（设置里的开关）
    pub accel: Arc<AtomicBool>,
}

impl Default for Updater {
    fn default() -> Self {
        Self { state: Arc::new(Mutex::new(UpdateState::Idle)), accel: Arc::new(AtomicBool::new(false)) }
    }
}

/// proxy：None = 不经代理直连（也不用环境变量里的代理）。
/// mirror：连镜像用 Windows 自己信任的根证书（和浏览器一样；第 107 项实测：好几个镜像的证书链只认得 Windows 的根证书，
/// 装了会检查 HTTPS 的杀毒软件时也是这样），镜像下来的文件照样按 GitHub 官方给的 SHA-256 核对。
/// 连 GitHub 自己（版本号和 SHA-256 从这里来）仍然只认 Mozilla 的根证书列表，更严
fn agent(global_timeout: Option<Duration>, proxy: Option<ureq::Proxy>, mirror: bool) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let roots = if mirror { RootCerts::PlatformVerifier } else { RootCerts::WebPki };
    ureq::Agent::config_builder()
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(roots).build())
        .proxy(proxy)
        .https_only(true)
        .timeout_global(global_timeout)
        .timeout_connect(Some(Duration::from_secs(4)))
        // 不能用 timeout_recv_body：那是整个文件的总时限（以前写 30 秒，网慢的人永远下不完安装包）
        .timeout_per_read(Some(STALL))
        .build()
        .into()
}

impl Updater {
    pub fn get(&self) -> UpdateState {
        self.state.lock().unwrap().clone()
    }

    /// 后台检查（不阻塞界面）
    pub fn check(&self, ctx: eframe::egui::Context) {
        {
            let mut st = self.state.lock().unwrap();
            if matches!(*st, UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Launched) {
                return;
            }
            *st = UpdateState::Checking;
        }
        let st = self.state.clone();
        let accel = self.accel.load(Ordering::Relaxed);
        std::thread::spawn(move || {
            let r = fetch_latest(accel).map(|rel| {
                if is_newer(&rel.tag, VERSION) {
                    UpdateState::Available { version: rel.tag.trim_start_matches('v').to_string(), url: rel.page, setup: rel.setup }
                } else {
                    UpdateState::UpToDate
                }
            });
            if let Err(e) = &r {
                crate::applog::log(format!("检查更新失败：{e}"));
            }
            *st.lock().unwrap() = r.unwrap_or_else(UpdateState::Failed);
            ctx.request_repaint();
        });
    }

    /// 当前状态能否一键更新（只有 MSIX 安装版、且新版带了安装程序）
    pub fn can_auto_install(&self) -> bool {
        matches!(self.get(), UpdateState::Available { setup: Some(_), .. }) && is_packaged()
    }

    /// 一键更新：下载安装程序 → 校验 → 运行。成功后状态变为 Launched，界面负责关闭窗口。
    pub fn install(&self, ctx: eframe::egui::Context) {
        let UpdateState::Available { version, setup: Some(asset), .. } = self.get() else { return };
        *self.state.lock().unwrap() = UpdateState::Downloading { version: version.clone(), percent: 0 };
        let st = self.state.clone();
        let accel = self.accel.load(Ordering::Relaxed);
        std::thread::spawn(move || {
            let progress = |p: u8| {
                *st.lock().unwrap() = UpdateState::Downloading { version: version.clone(), percent: p };
                ctx.request_repaint();
            };
            // 同时探所有地址，按应答先后下；一个不行（连不上、下载中断、校验不对）换下一个
            let deadline = std::time::Instant::now() + TOTAL_BUDGET;
            let srcs = probe_order(&sources(&asset, user_proxy()), accel, Duration::from_secs(7));
            let r = try_sources(&srcs, deadline, |s, budget| {
                progress(0);
                download(s, &asset, &version, &progress, budget)
            }).and_then(launch);
            *st.lock().unwrap() = match r {
                Ok(()) => UpdateState::Launched,
                Err(e) => {
                    crate::applog::log(format!("一键更新失败：{e}"));
                    UpdateState::Failed(tr!("更新安装失败：{e}", "e" => e))
                }
            };
            ctx.request_repaint();
        });
    }

    pub fn releases_page() -> String {
        format!("https://github.com/{REPO}/releases")
    }
}

struct Release {
    tag: String,
    page: String,
    setup: Option<SetupAsset>,
}

fn get_text(url: &str, proxy: Option<ureq::Proxy>, mirror: bool) -> Result<String, String> {
    agent(Some(Duration::from_secs(8)), proxy, mirror)
        .get(url)
        .header("User-Agent", "VOC-update-check")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())
}

// 官方网页只使用最新版本跳转，绝不从 HTML 提取可执行链接。
fn web_latest() -> Result<Release, String> {
    let response = agent(Some(Duration::from_secs(8)), None, false)
        .get(format!("{}/latest", Updater::releases_page()))
        .header("User-Agent", "VOC-update-check")
        .config().max_redirects(0).max_redirects_will_error(false).build()
        .call().map_err(|e| e.to_string())?;
    let tag = response.headers().get("location").and_then(|h| h.to_str().ok())
        .and_then(|url| url.strip_prefix(&format!("{}/tag/", Updater::releases_page())))
        .filter(|_| response.status().is_redirection()).ok_or(tr("没有找到版本号"))?;
    parse_release(&serde_json::json!({"tag_name": tag}).to_string())
}

fn fetch_latest(_accel: bool) -> Result<Release, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let proxy = user_proxy();
    let mut err = String::new();
    // 官方说最新的比我还旧（新版撤下来了，或自己编的版本）：别处也没有更新的，就按它算「已是最新」
    let mut older = None;
    for p in [proxy.clone(), None].into_iter().take(if proxy.is_some() { 2 } else { 1 }) {
        match get_text(&url, p, false).and_then(|b| parse_release(&b)) {
            Ok(r) if !is_newer(VERSION, &r.tag) => return Ok(r),
            Ok(r) => older = Some(r),
            Err(e) => err = e,
        }
    }
    // 加速开关影响下载排序。检查始终优先获取官方摘要。
    let list = format!("https://api.github.com/repos/{REPO}/releases?per_page=5");
    if let Ok(body) = get_text(&list, None, false) {
        if let Ok(items) = serde_json::from_str::<Vec<serde_json::Value>>(&body) {
            if let Some(r) = items.iter().filter_map(|v| parse_release(&v.to_string()).ok())
                .filter(|r| !is_newer(VERSION, &r.tag)).max_by_key(|r| parse(&r.tag)) {
                return Ok(r);
            }
        }
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let web = tx.clone();
    std::thread::spawn(move || { let _ = web.send((true, web_latest())); });
    if REPO == PUBLIC_REPO {
        for m in MIRRORS.into_iter().filter(|m| *m != "https://ghproxy.net/") {
            let (tx, u) = (tx.clone(), format!("{m}{url}"));
            std::thread::spawn(move || {
                let _ = tx.send((false, get_text(&u, None, true).and_then(|b| parse_release(&b))));
            });
        }
    }
    drop(tx);
    let deadline = std::time::Instant::now() + Duration::from_secs(9);
    let mut notices = Vec::new();
    while let Ok((official, result)) = rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())) {
        if official {
            if let Ok(r) = result {
                if !is_newer(VERSION, &r.tag) { return Ok(r); }
            }
        } else {
            notices.push(result);
        }
    }
    select_notice(notices.into_iter())
        .or(older)
        .ok_or_else(|| tr!("检查更新失败：{err}", "err" => err))
}

fn select_notice(results: impl Iterator<Item = Result<Release, String>>) -> Option<Release> {
    let mut r = results.flatten().filter(|r| !is_newer(VERSION, &r.tag))
        .max_by_key(|r| parse(&r.tag))?;
    r.setup = None;
    Some(r)
}

fn parse_release(body: &str) -> Result<Release, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().ok_or(tr("没有找到版本号"))?.to_string();
    let digits = tag.strip_prefix('v').unwrap_or(&tag);
    if digits.split('.').count() != 3 || digits.split('.').any(|n| !n.bytes().all(|b| b.is_ascii_digit()) || n.parse::<u64>().is_err())
        || v["draft"] == true || v["prerelease"] == true {
        return Err(tr("没有找到版本号").into());
    }
    let page = format!("{}/tag/{tag}", Updater::releases_page());
    let setup = v["assets"].as_array().and_then(|a| {
        a.iter().find(|x| x["name"].as_str() == Some(SETUP_ASSET)).and_then(|x| {
            let url = x["browser_download_url"].as_str()?;
            // 只接受 GitHub 自己的下载地址
            if url != format!("https://github.com/{REPO}/releases/download/{tag}/{SETUP_ASSET}") {
                return None;
            }
            let digest = x["digest"].as_str()?.strip_prefix("sha256:")?;
            let size = x["size"].as_u64()?;
            if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) || !(2..=512 << 20).contains(&size) {
                return None;
            }
            Some(SetupAsset {
                url: url.to_string(),
                sha256: Some(digest.to_ascii_lowercase()),
                size, api_id: x["id"].as_u64(),
            })
        })
    });
    Ok(Release { tag, page, setup })
}

fn try_sources<T>(srcs: &[Source], deadline: std::time::Instant, mut attempt: impl FnMut(&Source, Duration) -> Result<T, String>) -> Result<T, String> {
    let mut err = tr("没有可用的下载地址").to_string();
    for s in srcs {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() { break; }
        match attempt(s, remaining.min(SOURCE_BUDGET)) {
            Ok(value) => return Ok(value),
            Err(e) => err = format!("{}：{e}", short(s)),
        }
    }
    Err(err)
}

fn launch(path: std::path::PathBuf) -> Result<(), String> {
    std::process::Command::new(&path).arg("--update").arg(format!("--lang={}", voc_i18n::current().code())).spawn().map_err(|e| tr!("无法启动安装程序：{e}", "e" => e))?;
    Ok(())
}

/// 下载安装程序到临时文件夹并核对 SHA-256，返回文件路径
fn download(src: &Source, asset: &SetupAsset, version: &str, progress: &impl Fn(u8), budget: Duration) -> Result<std::path::PathBuf, String> {
    let mut resp = agent(Some(budget), src.proxy.clone(), !src.github)
        .get(&src.url)
        .header("Accept", "application/octet-stream")
        .header("User-Agent", "VOC-update-check")
        .call()
        .map_err(|e| tr!("下载失败：{e}", "e" => e))?;
    if resp.status() != 200 || resp.body().content_length().is_some_and(|n| n != asset.size) {
        return Err(tr("安装包响应无效").into());
    }
    let reader = resp.body_mut().with_config().limit(asset.size).reader();
    save_verified(reader, asset, version, progress, &std::env::temp_dir())
}

fn save_verified(mut reader: impl Read, asset: &SetupAsset, version: &str, progress: &impl Fn(u8), dir: &std::path::Path) -> Result<std::path::PathBuf, String> {
    use sha2::{Digest, Sha256};
    let total = asset.size.max(1);

    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let path = dir.join(format!("VOC-Setup-{version}-{nonce}.exe"));
    let mut file = std::fs::File::create_new(&path).map_err(|e| tr!("无法写入临时文件：{e}", "e" => e))?;
    let result = (move || {
        let mut hasher = Sha256::new();
        let (mut buf, mut done, mut last) = (vec![0u8; 64 * 1024], 0u64, 0u8);
        loop {
            let n = reader.read(&mut buf).map_err(|e| tr!("下载中断：{e}", "e" => e))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            file.write_all(&buf[..n]).map_err(|e| tr!("无法写入临时文件：{e}", "e" => e))?;
            done += n as u64;
            let p = (done * 100 / total).min(100) as u8;
            if p != last {
                last = p;
                progress(p);
            }
        }
        drop(file);
        let got = hex(&hasher.finalize());
        if !verified(asset, done, &got) {
            return Err(tr("下载的安装程序校验失败（SHA-256 不一致），已删除。请稍后重试或到 GitHub 手动下载。").into());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&path);
    }
    result.map(|_| path)
}

fn verified(asset: &SetupAsset, size: u64, digest: &str) -> bool {
    size == asset.size && asset.sha256.as_deref() == Some(digest)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// 是否以 MSIX 安装版运行（绿色版返回 false）
#[cfg(windows)]
pub fn is_packaged() -> bool {
    use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
    let mut len = 0u32;
    // 没有包身份时返回 APPMODEL_ERROR_NO_PACKAGE (15700)；有身份时因为缓冲区为空返回 ERROR_INSUFFICIENT_BUFFER (122)
    unsafe { GetCurrentPackageFullName(&mut len, None).0 != 15700 }
}

#[cfg(not(windows))]
pub fn is_packaged() -> bool {
    false
}

fn parse(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches('v').split(['.', '-']).map(|p| p.parse().unwrap_or(0)).take(3).collect()
}

/// remote 是否比 local 新（只比较数字部分 主.次.补丁）
pub fn is_newer(remote: &str, local: &str) -> bool {
    let (mut r, mut l) = (parse(remote), parse(local));
    r.resize(3, 0);
    l.resize(3, 0);
    r > l
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_notice_skips_invalid_and_stale() {
        let bad = || [Err("timeout: connect".into()), Err("429".into()), parse_release("<html>"),
            parse_release(r#"{"tag_name":"v0.0.0"}"#), parse_release(r#"{"tag_name":"../bad"}"#)];
        assert!(select_notice(bad().into_iter()).is_none());
        let mut valid = parse_release(r#"{"tag_name":"v99.0.0","html_url":"https://evil.example"}"#).unwrap();
        valid.setup = Some(SetupAsset { url: String::new(), size: 2, api_id: None, sha256: None });
        let r = select_notice(bad().into_iter().chain([Ok(valid)])).unwrap();
        assert!(r.setup.is_none());
        assert_eq!(r.page, format!("{}/tag/v99.0.0", Updater::releases_page()));
    }

    #[test]
    fn serial_download_failover() {
        let asset = SetupAsset { url: format!("https://github.com/{REPO}/releases/download/v9.0.0/{SETUP_ASSET}"),
            size: 5, sha256: Some("ab".repeat(32)), api_id: Some(123) };
        let candidates = sources(&asset, None);
        assert!(candidates[1].url.ends_with("/releases/assets/123"));
        let deadline = std::time::Instant::now() + Duration::from_secs(300);
        assert!(try_sources::<()>(&candidates, std::time::Instant::now(), |_, _| panic!("expired")).is_err());
        let mut calls = 0;
        try_sources(&candidates, deadline, |_, budget| {
            assert!(budget <= SOURCE_BUDGET);
            calls += 1;
            if calls == 1 { return Err("timeout: connect".into()); }
            let hash = if calls == 2 { "cd".repeat(32) } else { "ab".repeat(32) };
            verified(&asset, 5, &hash).then_some(()).ok_or("bad digest".into())
        }).unwrap();
        assert_eq!(calls, 3);
        assert!(!verified(&asset, 4, &"ab".repeat(32)));
        assert!(try_sources::<()>(&candidates, deadline, |_, _| Err("429".into())).is_err());
    }

    /// 网慢也要下得完：不能有整个文件的总时限，只看多久没收到数据（第 108-8 项）
    #[test]
    fn slow_downloads_are_not_cut_off() {
        for mirror in [false, true] {
            let a = agent(Some(SOURCE_BUDGET), None, mirror);
            assert_eq!(a.config().timeouts().recv_body, None);
            assert_eq!(a.config().timeout_per_read(), Some(STALL));
        }
        // 1 Mbps 下 35 MB
        assert!(SOURCE_BUDGET.as_secs() * 125_000 > 35 << 20);
        assert!(TOTAL_BUDGET >= SOURCE_BUDGET * 2);
    }

    #[test]
    fn mirror_history() {
        // raw.githubusercontent.com/XYMYSWL/VOC/v0.7.2/crates/voc-client/src/update.rs
        let released = ["https://ghfast.top/", "https://gh-proxy.com/", "https://gh-proxy.org/"];
        assert!(released.iter().all(|m| MIRRORS.contains(m)));
        assert_eq!(MIRRORS.iter().filter(|m| !released.contains(m)).count(), 6);
        let routes: std::collections::HashSet<_> = MIRRORS.into_iter().chain(EXTRA_DOWNLOADS).collect();
        assert_eq!(routes.len(), 11);
    }

    #[test]
    fn corrupt_downloads_are_removed_before_retry() {
        use sha2::{Digest, Sha256};
        let dir = std::env::temp_dir().join(format!("voc-check-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let good = b"MZvalid";
        let asset = SetupAsset { url: String::new(), size: good.len() as u64,
            sha256: Some(hex(&Sha256::digest(good))), api_id: Some(1) };
        let mut bodies = [b"<html/>".as_slice(), b"MZ", b"MZwrong", good].into_iter();
        let candidates = vec![Source { url: String::new(), proxy: None, github: true }; 4];
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let path = try_sources(&candidates, deadline, |_, _| {
            assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
            save_verified(bodies.next().unwrap(), &asset, "test", &|_| {}, &dir)
        }).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), good);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn version_compare() {
        assert!(is_newer("v0.3.0", "0.2.0"));
        assert!(is_newer("v0.2.10", "0.2.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("v0.2.0", "0.2.0"));
        assert!(!is_newer("v0.1.9", "0.2.0"));
    }

    #[test]
    fn release_parsing() {
        let ok = format!(
            r#"{{"tag_name":"v9.0.0","html_url":"https://github.com/{REPO}/releases/tag/v9.0.0","assets":[
                {{"name":"VOC.cer","browser_download_url":"https://github.com/{REPO}/releases/download/v9.0.0/VOC.cer","size":1}},
                {{"name":"VOC-Setup.exe","browser_download_url":"https://github.com/{REPO}/releases/download/v9.0.0/VOC-Setup.exe","size":123,"digest":"sha256:ABCDABCDABCDABCDABCDABCDABCDABCDABCDABCDABCDABCDABCDABCDABCDABCD"}}]}}"#
        );
        let r = parse_release(&ok).unwrap();
        assert_eq!(r.tag, "v9.0.0");
        let s = r.setup.unwrap();
        assert_eq!(s.size, 123);
        assert_eq!(s.sha256.as_deref(), Some("abcd".repeat(16).as_str()));

        // 其它域名的下载地址不接受
        let bad = r#"{"tag_name":"v9.0.0","assets":[{"name":"VOC-Setup.exe","browser_download_url":"https://evil.example/VOC-Setup.exe"}]}"#;
        assert!(parse_release(bad).unwrap().setup.is_none());
        // 没有安装程序的老 Release
        assert!(parse_release(r#"{"tag_name":"v0.2.0","assets":[]}"#).unwrap().setup.is_none());
    }

    #[test]
    fn download_sources_and_order() {
        let url = format!("https://github.com/{REPO}/releases/download/v9.0.0/VOC-Setup.exe");
        let with_hash = SetupAsset { url: url.clone(), sha256: Some("ab".into()), size: 1, api_id: None };
        let v = sources(&with_hash, None);
        assert_eq!(v.len(), MIRRORS.len() + EXTRA_DOWNLOADS.len() + 1);
        assert_eq!((v[0].url.as_str(), v[0].github), (url.as_str(), true));
        assert!(v[1..].iter().all(|s| !s.github && s.proxy.is_none() && s.url.ends_with(&url)));
        // 有代理：多一个「经代理连 GitHub」，排最前；镜像不经代理
        let p = ureq::Proxy::new("http://127.0.0.1:7890").unwrap();
        let v = sources(&with_hash, Some(p.clone()));
        assert_eq!(v.len(), MIRRORS.len() + EXTRA_DOWNLOADS.len() + 2);
        assert_eq!(v[0].proxy, Some(p));
        assert!(v[1].proxy.is_none() && v[1].github);
        // 没有 SHA-256（镜像给的文件没法核对）：只有 GitHub
        let no_hash = SetupAsset { sha256: None, ..with_hash };
        assert!(sources(&no_hash, None).iter().all(|s| s.github));


        // 排序：0 = GitHub，1..=3 镜像。镜像 2 先应答、GitHub 后应答、镜像 1 失败、镜像 3 没应答
        let res = [(2, true), (0, true), (1, false)];
        let gh = |i: usize| i == 0;
        assert_eq!(arrange(4, &res, false, gh), vec![2, 0, 3], "accel: fastest first, failed dropped, silent last");
        assert_eq!(arrange(4, &res, true, gh), vec![0, 2, 3], "no accel: GitHub first when it answers");
        // GitHub 没应答（连不上）：没开加速也先用应答了的镜像，GitHub 排在没应答的里
        assert_eq!(arrange(4, &[(3, true)], true, gh), vec![3, 0, 1, 2]);
    }

    #[test]
    fn system_proxy_formats() {
        assert_eq!(parse_proxy_server("127.0.0.1:7890").as_deref(), Some("http://127.0.0.1:7890"));
        assert_eq!(parse_proxy_server("http=127.0.0.1:1;https=127.0.0.1:2;socks=127.0.0.1:3").as_deref(), Some("http://127.0.0.1:2"));
        assert_eq!(parse_proxy_server("http=127.0.0.1:1").as_deref(), Some("http://127.0.0.1:1"));
        assert_eq!(parse_proxy_server("socks=127.0.0.1:3"), None);
        assert_eq!(parse_proxy_server("  "), None);
        assert_eq!(parse_proxy_server("http://proxy.lan:8080").as_deref(), Some("http://proxy.lan:8080"));
    }

    #[test]
    fn not_packaged_in_tests() {
        assert!(!is_packaged());
    }

    // 只读公开发行数据，禁用系统代理，模拟主源超时后只下载，不启动。
    #[test]
    #[ignore]
    fn live_public_failover() {
        assert_eq!(REPO, PUBLIC_REPO);
        let url = format!("https://api.github.com/repos/{REPO}/releases/tags/v0.7.2");
        let release = parse_release(&get_text(&url, None, false).unwrap()).unwrap();
        assert_eq!(release.tag, "v0.7.2");
        let asset = release.setup.unwrap();
        println!("official {} {:?}", asset.size, asset.sha256);
        let mut failures = Vec::new();
        for prefix in EXTRA_DOWNLOADS {
            let direct = Source { url: asset.url.clone(), proxy: None, github: true };
            let mirror = Source { url: format!("{prefix}{}", asset.url), proxy: None, github: false };
            let result = try_sources(&[direct, mirror], std::time::Instant::now() + Duration::from_secs(60), |s, budget| {
                if s.github { return Err("timeout: connect".into()); }
                download(s, &asset, "test", &|_| {}, budget.min(Duration::from_secs(60)))
            });
            match result {
                Ok(path) => {
                    std::fs::remove_file(path).unwrap();
                    println!("{prefix} verified");
                }
                Err(e) => { println!("{prefix} {e}"); failures.push(prefix); }
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    }

    /// 真实探各个镜像、按顺序下最新版的安装程序并核对 SHA-256（不运行）：
    /// cargo test -p voc-client live_mirrors -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_mirrors() {
        let r = fetch_latest(false).unwrap();
        let asset = r.setup.expect("latest release has VOC-Setup.exe with sha256");
        for s in sources(&asset, user_proxy()) {
            let t = std::time::Instant::now();
            println!("{:<26} probe {:<5} {:>5} ms", short(&s), probe(&s), t.elapsed().as_millis());
        }
        for accel in [true, false] {
            let order = probe_order(&sources(&asset, user_proxy()), accel, Duration::from_secs(7));
            println!("accel={accel}: {}", order.iter().map(short).collect::<Vec<_>>().join(" → "));
            let t = std::time::Instant::now();
            let path = order.iter().find_map(|s| download(s, &asset, "live-test", &|_| {}, Duration::from_secs(120)).inspect_err(|e| println!("  {} failed: {e}", short(s))).ok()).unwrap();
            println!("  downloaded + sha256 ok in {} ms ({} bytes)", t.elapsed().as_millis(), std::fs::metadata(&path).unwrap().len());
            let _ = std::fs::remove_file(path);
        }
        // 经镜像下一次完整的（上面通常是 GitHub 最快）
        let m = sources(&asset, None).into_iter().find(|s| !s.github && probe(s)).expect("a working mirror");
        let t = std::time::Instant::now();
        let path = download(&m, &asset, "live-test", &|_| {}, Duration::from_secs(120)).unwrap();
        println!("via {}: downloaded + sha256 ok in {} ms", short(&m), t.elapsed().as_millis());
        let _ = std::fs::remove_file(path);
    }

    /// 真实访问 GitHub：cargo test -p voc-client live_fetch -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_fetch() {
        let r = fetch_latest(false).unwrap();
        println!("latest = {} {} setup = {:?}", r.tag, r.page, r.setup);
        assert!(r.tag.starts_with('v'));
    }
}
