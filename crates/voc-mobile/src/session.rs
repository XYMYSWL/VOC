//! 手机版的会话（第 100 项）：一个后台线程跑登录、频道、语音、端到端聊天，界面只读状态快照、发操作。
//! 做法和电脑版 App::poll_network 一样（同一套 voc-core）。聊天记录在 chats.rs。

use crate::chats::{missing_note, user_line, Chats, Dm, ImageView, Key, Line, Place};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use voc_core::audio::{self, AudioStreams, Mixer, Settings};
use voc_core::avatar::AvaColors;
use voc_core::denoise::{self, DenoiseMode, DenoiseSlot};
use voc_core::e2e::{BlobIn, E2e, Trust};
use voc_core::net::{self, Conn, NetEvent};
use voc_core::{applog, sysmsg, voice};
use voc_i18n::{tr, tr_dyn, Lang};
use voc_proto::e2e::{Identity, MsgCtl};
use voc_core::video::{self, Codec, ExtSharer, View};
use voc_proto::{ChannelInfo, ClientMsg, ServerMsg, UserInfo};

/// 我在共享的画面（屏幕或摄像头）：手机端的编码线程把编好的帧推进来（lib.rs 的 voc_share_push）
pub static SHARER: Mutex<Option<ExtSharer>> = Mutex::new(None);
/// 共享屏幕时的手机声音（第 106 项）：系统那边录到的声音由 voc_share_audio_push 送进来
pub static SHARE_AUDIO: Mutex<Option<voc_core::streams::External>> = Mutex::new(None);

/// 停止共享：画面和声音一起停
fn stop_sharer() -> bool {
    SHARE_AUDIO.lock().unwrap().take();
    SHARER.lock().unwrap().take().is_some()
}
/// 我在看的人的画面：手机端的解码线程从这里取帧（voc_video_pull）
pub static VIEWS: Mutex<Option<HashMap<u32, Arc<View>>>> = Mutex::new(None);

/// 看别人共享的诊断（第 105 项：iPhone 看电脑的共享一直「等画面」）：交给系统解码器的帧数、关键帧数、
/// 解出来的帧数、最近的错误码（系统解码器给的）、格式。观看页上显示，也写进诊断日志
#[derive(Default, Clone, Copy)]
pub struct WatchDiag {
    pub pulled: u32,
    pub decoded: u32,
    pub err: i32,
    pub errors: u32,
    pub codec: u8,
    pub bytes: u64,
}

pub static WATCH_DIAG: Mutex<Option<HashMap<u32, WatchDiag>>> = Mutex::new(None);

pub fn diag_update(peer: u32, f: impl FnOnce(&mut WatchDiag)) {
    let mut g = WATCH_DIAG.lock().unwrap();
    f(g.get_or_insert_with(HashMap::new).entry(peer).or_default());
}

pub fn view_of(peer: u32) -> Option<Arc<View>> {
    VIEWS.lock().unwrap().as_ref().and_then(|m| m.get(&peer).cloned())
}

/// 按键说话：界面上的按钮按着
static PTT_DOWN: AtomicBool = AtomicBool::new(false);
/// 8 套主题（mobile/lib/themes.dart，和电脑版 theme/palettes.rs 同样的顺序），默认黑白
const THEMES: u8 = 8;
const DEFAULT_THEME: u8 = 2;
/// 重新连上后，最多等这么久回到原来的频道；这段时间界面照旧显示断线前的样子
const REJOIN_WAIT: Duration = Duration::from_secs(6);

/// 麦克风重试几次还打不开时加在错误后面（第 101 项）
const MIC_HINT: &str = voc_i18n::tn!("（请确认已允许 VOC 使用麦克风：iPhone 在 设置 → 隐私与安全性 → 麦克风，安卓在 设置 → 应用 → VOC → 权限。正在打电话或别的 App 在录音时也会打不开。可以点「重试」）");

/// 界面发来的操作（JSON：{"op": "login", ...}）
#[derive(Deserialize, Debug)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Cmd {
    /// code 为空 = 用上次保存的授权码；server 可以直接是邀请码（VOC1:…）
    Login {
        server: String,
        name: String,
        #[serde(default)]
        code: String,
        #[serde(default)]
        takeover: bool,
    },
    Logout,
    Join { channel: u32 },
    Leave,
    Mute { on: bool },
    Deafen { on: bool },
    /// 按键说话模式开关；按下 / 松开
    PttMode { on: bool },
    Ptt { down: bool },
    /// all = 发给大家（服务器上所有人），否则只发给本频道（第 110-C-16 条）。
    /// reply = 回复哪条：[发送者, 编号]；文字以 / 开头是小命令（/roll /coin /pick）
    Chat {
        text: String,
        #[serde(default)]
        reply: Option<Key>,
        #[serde(default)]
        all: bool,
    },
    Dm {
        to: u32,
        text: String,
        #[serde(default)]
        reply: Option<Key>,
    },
    /// 第 104 项（手机聊天补齐）。to = 私聊对象；没有就看 all：大家 / 本频道
    Poll {
        question: String,
        options: Vec<String>,
        #[serde(default)]
        multi: bool,
        #[serde(default)]
        to: Option<u32>,
        #[serde(default)]
        all: bool,
    },
    /// 编辑 / 撤回 / 回应 / 投票：to = 私聊对象；没有 = 在「大家」和各频道里按编号找
    Edit {
        key: Key,
        text: String,
        #[serde(default)]
        to: Option<u32>,
    },
    Recall {
        key: Key,
        #[serde(default)]
        to: Option<u32>,
    },
    React {
        key: Key,
        emoji: String,
        on: bool,
        #[serde(default)]
        to: Option<u32>,
    },
    Vote {
        key: Key,
        choices: Vec<u8>,
        #[serde(default)]
        to: Option<u32>,
    },
    ClosePoll {
        key: Key,
        #[serde(default)]
        to: Option<u32>,
    },
    /// 发图片（私聊或本频道）：path 是原生那边选好、转成 JPEG 放在缓存目录里的临时文件（读完就删）
    SendImage {
        path: String,
        #[serde(default)]
        to: Option<u32>,
    },
    /// 取一张图片的数据（base64），界面显示用
    Image { key: Key },
    /// 取某人的头像（base64 + 指纹）
    Avatar { user: u32 },
    /// 调某人的音量（0～2）。kind：voice（说话，默认）/ music（他放的伴奏）/ share（他共享的声音）。
    /// save = false：滑块还在拖，先听效果，不存盘（第 109 项）
    Volume {
        user: u32,
        vol: f32,
        #[serde(default)]
        kind: String,
        #[serde(default = "yes")]
        save: bool,
    },
    /// 第 109 项：降噪开关
    Denoise { on: bool },
    /// 第 109 项：灵敏度。auto = 自动；db = 手动时的阈值（-80～-10 dB，不给就用上次的）；save 同上
    Sensitivity {
        auto: bool,
        #[serde(default)]
        db: Option<f32>,
        #[serde(default = "yes")]
        save: bool,
    },
    /// 拆开邀请码，给登录页填（不登录）
    ParseInvite { text: String },
    /// 忘掉保存的授权码
    ForgetCode,
    /// 换语言（zh / en / ja）：服务器提示、Rust 层的错误按这个翻；会记住
    Lang { code: String },
    /// 外放开关：这里只负责记住，真正切换在原生那边（第 109 项）
    Speaker { on: bool },
    /// 看了和某人的私聊：清未读
    ReadDm { peer: u32 },
    /// 看了「大家」（all）或「本频道」：清未读
    ReadChat {
        #[serde(default)]
        all: bool,
    },
    /// 第 110 项：主题（0～7）和明暗（0 跟系统 / 1 浅色 / 2 深色）
    Theme { id: u8, mode: u8 },
    /// 开始 / 停止看某人的屏幕共享或摄像头
    Watch { user: u32, on: bool },
    /// 重新打开麦克风和扬声器（第 101 项）
    RetryAudio,
    /// 界面那边的诊断信息写进日志
    Log { text: String },
    /// 取最后 300 行日志（设置 → 复制诊断日志）
    ReadLog,
    /// 核对过安全码：信任某人变了的加密身份（第 103 项）
    Trust { user: u32 },
    /// 手机端开始共享屏幕 / 摄像头（系统已经在采集、编码）：告诉服务器，准备接收编好的帧
    ShareStart {
        #[serde(default)]
        camera: bool,
        height: u32,
        fps: u32,
        bps: u32,
        /// 同时共享手机的声音（第 106 项：安卓的播放内容录制 / iPhone 录屏扩展的 App 声音已经开始）
        #[serde(default)]
        audio: bool,
    },
    /// 第 104 项：P2P 直连开关、帮队友中转开关、共享画面只走 P2P
    SetP2p { on: bool },
    SetRelay { on: bool },
    SetShareP2pOnly { on: bool },
    /// 给某个人选线路：语音 auto / direct / server，画面 auto / direct / server，不透露 IP
    SetRoute {
        user: u32,
        voice: String,
        video: String,
        #[serde(default)]
        hide_ip: bool,
    },
    ShareStop,
    /// 手机的硬件解码器能解哪些格式（h264 / hevc / av1），登录前设
    Decoders { list: Vec<String> },
}

/// 存在手机上的设置（应用私有目录，别的应用读不到）
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct Saved {
    server: String,
    name: String,
    code: String,
    device_name: String,
    identity_seed: String,
    ptt: bool,
    /// 每个服务器上记住的成员身份（防冒充）
    pins: HashMap<String, HashMap<String, String>>,
    /// 第 104 项（照电脑版）：关掉 P2P 直连（默认开）、帮队友中转语音（手机默认关，省电省流量）、共享画面只走 P2P
    no_p2p: bool,
    relay: bool,
    share_p2p_only: bool,
    /// 每个服务器上、按昵称记的手动线路（和电脑版一样的选项）
    routes: HashMap<String, HashMap<String, voice::PeerRoute>>,
    /// 第 109 项：关掉降噪（默认开）；手动灵敏度（默认自动）和它的阈值
    no_denoise: bool,
    vad_manual: bool,
    vad_db: Option<f32>,
    /// 每个人的音量 [说话, 共享的声音, 伴奏]，键见 volume_key（和电脑版第 80 项一样）
    volumes: HashMap<String, [f32; 3]>,
    /// 界面语言（zh / en / ja；空 = 跟系统）；用听筒、不外放（默认外放）
    lang: String,
    earpiece: bool,
    /// 第 110 项：主题（没选过 = 黑白）、明暗（0 跟系统 / 1 浅色 / 2 深色）
    theme: Option<u8>,
    mode: u8,
}

fn yes() -> bool {
    true
}

/// 音量记在谁头上：服务器 + 授权码编号（改名也不丢）；旧服务器没有编号，按昵称
fn volume_key(server: &str, u: &UserInfo) -> String {
    if u.tag.is_empty() {
        format!("{server}|{}", u.name)
    } else {
        format!("{server}|#{}", u.tag)
    }
}

/// 音量只能是 0～2；坏的数当 100%
fn sane_volume(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 2.0)
    } else {
        1.0
    }
}

/// 某人的三路声音在混音器里的编号：[说话, 共享的声音, 伴奏]
fn volume_ids(user: u32) -> [u32; 3] {
    use voc_core::audio::stream_mixer_id;
    [user, stream_mixer_id(voc_proto::udp::SHARE_AUDIO, user), stream_mixer_id(voc_proto::udp::MUSIC, user)]
}

/// 按记住的音量设好在线的每个人（编号每次登录都会变，所以名单一变就重设）
fn sync_volumes(s: &Live, saved: &Saved, mixer: &Mutex<Mixer>) {
    let mut m = mixer.lock().unwrap();
    for u in s.users.iter().filter(|u| u.id != s.user_id) {
        let v = saved.volumes.get(&volume_key(&s.server_key, u)).copied().unwrap_or([1.0; 3]);
        for (id, v) in volume_ids(u.id).into_iter().zip(v) {
            m.set_volume(id, sane_volume(v));
        }
    }
}

impl Saved {
    /// 手动灵敏度的阈值（dBFS）
    fn vad_db(&self) -> f32 {
        self.vad_db.filter(|v| v.is_finite()).unwrap_or(-45.0).clamp(-80.0, -10.0)
    }
    fn path(dir: &std::path::Path) -> PathBuf {
        dir.join("VOC").join("mobile.json")
    }
    /// 读设置。坏了用备份，还要告诉用户；返回 (设置, 要说的话, 这次不能保存的原因)
    fn load(dir: &std::path::Path) -> (Saved, Option<String>, Option<String>) {
        let l = voc_core::safefile::load_json::<Saved>(&Self::path(dir));
        let note = if l.value.is_none() && l.broken.is_some() {
            Some(tr("设置文件损坏，也没有备份，已恢复成默认设置").to_string())
        } else if l.from_backup {
            Some(tr("设置文件损坏，已用上次的备份恢复，最近改的设置可能要重新设一下").to_string())
        } else if !l.dropped.is_empty() {
            Some(voc_i18n::tr!("有 {n} 项设置读不出来，已恢复默认，其他设置照旧", "n" => l.dropped.len()))
        } else {
            None
        };
        (l.value.unwrap_or_default(), note, l.refuse_save)
    }
    fn store(&self, dir: &std::path::Path) -> Result<(), String> {
        let b = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        voc_core::safefile::write_atomic(&Self::path(dir), &b).map_err(|e| e.to_string())
    }
}

type ConnectResult = Result<(Conn, Receiver<NetEvent>), String>;

enum Screen {
    Login,
    Connecting(Receiver<ConnectResult>),
    Main(Box<Live>),
    Reconnecting { attempt: u32, next_at: Instant, pending: Option<Receiver<ConnectResult>>, reason: String },
}

/// 登录后的会话
struct Live {
    conn: Conn,
    events: Receiver<NetEvent>,
    user_id: u32,
    server_name: String,
    server_key: String,
    channels: Vec<ChannelInfo>,
    users: Vec<UserInfo>,
    server_names: HashMap<u32, String>,
    e2e: Option<Arc<Mutex<E2e>>>,
    /// 服务器支持的功能（私聊发图要 FEATURE_DM_FILE）
    features: Vec<String>,
    /// 上一次的 (我在的频道, 频道里的其他人)：写「小鱼 进来了 / 走了」用
    last_members: Option<(Option<u32>, Vec<u32>)>,
}

impl Live {
    fn send(&self, m: ClientMsg) {
        self.conn.send(m);
    }
    /// 下一个要处理的事件。以前解不开、现在能解了的加密信封排在前面，当成刚收到的（第 108-1 项）
    /// 处理每个事件前先把刚到的真名换上：不然紧跟着真名到的第一条消息显示成占位名，私聊还会开错标签
    fn next_event(&mut self, my_real: &str) -> Option<NetEvent> {
        if self.e2e.as_ref().is_some_and(|e| e.lock().unwrap().profiles_dirty) {
            apply_names(self, my_real);
        }
        if let Some((from, blob, ts)) = self.e2e.as_ref().and_then(|e| e.lock().unwrap().take_early()) {
            return Some(NetEvent::Msg(ServerMsg::E2eBlob { from, blob, ts }));
        }
        self.events.try_recv().ok()
    }
    fn me(&self) -> Option<&UserInfo> {
        self.users.iter().find(|u| u.id == self.user_id)
    }
    fn my_ch(&self) -> Option<u32> {
        self.me().and_then(|u| u.channel_id)
    }
    fn name_of(&self, id: u32) -> String {
        self.users.iter().find(|u| u.id == id).map(|u| u.name.clone()).unwrap_or_else(|| format!("#{id}"))
    }
    /// 服务器的提示里只有占位名（成员-xxxx）：换成真名
    fn real_names_in(&self, t: &str) -> String {
        let mut out = t.to_string();
        for u in &self.users {
            if let Some(sn) = self.server_names.get(&u.id).filter(|sn| **sn != u.name && sn.starts_with(sysmsg::PLACEHOLDER)) {
                out = out.replace(sn.as_str(), &u.name);
            }
        }
        out
    }
}

impl Shown {
    /// 断线的时候点了离开：先从界面上离开
    fn leave(&mut self) {
        self.my_ch = None;
        for u in &mut self.users {
            if u["id"].as_u64() == Some(self.me as u64) {
                u["channel"] = Value::Null;
            }
        }
    }
}

/// 系统提示放哪：本频道，没进频道就「大家」。rejoin = 断线前在的频道
fn here(s: &Live, rejoin: Option<u32>) -> Place {
    s.my_ch().or(rejoin).map_or(Place::All, Place::Ch)
}

/// 界面上的频道和人。断线重连的时候照旧显示断线前的（第 110-C-15 条：界面不消失，只在上面提示）
struct Shown {
    server_name: String,
    me: u32,
    my_ch: Option<u32>,
    channels: Vec<Value>,
    users: Vec<Value>,
}

/// 给界面的状态快照
#[derive(Serialize)]
struct Snapshot<'a> {
    v: u64,
    /// 版本号（「我」最下面显示）
    version: &'static str,
    /// login / connecting / main / reconnecting
    screen: &'static str,
    error: &'a Option<String>,
    /// 同一授权码在别处在线：(设备名, 登录时间)，界面问要不要顶掉
    already_online: &'a Option<(String, u64)>,
    saved_server: &'a str,
    saved_name: &'a str,
    has_code: bool,
    ptt: bool,
    server_name: &'a str,
    me: u32,
    channels: &'a [Value],
    users: &'a [Value],
    /// 大家（服务器上所有人）；room = 本频道
    chat: &'a [Line],
    room: &'a [Line],
    dms: &'a [Dm],
    unread_all: u32,
    unread_room: u32,
    muted: bool,
    deafened: bool,
    audio_error: &'a Option<String>,
    /// 设置没保存成功的原因（第 108-3 项）
    save_error: &'a Option<String>,
    reconnect_reason: String,
    /// 我在看的人
    watching: Vec<u32>,
    /// 我在共享（screen / camera，没在共享为 null）
    my_share: Option<&'static str>,
    /// 我的安全码（别人核对我的身份时念给对方，第 103 项）
    my_safety: String,
    /// 看别人共享的诊断（第 105 项）：编号 → 收包、交给解码器、解出、错误
    watch_diag: Value,
    /// 第 104 项：P2P 直连、帮队友中转、共享只走 P2P
    p2p: bool,
    relay: bool,
    share_p2p_only: bool,
    /// 第 109 项：降噪开着、自动灵敏度、手动时的阈值
    denoise: bool,
    vad_auto: bool,
    vad_db: f32,
    /// 用户选过的语言（空 = 跟系统）、外放
    lang: &'a str,
    speaker: bool,
    /// 第 110 项：主题、明暗
    theme: u8,
    mode: u8,
}

struct Engine {
    dir: PathBuf,
    saved: Saved,
    seed: [u8; 32],
    settings: Arc<Settings>,
    denoise: DenoiseSlot,
    mixer: Arc<Mutex<Mixer>>,
    voice: Arc<voice::VoiceState>,
    frames_tx: SyncSender<Vec<f32>>,
    streams: Option<AudioStreams>,
    audio_error: Option<String>,
    /// 麦克风没打开：什么时候再试、已经试了几次（第 101 项）
    audio_retry: Option<(std::time::Instant, u8)>,
    /// 上次为了线路状态刷新快照的时间
    route_refresh: std::time::Instant,
    /// 聊天图片（第 104 项）：接收拼块解密；收好的、自己发的图片只在内存里（退出登录清零）
    images: voc_core::images::ImageStore<Vec<u8>>,
    image_data: HashMap<Key, Vec<u8>>,
    uploads: Vec<(Key, Arc<std::sync::atomic::AtomicU32>)>,
    screen: Screen,
    error: Option<String>,
    already_online: Option<(String, u64)>,
    /// 这次登录用的（重连也用）
    login: Option<(String, String, String)>,
    takeover: bool,
    rejoin: Option<u32>,
    /// 断线前的样子，和什么时候断的 / 重新连上的
    old: Option<(Shown, Instant)>,
    /// 字母头像的颜色（同一个频道里尽量不重复）
    hues: AvaColors,
    chats: Chats,
    dirty: bool,
    /// 设置文件读不出来、也没有备份：这次不保存，免得盖掉好文件
    refuse_save: Option<String>,
    /// 上次没保存成功的原因；每 10 秒再试一次
    save_error: Option<String>,
    save_due: Option<std::time::Instant>,
}

pub struct Handle {
    tx: Mutex<Sender<(Cmd, SyncSender<Result<Value, String>>)>>,
    snap: Arc<Mutex<(u64, String)>>,
    settings: Arc<Settings>,
    voice: Arc<voice::VoiceState>,
}

impl Handle {
    pub fn cmd(&self, c: Cmd) -> Result<Value, String> {
        let (rtx, rrx) = mpsc::sync_channel(1);
        self.tx.lock().unwrap().send((c, rtx)).map_err(|_| "session stopped".to_string())?;
        rrx.recv_timeout(Duration::from_secs(5)).map_err(|_| "timeout".to_string())?
    }

    pub fn snapshot_since(&self, since: u64) -> Option<String> {
        let g = self.snap.lock().unwrap();
        (g.0 != since).then(|| g.1.clone())
    }

    /// 变得快的：谁在说话、我的电平
    pub fn live(&self) -> String {
        let speaking: Vec<u32> = self.voice.last_heard.lock().unwrap().iter().filter(|(_, t)| t.elapsed() < Duration::from_millis(250)).map(|(id, _)| *id).collect();
        json!({
            "speaking": speaking,
            "me_talking": self.settings.transmitting.load(Ordering::Relaxed),
            // 闭着麦在说话：提醒一下（第 110-C-6 条）
            "muted_talk": voice::muted_talking(),
            "level_db": self.settings.input_level_db.get(),
            // 超过这条线就算在说话（第 109 项，设置里的电平条上画）
            "line_db": if self.settings.vad_auto.load(Ordering::Relaxed) { self.settings.vad_auto_line_db.get() } else { self.settings.vad_threshold_db.get() },
        })
        .to_string()
    }
}

/// 开 / 关降噪（第 109 项）。手机上只有 RNNoise（DeepFilterNet3 的模型太大，没编进来）
fn set_denoise(slot: &DenoiseSlot, on: bool) {
    let d = if on {
        denoise::create(DenoiseMode::Rnnoise2, "", "", 0).unwrap_or_else(|e| {
            applog::log(format!("降噪打不开：{e}"));
            None
        })
    } else {
        None
    };
    *slot.lock().unwrap() = d;
}

pub fn start(dir: PathBuf, lang: &str) -> Handle {
    voc_core::set_data_dir(dir.clone());
    voc_i18n::set(Lang::from_code(lang).unwrap_or(Lang::En));
    applog::init(if cfg!(target_os = "ios") { "iOS" } else { "Android" });
    voice::set_ptt_probe(|_| PTT_DOWN.load(Ordering::Relaxed));
    // 看别人的共享时由手机的硬件解码器解码、直接画到界面上
    video::EXTERNAL_DECODE.store(true, Ordering::Relaxed);

    let (mut saved, load_note, refuse_save) = Saved::load(&dir);
    if let Some(l) = Lang::from_code(&saved.lang) {
        voc_i18n::set(l); // 用户自己选过语言：不跟系统
    }
    if let Some(n) = &load_note {
        applog::log(format!("设置：{n}"));
    }
    if saved.device_name.trim().is_empty() {
        let r = voc_proto::auth::random_bytes::<2>();
        let os = if cfg!(target_os = "ios") { "iPhone" } else { "Android" };
        saved.device_name = format!("{os} · {:02x}{:02x}", r[0], r[1]);
    }
    let seed: [u8; 32] = voc_proto::e2e::unb64(&saved.identity_seed).and_then(|b| b.try_into().ok()).unwrap_or_else(|| {
        let s = Identity::generate().seed();
        saved.identity_seed = voc_proto::e2e::b64(&s);
        s
    });

    let settings = Arc::new(Settings::default());
    settings.vad_auto.store(!saved.vad_manual, Ordering::Relaxed);
    settings.vad_threshold_db.set(saved.vad_db());
    settings.ptt_key.store(if saved.ptt { 1 } else { 0 }, Ordering::Relaxed);
    let mixer = Arc::new(Mutex::new(Mixer::default()));
    let voice = Arc::new(voice::VoiceState::default());
    let (frames_tx, frames_rx) = mpsc::sync_channel(100);
    let slot: DenoiseSlot = Arc::new(Mutex::new(None));
    set_denoise(&slot, !saved.no_denoise);
    voice::spawn_encoder(frames_rx, settings.clone(), voice.clone(), mixer.clone(), slot.clone());

    let snap = Arc::new(Mutex::new((0u64, String::new())));
    let (tx, rx) = mpsc::channel();
    let mut eng = Engine {
        dir,
        saved,
        seed,
        settings: settings.clone(),
        denoise: slot,
        mixer,
        voice: voice.clone(),
        frames_tx,
        streams: None,
        audio_error: None,
        audio_retry: None,
        route_refresh: std::time::Instant::now(),
        images: voc_core::images::ImageStore::new(Arc::new(image_bytes)),
        image_data: HashMap::new(),
        uploads: Vec::new(),
        screen: Screen::Login,
        error: None,
        already_online: None,
        login: None,
        takeover: false,
        rejoin: None,
        old: None,
        hues: AvaColors::default(),
        chats: Chats::default(),
        dirty: true,
        refuse_save,
        save_error: None,
        save_due: None,
    };
    if let Some(n) = load_note {
        eng.chats.push(Place::All, Line::system(n.clone()));
        eng.error = Some(n);
    }
    let _ = eng.persist();
    let snap2 = snap.clone();
    std::thread::Builder::new()
        .name("voc-session".into())
        .spawn(move || {
            let rx: Receiver<(Cmd, SyncSender<Result<Value, String>>)> = rx;
            let mut ver = 0u64;
            let mut publish = |eng: &mut Engine| {
                if std::mem::take(&mut eng.dirty) {
                    ver += 1;
                    let s = eng.snapshot(ver);
                    *snap2.lock().unwrap() = (ver, s);
                }
            };
            loop {
                match rx.recv_timeout(Duration::from_millis(20)) {
                    Ok((c, reply)) => {
                        let r = eng.handle(c);
                        // 先更新快照再回复：界面发完操作马上取到的就是新状态
                        eng.dirty = true;
                        publish(&mut eng);
                        let _ = reply.send(r);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
                eng.tick();
                publish(&mut eng);
            }
        })
        .expect("session thread");
    Handle { tx: Mutex::new(tx), snap, settings, voice }
}

fn reconnect_delay(attempt: u32) -> Duration {
    Duration::from_secs((1u64 << attempt.min(5)).min(30))
}

impl Engine {
    fn handle(&mut self, c: Cmd) -> Result<Value, String> {
        match c {
            Cmd::Login { server, name, code, takeover } => {
                let (mut server, mut code) = (server.trim().to_string(), code.trim().to_string());
                if let Some(inv) = voc_proto::Invite::decode(&server) {
                    server = inv.addr;
                    code = inv.code;
                }
                if code.is_empty() && server == self.saved.server {
                    code = self.saved.code.clone();
                }
                let name = name.trim().to_string();
                if server.is_empty() || name.is_empty() || code.is_empty() {
                    return Err(tr("请填写服务器地址、昵称和授权码").into());
                }
                if self.login.as_ref().is_some_and(|l| l.0 != server) {
                    // 换了服务器：上一个服务器的聊天不带过来
                    self.chats.clear();
                    self.wipe_images();
                }
                self.saved.server = server.clone();
                self.saved.name = name.clone();
                self.saved.code = code.clone();
                let _ = self.persist(); // 没保存成功也照样登录；界面上会提示
                self.login = Some((server, name, code));
                self.takeover = takeover;
                self.error = None;
                self.already_online = None;
                self.rejoin = None;
                self.screen = Screen::Connecting(self.spawn_connect());
            }
            Cmd::Logout => {
                if let Screen::Main(s) = &self.screen {
                    s.send(ClientMsg::Bye);
                }
                self.leave_main();
                self.wipe_images();
                self.screen = Screen::Login;
                self.chats.clear();
                self.old = None;
                self.rejoin = None;
            }
            Cmd::Join { channel } => self.with_live(|s| s.send(ClientMsg::JoinChannel { channel_id: channel }))?,
            Cmd::Leave => {
                if matches!(self.screen, Screen::Reconnecting { .. }) || self.old.is_some() {
                    // 断线的时候点了离开：重新连上后不再回频道
                    self.rejoin = None;
                    if let Some((o, _)) = &mut self.old {
                        o.leave();
                    }
                    if matches!(self.screen, Screen::Reconnecting { .. }) {
                        return Ok(json!({ "ok": true }));
                    }
                }
                self.with_live(|s| s.send(ClientMsg::LeaveChannel))?;
            }
            Cmd::Mute { on } => {
                self.settings.muted.store(on, Ordering::Relaxed);
                self.send_state();
            }
            Cmd::Deafen { on } => {
                self.settings.deafened.store(on, Ordering::Relaxed);
                self.send_state();
            }
            Cmd::PttMode { on } => {
                self.saved.ptt = on;
                self.settings.ptt_key.store(if on { 1 } else { 0 }, Ordering::Relaxed);
                PTT_DOWN.store(false, Ordering::Relaxed);
                self.dirty = true;
                self.persist()?;
            }
            Cmd::Ptt { down } => PTT_DOWN.store(down, Ordering::Relaxed),
            Cmd::Chat { text, reply, all } => self.send_text(self.dest(None, all)?, &text, reply, None)?,
            Cmd::Dm { to, text, reply } => self.send_text(Place::Dm(to), &text, reply, None)?,
            Cmd::Poll { question, options, multi, to, all } => {
                let sp = voc_proto::e2e::Special::Poll { question: question.clone(), options, multi }
                    .sanitized()
                    .ok_or_else(|| tr("投票要有问题和 2～10 个选项").to_string())?;
                self.send_text(self.dest(to, all)?, &format!("📊 {}", question.trim()), None, Some(sp))?;
            }
            Cmd::Edit { key, text, to } => {
                let text = clean(&text);
                if text.is_empty() {
                    return Err(tr("只能编辑自己发的消息").into());
                }
                let (w, _) = self.ctl(key, to, Some(tr("只能编辑自己发的消息")), |dm| MsgCtl::Edit { id: key.1, text: text.clone(), dm })?;
                self.chats.edit(w, key, text);
            }
            Cmd::Recall { key, to } => {
                let (w, _) = self.ctl(key, to, Some(tr("只能撤回自己发的消息")), |dm| MsgCtl::Recall { id: key.1, dm })?;
                self.chats.recall(w, key, tr("你撤回了一条消息").into());
                if let Some(mut b) = self.image_data.remove(&key) {
                    voc_core::images::wipe(&mut b);
                }
            }
            Cmd::React { key, emoji, on, to } => {
                if !voc_proto::e2e::REACTIONS.contains(&emoji.as_str()) {
                    return Err(tr("不支持这个表情").into());
                }
                let (w, targets, me, e2e) = self.about(key, to)?;
                e2e.lock().unwrap().send_react(&targets, &voc_proto::e2e::React { from: key.0, id: key.1, emoji: emoji.clone(), on, dm: w.is_dm() });
                self.chats.react(w, key, &emoji, me, on);
            }
            Cmd::Vote { key, choices, to } => {
                let (w, me) = self.ctl(key, to, None, |dm| MsgCtl::Vote { from: key.0, id: key.1, choices: choices.clone(), dm })?;
                self.chats.vote(w, key, me, choices);
            }
            Cmd::ClosePoll { key, to } => {
                let (w, _) = self.ctl(key, to, Some(tr("只有发起人能结束投票")), |dm| MsgCtl::PollClose { id: key.1, dm })?;
                self.chats.close_poll(w, key);
            }
            Cmd::SendImage { path, to } => self.send_image(&path, to)?,
            Cmd::Image { key } => {
                let b = self.image_data.get(&key).ok_or_else(|| tr("图片还没收好").to_string())?;
                return Ok(json!({ "ok": true, "b64": voc_proto::e2e::b64(b) }));
            }
            Cmd::Avatar { user } => {
                let Screen::Main(s) = &self.screen else { return Err(tr("还没连上服务器").into()) };
                let got = s.e2e.as_ref().and_then(|e| e.lock().unwrap().avatars.get(&user).map(|(fp, b)| (fp.clone(), voc_proto::e2e::b64(b))));
                return Ok(match got {
                    Some((fp, b64)) => json!({ "ok": true, "fp": fp, "b64": b64 }),
                    None => json!({ "ok": true }),
                });
            }
            Cmd::Volume { user, vol, kind, save } => {
                let Screen::Main(s) = &self.screen else { return Err(tr("还没连上服务器").into()) };
                let Some(u) = s.users.iter().find(|u| u.id == user && u.id != s.user_id) else {
                    return Err(tr("找不到这个人").into());
                };
                let i = match kind.as_str() {
                    "share" => 1,
                    "music" => 2,
                    _ => 0,
                };
                let key = volume_key(&s.server_key, u);
                let v = self.saved.volumes.entry(key.clone()).or_insert([1.0; 3]);
                v[i] = sane_volume(vol);
                if *v == [1.0; 3] {
                    self.saved.volumes.remove(&key);
                }
                sync_volumes(s, &self.saved, &self.mixer);
                self.dirty = true;
                if save {
                    self.persist()?;
                }
            }
            Cmd::Denoise { on } => {
                self.saved.no_denoise = !on;
                set_denoise(&self.denoise, on);
                self.dirty = true;
                self.persist()?;
            }
            Cmd::Sensitivity { auto, db, save } => {
                self.saved.vad_manual = !auto;
                if db.is_some() {
                    self.saved.vad_db = db;
                    self.saved.vad_db = Some(self.saved.vad_db());
                }
                self.settings.vad_threshold_db.set(self.saved.vad_db());
                self.settings.vad_auto.store(auto, Ordering::Relaxed);
                self.dirty = true;
                if save {
                    self.persist()?;
                }
            }
            Cmd::ParseInvite { text } => {
                let inv = voc_proto::Invite::decode(&text).ok_or_else(|| tr("这不是 VOC 的邀请码").to_string())?;
                return Ok(json!({ "ok": true, "server": inv.addr, "code": inv.code, "note": inv.note }));
            }
            Cmd::ForgetCode => {
                self.saved.code.clear();
                self.persist()?;
                let _ = voc_core::safefile::refresh_backup(&Saved::path(&self.dir)); // 备份里也不留
            }
            Cmd::Lang { code } => {
                let l = Lang::from_code(&code).unwrap_or(Lang::En);
                voc_i18n::set(l);
                self.saved.lang = l.code().into();
                self.dirty = true;
                self.persist()?;
            }
            Cmd::Speaker { on } => {
                self.saved.earpiece = !on;
                self.dirty = true;
                self.persist()?;
            }
            // 麦克风出错时点「重试」、App 回到前台：重新打开声音设备（第 101 项）
            Cmd::RetryAudio => {
                self.streams = None;
                self.audio_retry = None;
                self.audio_error = None;
                let in_channel = matches!(&self.screen, Screen::Main(s) if s.me().and_then(|u| u.channel_id).is_some());
                self.sync_audio(in_channel);
                self.dirty = true;
            }
            // 界面那边的诊断信息（iPhone 的音频会话状态等）写进日志
            Cmd::Log { text } => applog::log(format!("手机界面：{}", text.chars().take(2000).collect::<String>())),
            // 复制诊断日志：最后 300 行
            Cmd::ReadLog => return Ok(json!({ "ok": true, "text": applog::tail(300) })),
            Cmd::ReadDm { peer } => self.chats.read(Place::Dm(peer)),
            Cmd::ReadChat { all: true } => self.chats.read(Place::All),
            Cmd::ReadChat { all: false } => {
                if let Some(c) = self.my_ch() {
                    self.chats.read(Place::Ch(c));
                }
            }
            Cmd::Theme { id, mode } => {
                self.saved.theme = Some(if id < THEMES { id } else { DEFAULT_THEME });
                self.saved.mode = mode.min(2);
                self.dirty = true;
                self.persist()?;
            }
            Cmd::Watch { user, on } => {
                self.with_live(|s| s.send(ClientMsg::Watch { target: user, on, low: false, route: 0, cursor: false }))?;
                set_watch(&self.voice, user, on);
            }
            Cmd::Trust { user } => {
                let Screen::Main(s) = &self.screen else { return Err(tr("还没连上服务器").into()) };
                let Some(e2e) = &s.e2e else { return Err(tr("端到端加密还没准备好，请稍等").into()) };
                let name = {
                    let mut e = e2e.lock().unwrap();
                    e.trust(user);
                    e.members.get(&user).map(|m| m.name.clone()).unwrap_or_default()
                };
                let name = if name.is_empty() { s.name_of(user) } else { name };
                let w = here(s, None);
                self.chats.push(w, Line::system(voc_i18n::tr!("已信任 {name} 的新身份，恢复加密通信", "name" => name)));
                self.dirty = true;
            }
            Cmd::ShareStart { camera, height, fps, bps, audio } => {
                let mut desc = format!("{height}p{fps}");
                if camera {
                    desc += video::CAMERA_TAG;
                }
                // 只走 P2P（第 104 项）：画面、补发只发给直连打通的观看者（和电脑版同一个开关）
                let p2p_only = self.saved.share_p2p_only;
                voice::SHARE_P2P_ONLY.store(p2p_only, Ordering::Relaxed);
                let audio = audio && !camera;
                self.with_live(|s| s.send(ClientMsg::ShareStart { desc, audio, simulcast: false, rtx: true, bps, p2p_only }))?;
                *SHARER.lock().unwrap() = Some(ExtSharer::new(self.voice.clone(), bps));
                *SHARE_AUDIO.lock().unwrap() = if audio {
                    match voc_core::streams::External::start(voc_proto::udp::SHARE_AUDIO, self.voice.clone()) {
                        Ok(a) => Some(a),
                        Err(e) => {
                            applog::log(format!("手机：共享声音开不了：{e}"));
                            None
                        }
                    }
                } else {
                    None
                };
                applog::log(format!(
                    "手机：开始共享{}（{height}p{fps}，{} kbps{}）",
                    if camera { "摄像头" } else { "屏幕" },
                    bps / 1000,
                    if audio { "，带声音" } else { "" }
                ));
            }
            Cmd::SetP2p { on } => {
                self.saved.no_p2p = !on;
                if let Some(l) = self.voice.current_link() {
                    l.set_p2p(on);
                }
                self.dirty = true;
                self.persist()?;
            }
            Cmd::SetRelay { on } => {
                self.saved.relay = on;
                if let Some(l) = self.voice.current_link() {
                    l.set_relay_enabled(on);
                }
                self.dirty = true;
                self.persist()?;
            }
            Cmd::SetShareP2pOnly { on } => {
                self.saved.share_p2p_only = on;
                self.dirty = true;
                self.persist()?;
            }
            Cmd::SetRoute { user, voice: v, video: vd, hide_ip } => {
                let Screen::Main(s) = &self.screen else { return Err(tr("还没连上服务器").into()) };
                let Some(name) = s.users.iter().find(|u| u.id == user && u.id != s.user_id).map(|u| u.name.clone()) else {
                    return Err(tr("找不到这个人").into());
                };
                let r = voice::PeerRoute {
                    voice: match v.as_str() {
                        "direct" => voice::VoiceRoute::Direct,
                        "server" => voice::VoiceRoute::Server,
                        _ => voice::VoiceRoute::Auto,
                    },
                    video: match vd.as_str() {
                        "direct" => voice::RoutePref::Direct,
                        "server" => voice::RoutePref::Server,
                        _ => voice::RoutePref::Auto,
                    },
                    hide_ip,
                };
                let m = self.saved.routes.entry(s.server_key.clone()).or_default();
                if r.is_default() {
                    m.remove(&name);
                } else {
                    m.insert(name, r);
                }
                sync_routes(s, &self.saved, &self.voice);
                self.dirty = true;
                self.persist()?;
            }
            Cmd::ShareStop => {
                if stop_sharer() {
                    applog::log("手机：停止共享");
                }
                let _ = self.with_live(|s| s.send(ClientMsg::ShareStop));
            }
            Cmd::Decoders { list } => {
                let v: Vec<Codec> = [Codec::Av1, Codec::Hevc, Codec::H264].into_iter().filter(|c| *c == Codec::H264 || list.iter().any(|x| x == c.key())).collect();
                #[cfg(not(windows))]
                video::set_local_decoders(v);
                #[cfg(windows)]
                let _ = v; // 电脑上（测试）用 Windows 自己的解码器列表
            }
        }
        Ok(json!({ "ok": true }))
    }

    fn with_live(&self, f: impl FnOnce(&Live)) -> Result<(), String> {
        match &self.screen {
            Screen::Main(s) => {
                f(s);
                Ok(())
            }
            _ => Err(tr("还没连上服务器").into()),
        }
    }

    /// 我在的频道（断线重连时 = 断线前在的）
    fn my_ch(&self) -> Option<u32> {
        match (&self.old, &self.screen) {
            (Some((o, _)), _) => o.my_ch,
            (None, Screen::Main(s)) => s.my_ch(),
            _ => None,
        }
    }

    /// 发到哪：私聊、大家，或者我在的频道
    fn dest(&self, to: Option<u32>, all: bool) -> Result<Place, String> {
        let Screen::Main(s) = &self.screen else { return Err(tr("还没连上服务器").into()) };
        match (to, all) {
            (Some(p), _) => Ok(Place::Dm(p)),
            (None, true) => Ok(Place::All),
            (None, false) => s.my_ch().map(Place::Ch).ok_or_else(|| tr("先进一个频道才能在频道里发消息").to_string()),
        }
    }

    /// 一条已经有的消息：在哪段聊天、要通知谁、我的编号
    fn about(&self, key: Key, to: Option<u32>) -> Result<(Place, Vec<u32>, u32, Arc<Mutex<E2e>>), String> {
        let Screen::Main(s) = &self.screen else { return Err(tr("还没连上服务器").into()) };
        let Some(e2e) = s.e2e.clone() else { return Err(tr("端到端加密还没准备好，请稍等").into()) };
        let w = self.chats.place_of(key, to).ok_or_else(|| tr("找不到这条消息").to_string())?;
        Ok((w, self.chats.targets(w, key, s.user_id, &s.users), s.user_id, e2e))
    }

    /// 发一条说某条消息的控制消息（编辑、撤回、投票……）。mine = 只能动自己发的，不是就报这句
    fn ctl(&self, key: Key, to: Option<u32>, mine: Option<&str>, msg: impl FnOnce(bool) -> MsgCtl) -> Result<(Place, u32), String> {
        let (w, targets, me, e2e) = self.about(key, to)?;
        if let Some(e) = mine.filter(|_| key.0 != me) {
            return Err(e.into());
        }
        e2e.lock().unwrap().send_msg_ctl(&targets, &msg(w.is_dm()));
        Ok((w, me))
    }

    fn send_state(&self) {
        if let Screen::Main(s) = &self.screen {
            s.send(ClientMsg::SetState { muted: self.settings.muted.load(Ordering::Relaxed), deafened: self.settings.deafened.load(Ordering::Relaxed) });
        }
    }

    fn spawn_connect(&self) -> Receiver<ConnectResult> {
        let (addr, name, code) = self.login.clone().unwrap_or_default();
        let device = self.saved.device_name.clone();
        let takeover = self.takeover;
        let (voice, mixer) = (self.voice.clone(), self.mixer.clone());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut pcm = Vec::new();
            voc_core::traffic::reset();
            let r = net::connect(&addr, &name, &code, None, &device, takeover, || {}, move |kind, payload| match kind {
                voc_proto::crypto::KIND_VIDEO => voice::on_server_video(payload, &voice, false),
                voc_proto::crypto::KIND_STREAM => voice::on_tcp_stream(payload, &voice, &mixer, &mut pcm),
                _ => voice::on_server_voice(payload, &voice, &mixer, &mut pcm),
            });
            let _ = tx.send(r);
        });
        rx
    }

    fn new_live(&self, conn: Conn, events: Receiver<NetEvent>) -> Live {
        Live {
            conn,
            events,
            user_id: 0,
            server_name: String::new(),
            server_key: self.saved.server.trim().to_string(),
            channels: Vec::new(),
            users: Vec::new(),
            server_names: HashMap::new(),
            e2e: None,
            features: Vec::new(),
            last_members: None,
        }
    }

    /// 发一条文字：回复、小命令、投票（第 104 项）
    fn send_text(&mut self, w: Place, text: &str, reply: Option<Key>, special: Option<voc_proto::e2e::Special>) -> Result<(), String> {
        let mut text = clean(text);
        let Screen::Main(s) = &self.screen else { return Err(tr("还没连上服务器").into()) };
        let Some(e2e) = s.e2e.clone() else { return Err(tr("端到端加密还没准备好，请稍等").into()) };
        let me = s.user_id;
        let my_name = s.name_of(me);
        let mut special = special;
        if special.is_none() && text.starts_with('/') {
            let people: Vec<String> = match w {
                Place::Dm(p) => vec![my_name.clone(), s.name_of(p)],
                Place::Ch(c) => s.users.iter().filter(|u| u.channel_id == Some(c)).map(|u| u.name.clone()).collect(),
                Place::All => s.users.iter().map(|u| u.name.clone()).collect(),
            };
            let (sp, fallback) = voc_core::chatcmd::run_command(&text, &my_name, &people)?;
            special = Some(sp);
            text = fallback;
        }
        if text.is_empty() {
            return Ok(());
        }
        let reply_ref = reply.and_then(|k| {
            let l = self.chats.lines(w).iter().find(|l| l.key == Some(k))?;
            Some(voc_proto::e2e::ReplyRef { from: k.0, id: k.1, name: l.from.clone(), text: l.text.chars().take(voc_proto::e2e::REPLY_SNIPPET).collect() })
        });
        let (id, missing, readers) = {
            let mut e = e2e.lock().unwrap();
            match w {
                Place::Dm(p) => {
                    let id = e.send_dm(p, &text, reply_ref.clone(), special.clone()).ok_or_else(|| tr("和对方的加密通道还没建立好，请稍等再发").to_string())?;
                    (id, Vec::new(), vec![p])
                }
                Place::Ch(c) => {
                    let (id, _, missing) = e.send_channel_chat(c, &text, reply_ref.clone(), special.clone());
                    (id, missing, e.channel_readers())
                }
                Place::All => {
                    let (id, _, missing) = e.send_chat(&text, reply_ref.clone(), special.clone());
                    (id, missing, e.chat_readers())
                }
            }
        };
        if let Place::Dm(p) = w {
            if let Some(u) = s.users.iter().find(|u| u.id == p) {
                self.chats.dm(u);
            }
        }
        if !missing.is_empty() {
            self.chats.push(w, missing_note(&missing));
        }
        let line = user_line(my_name, me, text, voc_proto::now_millis(), true, Some(Key(me, id)), reply_ref, special);
        self.chats.push(w, Line { readers, ..line });
        Ok(())
    }

    /// 发图片（第 104 项）：读原生那边准备好的 JPEG 临时文件（读完就删），端到端加密分块上传
    fn send_image(&mut self, path: &str, to: Option<u32>) -> Result<(), String> {
        let w = self.dest(to, false);
        let path = PathBuf::from(path);
        let bytes = std::fs::read(&path).map_err(|e| e.to_string());
        // 只删我们自己放的临时文件（原生那边起名 voc-pick-*）
        if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("voc-pick-")) {
            let _ = std::fs::remove_file(&path);
        }
        let w = w?;
        let mut bytes = bytes?;
        if bytes.len() > voc_proto::file::MAX_IMAGE_BYTES {
            voc_core::images::wipe(&mut bytes);
            return Err(tr("图片太大了（最大 20 MB）").into());
        }
        let reader = image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format().map_err(|e| e.to_string())?;
        let mime = match reader.format() {
            Some(image::ImageFormat::Jpeg) => "image/jpeg",
            Some(image::ImageFormat::Png) => "image/png",
            Some(image::ImageFormat::Gif) => "image/gif",
            Some(image::ImageFormat::WebP) => "image/webp",
            Some(image::ImageFormat::Bmp) => "image/bmp",
            _ => return Err(tr("不是支持的图片格式（支持 PNG、JPEG、GIF、WebP、BMP）").into()),
        };
        let (width, height) = reader.into_dimensions().map_err(|e| tr!("图片解码失败：{e}", "e" => e))?;
        let Screen::Main(s) = &self.screen else { return Err(tr("还没连上服务器").into()) };
        let Some(e2e) = s.e2e.clone() else { return Err(tr("端到端加密还没准备好，请稍等").into()) };
        let targets: Vec<u32> = match to {
            Some(p) => {
                if !s.features.iter().any(|f| f == voc_proto::FEATURE_DM_FILE) {
                    return Err(tr("服务器版本较旧，私聊发图需要先升级服务器（发文字不受影响）").into());
                }
                vec![p]
            }
            None => s.users.iter().filter(|u| u.id != s.user_id && Place::Ch(u.channel_id.unwrap_or_default()) == w).map(|u| u.id).collect(),
        };
        if targets.is_empty() {
            return Err(tr("频道里没有其他人").into());
        }
        let (id, key) = voc_core::images::new_id_and_key();
        let total = voc_proto::file::chunk_count(bytes.len());
        let meta = voc_proto::file::ImageMeta { id, key: voc_proto::e2e::b64(&key), size: bytes.len() as u32, chunks: total, mime: mime.into(), width, height };
        if let Some(p) = to {
            s.send(ClientMsg::FileTarget { id, to: p });
        }
        let missing = e2e.lock().unwrap().send_image_meta(&targets, &meta, to.is_some());
        if missing.len() == targets.len() {
            voc_core::images::wipe(&mut bytes);
            return Err(tr("和对方的加密通道还没建立好，请稍等再发").into());
        }
        let me = s.user_id;
        let my_name = s.name_of(me);
        if let Some(u) = to.and_then(|p| s.users.iter().find(|u| u.id == p)) {
            self.chats.dm(u);
        }
        let progress = Arc::new(std::sync::atomic::AtomicU32::new(0));
        voc_core::images::spawn_upload(s.conn.tx.clone(), id, key, bytes.clone(), progress.clone());
        // 自己这边显示用：留一份在内存里
        self.image_data.insert(Key(me, id), bytes);
        self.uploads.push((Key(me, id), progress));
        let line = Line {
            kind: "image",
            from: my_name,
            from_id: me,
            ts: voc_proto::now_millis(),
            mine: true,
            key: Some(Key(me, id)),
            image: Some(ImageView { state: "sending", got: 0, total, width, height, error: None }),
            readers: targets,
            ..Default::default()
        };
        self.chats.push(w, line);
        Ok(())
    }

    /// 退出登录：图片只在内存里，清零（阅后即焚；断线重连不清，聊天记录还在）
    fn wipe_images(&mut self) {
        for b in self.image_data.values_mut() {
            voc_core::images::wipe(b);
        }
        self.image_data.clear();
        self.images.wipe_all();
        self.uploads.clear();
    }

    /// 图片收发进度 / 结果写回聊天里那一行
    fn apply_image_events(&mut self, ev: Vec<voc_core::images::ImageEvent<Vec<u8>>>) {
        use voc_core::images::ImageEvent as E;
        for e in ev {
            let key = match &e {
                E::Progress { key, .. } | E::Ready { key, .. } | E::Failed { key, .. } => Key(key.0, key.1),
            };
            let line = self.chats.find_mut(key);
            match e {
                E::Progress { got, total, .. } => {
                    if let Some(v) = line.and_then(|l| l.image.as_mut()) {
                        v.got = got;
                        v.total = total;
                    }
                }
                E::Ready { image, .. } => {
                    if let Some(v) = line.and_then(|l| l.image.as_mut()) {
                        v.state = "ready";
                        v.got = v.total;
                        self.image_data.insert(key, image);
                    }
                }
                E::Failed { reason, .. } => {
                    if let Some(v) = line.and_then(|l| l.image.as_mut()) {
                        v.state = "failed";
                        v.error = Some(reason);
                    }
                }
            }
            self.dirty = true;
        }
    }

    /// 离开主界面：关语音、关麦克风
    fn leave_main(&mut self) {
        stop_sharer();
        if let Some(m) = VIEWS.lock().unwrap().as_mut() {
            m.clear();
        }
        self.voice.video.clear();
        self.voice.disconnect();
        self.streams = None;
        self.mixer.lock().unwrap().clear();
    }

    /// 在语音频道里才开麦克风和扬声器（手机上不在频道时不占麦克风）
    fn sync_audio(&mut self, in_channel: bool) {
        // 测试：不开真的麦克风和扬声器
        if std::env::var_os("VOC_TEST_NO_AUDIO").is_some() {
            return;
        }
        if in_channel && self.streams.is_none() {
            let (s, errs) = audio::start_streams_with(None, None, self.frames_tx.clone(), self.mixer.clone(), self.settings.clone(), true);
            self.audio_error = (!errs.is_empty()).then(|| errs.join("；"));
            if let Some(e) = &self.audio_error {
                applog::log(format!("手机：打开声音设备出错：{e}"));
            }
            // 麦克风没开起来：0.5 秒后再试，最多 8 次（越往后隔得越久，约 10 秒内）
            let tries = self.audio_retry.map(|(_, n)| n).unwrap_or(0);
            self.audio_retry = match (s.has_input(), tries) {
                (true, _) => None,
                (false, n) if n < 8 => Some((std::time::Instant::now() + std::time::Duration::from_millis(500 * (n as u64 + 1)), n + 1)),
                (false, _) => {
                    if let Some(e) = &mut self.audio_error {
                        e.push_str(&tr(MIC_HINT));
                    }
                    None
                }
            };
            self.streams = Some(s);
            self.dirty = true;
        } else if !in_channel && self.streams.is_some() {
            self.streams = None;
            self.audio_error = None;
            self.audio_retry = None;
            self.dirty = true;
        }
    }

    /// 麦克风没开起来、到点了：只重开声音设备（不影响连接）
    fn retry_audio_if_due(&mut self) {
        let Some((at, _)) = self.audio_retry else { return };
        if std::time::Instant::now() < at {
            return;
        }
        let in_channel = matches!(&self.screen, Screen::Main(s) if s.me().and_then(|u| u.channel_id).is_some());
        if !in_channel {
            self.audio_retry = None;
            return;
        }
        self.streams = None;
        self.sync_audio(true);
        if self.streams.as_ref().is_some_and(|s| s.has_input()) {
            applog::log("手机：麦克风重试后打开了");
        }
    }

    /// 把设置写盘。没写成要说出来（第 108-3 项：以前不管成没成都返回成功，重启后设置就丢了）
    fn persist(&mut self) -> Result<(), String> {
        self.save_due = None;
        let r = match &self.refuse_save {
            Some(e) => Err(e.clone()),
            None => self.saved.store(&self.dir),
        };
        let err = r.err().map(|e| voc_i18n::tr!("设置没有保存成功，关掉 VOC 后会丢：{e}", "e" => e));
        if err != self.save_error {
            applog::log(match &err {
                Some(e) => e.as_str(),
                None => "设置：这次保存成功了",
            });
            self.save_error = err.clone();
            self.dirty = true;
        }
        match err {
            Some(e) => {
                if self.refuse_save.is_none() {
                    self.save_due = Some(std::time::Instant::now() + Duration::from_secs(10));
                }
                Err(e)
            }
            None => Ok(()),
        }
    }

    fn tick(&mut self) {
        if self.save_due.is_some_and(|t| std::time::Instant::now() >= t) {
            let _ = self.persist();
        }
        self.retry_audio_if_due();
        // 图片：后台解密好的、超时的；自己发的上传进度
        let ev = self.images.poll();
        if !ev.is_empty() {
            self.apply_image_events(ev);
        }
        if !self.uploads.is_empty() {
            let mut done = Vec::new();
            for (key, prog) in &self.uploads {
                let sent = prog.load(Ordering::Relaxed);
                if let Some(v) = self.chats.find_mut(*key).and_then(|l| l.image.as_mut()) {
                    if v.got != sent {
                        v.got = sent;
                        self.dirty = true;
                    }
                    if sent >= v.total {
                        v.state = "ready";
                        done.push(*key);
                        self.dirty = true;
                    }
                } else {
                    done.push(*key);
                }
            }
            self.uploads.retain(|(k, _)| !done.contains(k));
        }
        // 线路状态（直连 / 中转 / 服务器）没有单独的事件：在频道里时每 2 秒刷新一次快照（第 104 项）
        if self.audio_retry.is_none() && self.streams.is_some() && self.route_refresh.elapsed() >= std::time::Duration::from_secs(2) {
            self.route_refresh = std::time::Instant::now();
            self.dirty = true;
        }
        match &mut self.screen {
            Screen::Connecting(rx) => match rx.try_recv() {
                Ok(Ok((conn, events))) => {
                    self.takeover = false;
                    let l = self.new_live(conn, events);
                    self.screen = Screen::Main(Box::new(l));
                    self.dirty = true;
                }
                Ok(Err(e)) => {
                    if e.starts_with(net::ALREADY_ONLINE) {
                        self.already_online = parse_already_online(&e);
                        self.error = None;
                    } else {
                        self.error = Some(e);
                    }
                    self.screen = Screen::Login;
                    self.dirty = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some(tr("连接线程异常退出").into());
                    self.screen = Screen::Login;
                    self.dirty = true;
                }
            },
            Screen::Reconnecting { attempt, next_at, pending, reason } => match pending.as_ref().map(|r| r.try_recv()) {
                Some(Ok(Ok((conn, events)))) => {
                    let l = self.new_live(conn, events);
                    let w = self.rejoin.map_or(Place::All, Place::Ch);
                    self.chats.push(w, Line::system(tr("已重新连接")));
                    if let Some((_, at)) = &mut self.old {
                        *at = Instant::now();
                    }
                    self.screen = Screen::Main(Box::new(l));
                    self.dirty = true;
                }
                Some(Ok(Err(e))) if e.starts_with(net::ALREADY_ONLINE) => {
                    self.already_online = parse_already_online(&e);
                    self.old = None;
                    self.screen = Screen::Login;
                    self.dirty = true;
                }
                Some(Ok(Err(e))) => {
                    *attempt += 1;
                    *reason = e;
                    *pending = None;
                    *next_at = Instant::now() + reconnect_delay(*attempt);
                    self.dirty = true;
                }
                Some(Err(mpsc::TryRecvError::Disconnected)) => {
                    *attempt += 1;
                    *pending = None;
                    *next_at = Instant::now() + reconnect_delay(*attempt);
                }
                Some(Err(mpsc::TryRecvError::Empty)) => {}
                None => {
                    if Instant::now() >= *next_at {
                        let rx = self.spawn_connect();
                        if let Screen::Reconnecting { pending, .. } = &mut self.screen {
                            *pending = Some(rx);
                        }
                    }
                }
            },
            Screen::Login => {}
            Screen::Main(_) => {
                // 重新连上了却没能回到原来的频道（满了、锁了、删了）：别一直显示断线前的样子
                if self.old.as_ref().is_some_and(|(_, at)| at.elapsed() > REJOIN_WAIT) {
                    self.old = None;
                    self.dirty = true;
                }
                if let Some(reason) = self.poll_network() {
                    let mut shown = None;
                    if let Screen::Main(s) = &self.screen {
                        // 还没回到原来的频道又断了：还是回那个频道
                        if self.old.is_none() {
                            self.rejoin = s.my_ch();
                            shown = Some(self.shown(s));
                        }
                        for u in s.e2e.iter().flat_map(|e| e.lock().unwrap().abandon()) {
                            self.chats.undelivered(&u, &s.users);
                        }
                    }
                    if let Some(shown) = shown {
                        self.old = Some((shown, Instant::now()));
                    }
                    self.leave_main();
                    self.screen = Screen::Reconnecting { attempt: 0, next_at: Instant::now() + reconnect_delay(0), pending: None, reason };
                    self.dirty = true;
                }
            }
        }
    }

    /// 处理服务器消息。返回 Some(原因) = 连接断了
    fn poll_network(&mut self) -> Option<String> {
        let Screen::Main(s) = &mut self.screen else { return None };
        let mut in_channel_now = None;
        let mut image_events = Vec::new();
        while let Some(ev) = s.next_event(self.saved.name.trim()) {
            self.dirty = true;
            match ev {
                NetEvent::Closed(reason) => return Some(reason),
                NetEvent::File(data) => image_events.extend(self.images.on_chunk(&data)),
                NetEvent::Msg(msg) => match msg {
                    ServerMsg::Welcome { user_id, udp_port, server_name, features, probe_port, probe2, .. } => {
                        s.user_id = user_id;
                        self.voice.server_rtx.store(features.iter().any(|f| f == voc_proto::FEATURE_VIDEO_RTX), Ordering::Relaxed);
                        voice::SERVER_SHARE_AUDIO_ROUTE.store(features.iter().any(|f| f == voc_proto::FEATURE_SHARE_AUDIO_ROUTE), Ordering::Relaxed);
                        voice::SERVER_AUDIO_NACK.store(features.iter().any(|f| f == voc_proto::FEATURE_AUDIO_NACK), Ordering::Relaxed);
                        voice::SERVER_PUNCH.store(features.iter().any(|f| f == voc_proto::FEATURE_PUNCH), Ordering::Relaxed);
                        applog::log(format!("手机：登录成功，服务器「{server_name}」，功能 {features:?}"));
                        s.features = features.clone();
                        s.server_name = server_name;
                        let mut udp_addr = s.conn.server_addr;
                        udp_addr.set_port(udp_port);
                        let pins = self.saved.pins.get(&s.server_key).cloned().unwrap_or_default();
                        let my_name = self.saved.name.trim().to_string();
                        let e2e = Arc::new(Mutex::new(E2e::new(user_id, &my_name, Identity::from_seed(&self.seed), pins)));
                        e2e.lock().unwrap().set_real_name(&my_name);
                        s.e2e = Some(e2e.clone());
                        if let Err(e) = voice::connect(udp_addr, probe_port, probe2.parse().ok(), &s.conn.keys, user_id, !self.saved.no_p2p, e2e, s.conn.sender(), self.voice.clone(), self.mixer.clone()) {
                            self.chats.push(here(s, self.rejoin), Line::system(voc_i18n::tr!("语音通道建立失败：{e}", "e" => e)));
                        }
                        if let Some(l) = self.voice.current_link() {
                            l.set_relay_enabled(self.saved.relay);
                        }
                        sync_routes(s, &self.saved, &self.voice);
                        s.send(ClientMsg::Caps { decoders: voc_core::video::local_decoders().iter().map(|c| c.key().to_string()).collect() });
                        s.send(ClientMsg::SetState { muted: self.settings.muted.load(Ordering::Relaxed), deafened: self.settings.deafened.load(Ordering::Relaxed) });
                    }
                    ServerMsg::Error { message } => {
                        self.error = Some(tr_dyn(&message));
                        return Some(tr_dyn(&message));
                    }
                    ServerMsg::State { channels, users } => {
                        // 已经离开服务器的人，新名单里没有了：先记下名字，写「小鱼 走了」用
                        let before: HashMap<u32, String> = s.users.iter().map(|u| (u.id, u.name.clone())).collect();
                        s.channels = channels;
                        s.users = users;
                        s.server_names = s.users.iter().map(|u| (u.id, u.name.clone())).collect();
                        sync_routes(s, &self.saved, &self.voice);
                        if let Some(e) = &s.e2e {
                            e.lock().unwrap().tags = s.users.iter().map(|u| (u.id, u.tag.clone())).collect();
                        }
                        apply_names(s, self.saved.name.trim());
                        self.chats.follow_people(&s.users);
                        let mut coming_back = false;
                        if let (Some(ch), Some(me)) = (self.rejoin, s.me()) {
                            coming_back = me.channel_id.is_none() && s.channels.iter().any(|c| c.id == ch);
                            if coming_back {
                                s.send(ClientMsg::JoinChannel { channel_id: ch });
                            }
                            self.rejoin = None;
                        }
                        let my_ch = s.my_ch();
                        // 回到了断线前的频道（或者不用回）：换回真实的名单
                        if self.old.as_ref().is_some_and(|(o, _)| !coming_back && (o.my_ch.is_none() || my_ch.is_some() || !s.channels.iter().any(|c| Some(c.id) == o.my_ch))) {
                            self.old = None;
                        }
                        let mut others: Vec<u32> = s.users.iter().filter(|u| u.id != s.user_id && my_ch.is_some() && u.channel_id == my_ch).map(|u| u.id).collect();
                        others.sort_unstable();
                        // 「小鱼 进来了 / 走了」：只写我待着的频道，刚进频道时不把已经在的人写一遍
                        if let (Some((c, prev)), Some(my)) = (s.last_members.take().filter(|(c, _)| *c == my_ch), my_ch) {
                            debug_assert_eq!(c, my_ch);
                            for id in others.iter().filter(|i| !prev.contains(i)) {
                                self.chats.moved(Place::Ch(my), s.name_of(*id), sysmsg::CAME);
                            }
                            for id in prev.iter().filter(|i| !others.contains(i)) {
                                if let Some(n) = s.users.iter().find(|u| u.id == *id).map(|u| &u.name).or_else(|| before.get(id)) {
                                    self.chats.moved(Place::Ch(my), n.clone(), sysmsg::LEFT);
                                }
                            }
                        }
                        s.last_members = Some((my_ch, others.clone()));
                        if let Some(l) = self.voice.current_link() {
                            l.in_channel.store(my_ch.is_some(), Ordering::Relaxed);
                            l.set_others(others.clone());
                        }
                        let ids: Vec<u32> = s.users.iter().map(|u| u.id).collect();
                        self.mixer.lock().unwrap().retain_users(|id| ids.contains(&id));
                        sync_volumes(s, &self.saved, &self.mixer);
                        *self.voice.caps.lock().unwrap() = s.users.iter().map(|u| (u.id, u.decoders.clone())).collect();
                        if let Some(e2e) = &s.e2e {
                            let mut e = e2e.lock().unwrap();
                            e.retain_online(&ids);
                            e.set_channel_others(others);
                        }
                        in_channel_now = Some(my_ch.is_some());
                        // 看的人停了共享或不在同一个频道了：不看了
                        let still: Vec<u32> = s.users.iter().filter(|u| u.sharing.is_some() && my_ch.is_some() && u.channel_id == my_ch).map(|u| u.id).collect();
                        let gone: Vec<u32> = VIEWS.lock().unwrap().as_ref().map(|m| m.keys().copied().filter(|id| !still.contains(id)).collect()).unwrap_or_default();
                        for id in gone {
                            set_watch(&self.voice, id, false);
                        }
                        // 离开频道：共享跟着停（服务器那边也停了）
                        if my_ch.is_none() {
                            stop_sharer();
                        }
                    }
                    ServerMsg::KeyframeRequest { .. } => {
                        if let Some(sh) = SHARER.lock().unwrap().as_mut() {
                            sh.request_keyframe();
                        }
                    }
                    ServerMsg::VideoReport { by, loss, rtt } => {
                        if let Some(l) = self.voice.current_link() {
                            l.on_video_report(by, loss, rtt);
                        }
                    }
                    ServerMsg::System { text } => {
                        let ch = s.my_ch();
                        let my = ch.and_then(|c| s.channels.iter().find(|x| x.id == c)).map(|c| (c.id, c.name.as_str()));
                        let in_mine = |n: &str| s.users.iter().any(|u| u.channel_id == ch && (u.name == n || s.server_names.get(&u.id).is_some_and(|sn| sn == n)));
                        self.chats.on_system(&s.real_names_in(&text), my, in_mine);
                    }
                    ServerMsg::Watchers { ids, low, direct, server, cursor } => {
                        if let Some(l) = self.voice.current_link() {
                            l.set_watchers(ids, low);
                            l.set_watcher_routes(direct, server);
                            l.set_watchers_cursor(cursor);
                        }
                    }
                    ServerMsg::Peers { peers } => {
                        if let Some(l) = self.voice.current_link() {
                            l.on_peers(peers);
                        }
                    }
                    ServerMsg::ListenLoss { pct } => voice::LISTEN_LOSS.store(pct.min(100), Ordering::Relaxed),
                    ServerMsg::PunchAt { peer, in_ms } => {
                        if let Some(l) = self.voice.current_link() {
                            l.punch_at(peer, in_ms);
                        }
                    }
                    ServerMsg::Relays { routes } => {
                        if let Some(l) = self.voice.current_link() {
                            l.set_relays(routes);
                        }
                    }
                    ServerMsg::VoiceFallback { ids } => {
                        if let Some(l) = self.voice.current_link() {
                            l.set_server_fallback(ids);
                        }
                    }
                    ServerMsg::VideoRelays { routes } => {
                        if let Some(l) = self.voice.current_link() {
                            l.set_video_relays(routes);
                        }
                    }
                    ServerMsg::Restarting { text } => {
                        let text = if text.is_empty() { tr("服务器正在重启，几秒后会自动重新连上").to_string() } else { tr_dyn(&text) };
                        self.chats.push(here(s, self.rejoin), Line::system(text));
                    }
                    ServerMsg::Directory { entries } => {
                        for e in entries {
                            on_entry(s, &mut self.chats, self.rejoin, e);
                        }
                    }
                    ServerMsg::E2eJoin { entry } => on_entry(s, &mut self.chats, self.rejoin, entry),
                    ServerMsg::PeerKey { from, ct, sig } => {
                        if let Some(e2e) = &s.e2e {
                            e2e.lock().unwrap().on_peer_key(from, &ct, &sig);
                        }
                    }
                    ServerMsg::E2eBlob { from, blob, ts } => {
                        let got = s.e2e.as_ref().and_then(|e| e.lock().unwrap().on_blob(from, &blob, ts));
                        match got {
                            Some(BlobIn::Chat(c)) => {
                                let w = match c.ch {
                                    _ if c.dm => Place::Dm(c.from),
                                    // 频道编号不认识（刚删掉）：放我现在的频道
                                    Some(ch) if s.channels.iter().any(|x| x.id == ch) => Place::Ch(ch),
                                    Some(_) => here(s, None),
                                    None => Place::All,
                                };
                                if let (true, Some(u)) = (c.dm, s.users.iter().find(|u| u.id == c.from)) {
                                    self.chats.dm(u);
                                }
                                self.chats.push_in(w, user_line(s.name_of(c.from), c.from, c.text, ts, false, c.id.map(|i| Key(c.from, i)), c.reply, c.special));
                            }
                            Some(BlobIn::Msg { from, ctl }) => {
                                // 编辑、撤回、结束投票只认原发送者（编号里就是他自己）
                                let key = match &ctl {
                                    MsgCtl::Recall { id, .. } | MsgCtl::Edit { id, .. } | MsgCtl::PollClose { id, .. } => Some(Key(from, *id)),
                                    MsgCtl::Vote { from: pf, id, .. } => Some(Key(*pf, *id)),
                                    MsgCtl::Read { .. } => None,
                                };
                                if let Some((k, w)) = key.and_then(|k| Some((k, self.chats.place_of(k, ctl.is_dm().then_some(from))?))) {
                                    match ctl {
                                        MsgCtl::Recall { .. } => self.chats.recall(w, k, voc_i18n::tr!("{peer} 撤回了一条消息", "peer" => s.name_of(from))),
                                        MsgCtl::Edit { text, .. } => self.chats.edit(w, k, text.chars().filter(|c| *c != '\r').take(voc_proto::MAX_CHAT_LEN).collect()),
                                        MsgCtl::Vote { choices, .. } => self.chats.vote(w, k, from, choices),
                                        MsgCtl::PollClose { .. } => self.chats.close_poll(w, k),
                                        MsgCtl::Read { .. } => {}
                                    }
                                }
                            }
                            Some(BlobIn::React { by, r }) => {
                                if let Some(w) = self.chats.place_of(Key(r.from, r.id), r.dm.then_some(by)) {
                                    self.chats.react(w, Key(r.from, r.id), &r.emoji, by, r.on);
                                }
                            }
                            // 图片（第 104 项）：先加一行「接收中」，块到齐、解密后再显示
                            Some(BlobIn::Image { from, meta, dm }) => {
                                let line = Line {
                                    kind: "image",
                                    from: s.name_of(from),
                                    from_id: from,
                                    ts,
                                    key: Some(Key(from, meta.id)),
                                    image: Some(ImageView { state: "receiving", got: 0, total: meta.chunks, width: meta.width, height: meta.height, error: None }),
                                    ..Default::default()
                                };
                                if let (true, Some(u)) = (dm, s.users.iter().find(|u| u.id == from)) {
                                    self.chats.dm(u);
                                }
                                // 图片只发给同频道的人或私聊
                                self.chats.push_in(if dm { Place::Dm(from) } else { here(s, None) }, line);
                                image_events.extend(self.images.on_meta(from, meta));
                            }
                            // 文件、标注、远程控制：手机版还没有
                            _ => {}
                        }
                    }
                    _ => {}
                },
            }
        }
        if let Some(e2e) = &s.e2e {
            let mut e = e2e.lock().unwrap();
            for m in e.take_outgoing() {
                s.conn.send(m);
            }
            for u in e.take_undelivered() {
                self.chats.undelivered(&u, &s.users);
                self.dirty = true;
            }
            if e.pins_dirty {
                e.pins_dirty = false;
                self.saved.pins.insert(s.server_key.clone(), e.pins.clone());
                self.save_due = Some(std::time::Instant::now()); // 下一轮写盘
            }
            if e.profiles_dirty {
                drop(e);
                apply_names(s, self.saved.name.trim());
                self.chats.real_names(|t| s.real_names_in(t));
                self.dirty = true;
            }
        }
        if !image_events.is_empty() {
            self.apply_image_events(image_events);
        }
        if let Some(on) = in_channel_now {
            self.sync_audio(on);
        }
        None
    }

    /// 界面上的频道和人
    fn shown(&self, s: &Live) -> Shown {
        // 线路（第 104 项）：和同频道的人现在走直连 / 队友中转 / 服务器，以及我手动选的。
        // 要在锁 e2e 之前问完：网络线程会拿着线路的锁等 e2e（第 108-6 项的死锁）
        let link = self.voice.current_link();
        let direct = link.as_ref().map(|l| l.direct_peers()).unwrap_or_default();
        let punch = link.as_ref().map(|l| l.punch_states()).unwrap_or_default();
        let relays = link.as_ref().map(|l| l.relays()).unwrap_or_default();
        // 加密身份：changed = 变了、暂停加密通信，要核对安全码（第 103 项）
        let e2e = s.e2e.as_ref().map(|e| e.lock().unwrap());
        let my_ch = s.my_ch();
        let prefs = self.saved.routes.get(&s.server_key);
        let user = |u: &UserInfo| {
            let m = e2e.as_ref().and_then(|e| e.members.get(&u.id));
            let changed = m.is_some_and(|m| m.trust == Trust::Changed);
            let safety = m.map(|m| m.safety.clone());
            // 资料（第 104 项，手机聊天补齐）：在线状态、名字颜色、称号、头像指纹（头像用 avatar 命令取）
            let prof = e2e.as_ref().and_then(|e| e.profiles.get(&u.id));
            let avatar = e2e.as_ref().and_then(|e| e.avatars.get(&u.id)).map(|(fp, _)| fp.clone());
            let route = (u.id != s.user_id && my_ch.is_some() && u.channel_id == my_ch).then(|| {
                let me = s.user_id;
                let (now, ms, via) = if let Some(q) = direct.get(&u.id) {
                    ("direct", q.rtt_ms, None)
                } else if let Some(r) = relays.iter().find(|r| (r.from == me && r.to == u.id) || (r.from == u.id && r.to == me)) {
                    ("via", r.ms, Some(s.name_of(r.via)))
                } else if matches!(punch.get(&u.id), Some(voice::PunchState::Punching(_)) | Some(voice::PunchState::WaitingKeys)) {
                    ("punching", 0, None)
                } else {
                    ("server", 0, None)
                };
                let p = prefs.and_then(|m| m.get(&u.name)).cloned().unwrap_or_default();
                let key = |d: bool, sv: bool| if d { "direct" } else if sv { "server" } else { "auto" };
                json!({
                    "now": now, "ms": ms, "via": via,
                    "voice": key(p.voice == voice::VoiceRoute::Direct, p.voice == voice::VoiceRoute::Server),
                    "video": key(p.video == voice::RoutePref::Direct, p.video == voice::RoutePref::Server),
                    "hide_ip": p.hide_ip,
                })
            });
            json!({ "id": u.id, "name": u.name, "channel": u.channel_id, "muted": u.muted, "deafened": u.deafened, "sharing": u.sharing.is_some(), "camera": u.sharing.as_deref().is_some_and(video::is_camera), "music": u.music, "admin": u.admin, "changed": changed, "safety": safety, "route": route,
                "status": prof.map(|p| p.status).unwrap_or(0), "status_text": prof.and_then(|p| p.status_text.clone()),
                "color": prof.and_then(|p| p.color), "title": prof.and_then(|p| p.title.clone()), "avatar": avatar, "hue": self.hues.hue(u.id),
                "vol": self.saved.volumes.get(&volume_key(&s.server_key, u)).copied().unwrap_or([1.0; 3]).map(sane_volume) })
        };
        Shown {
            server_name: s.server_name.clone(),
            me: s.user_id,
            my_ch,
            channels: s.channels.iter().map(|c| json!({ "id": c.id, "name": c.name, "commander": c.commander })).collect(),
            users: s.users.iter().map(user).collect(),
        }
    }

    fn snapshot(&mut self, v: u64) -> String {
        if let Screen::Main(s) = &self.screen {
            self.hues.update(&s.users.iter().map(|u| (u.id, u.name.as_str(), u.channel_id)).collect::<Vec<_>>());
        }
        // 在看的人和看画面的诊断（第 105 项）。先算好：放进下面的 json 里会在同一个语句里锁两次 VIEWS，卡死
        let watching: Vec<u32> = VIEWS.lock().unwrap().as_ref().map(|m| m.keys().copied().collect()).unwrap_or_default();
        let watch_diag = {
            let diag = WATCH_DIAG.lock().unwrap().clone().unwrap_or_default();
            let mut o = serde_json::Map::new();
            for &id in &watching {
                let d = diag.get(&id).copied().unwrap_or_default();
                let (rx, keys) = self.voice.video.rx_stats(id).map(|(st, k, _)| ((st.data_total, st.data_lost), k)).unwrap_or(((0, 0), 0));
                o.insert(
                    id.to_string(),
                    json!({ "rx_frags": rx.0, "rx_lost": rx.1, "key_requests": keys, "pulled": d.pulled, "decoded": d.decoded,
                            "errors": d.errors, "err": d.err, "codec": voc_core::codec::Codec::from_id(d.codec).label() }),
                );
            }
            Value::Object(o)
        };
        let (screen, live, reason) = match &self.screen {
            Screen::Login => ("login", None, String::new()),
            Screen::Connecting(_) => ("connecting", None, String::new()),
            // 连上了、还没回到原来的频道：照旧算在重连
            Screen::Main(s) => (if self.old.is_some() { "reconnecting" } else { "main" }, Some(s.as_ref()), String::new()),
            Screen::Reconnecting { reason, .. } => ("reconnecting", None, reason.clone()),
        };
        let fresh = if self.old.is_none() { live.map(|s| self.shown(s)) } else { None };
        let none = Shown { server_name: String::new(), me: 0, my_ch: None, channels: Vec::new(), users: Vec::new() };
        let shown = self.old.as_ref().map(|(o, _)| o).or(fresh.as_ref()).unwrap_or(&none);
        let snap = Snapshot {
            v,
            version: env!("CARGO_PKG_VERSION"),
            screen,
            error: &self.error,
            already_online: &self.already_online,
            saved_server: &self.saved.server,
            saved_name: &self.saved.name,
            has_code: !self.saved.code.is_empty(),
            ptt: self.saved.ptt,
            server_name: &shown.server_name,
            me: shown.me,
            channels: &shown.channels,
            users: &shown.users,
            chat: &self.chats.all,
            room: self.chats.room(shown.my_ch),
            dms: &self.chats.dms,
            unread_all: self.chats.unread_all,
            unread_room: self.chats.unread_room(shown.my_ch),
            muted: self.settings.muted.load(Ordering::Relaxed),
            deafened: self.settings.deafened.load(Ordering::Relaxed),
            audio_error: &self.audio_error,
            save_error: &self.save_error,
            reconnect_reason: reason,
            watching,
            watch_diag,
            my_share: SHARER.lock().unwrap().as_ref().map(|_| {
                let cam = live.and_then(|s| s.me()).and_then(|u| u.sharing.clone()).is_some_and(|d| video::is_camera(&d));
                if cam { "camera" } else { "screen" }
            }),
            my_safety: voc_proto::e2e::safety_code(&Identity::from_seed(&self.seed).public),
            p2p: !self.saved.no_p2p,
            relay: self.saved.relay,
            share_p2p_only: self.saved.share_p2p_only,
            denoise: !self.saved.no_denoise,
            vad_auto: !self.saved.vad_manual,
            vad_db: self.saved.vad_db(),
            lang: &self.saved.lang,
            speaker: !self.saved.earpiece,
            theme: self.saved.theme.filter(|t| *t < THEMES).unwrap_or(DEFAULT_THEME),
            mode: self.saved.mode.min(2),
        };
        serde_json::to_string(&snap).unwrap_or_default()
    }
}

/// 把手动线路（按昵称记）换成当前的编号交给链路（第 104 项，和电脑版 sync_routes 一样）
fn sync_routes(s: &Live, saved: &Saved, voice: &voice::VoiceState) {
    let Some(l) = voice.current_link() else { return };
    let id_of = |n: &str| s.users.iter().find(|u| u.name == n && u.id != s.user_id).map(|u| u.id);
    let map: HashMap<u32, voice::PeerPref> = match saved.routes.get(&s.server_key) {
        Some(m) => s
            .users
            .iter()
            .filter(|u| u.id != s.user_id)
            .filter_map(|u| m.get(&u.name).filter(|r| !r.is_default()).map(|r| (u.id, voice::PeerPref::from_route(r, id_of))))
            .collect(),
        None => HashMap::new(),
    };
    l.set_route_prefs(map);
}

/// 开始 / 停止看某人：交给 voc-core 收帧、重组，手机端的解码线程从 VIEWS 里取
fn set_watch(voice: &voice::VoiceState, user: u32, on: bool) {
    let mut g = VIEWS.lock().unwrap();
    let m = g.get_or_insert_with(HashMap::new);
    if on {
        match voice.video.watch(user, true) {
            Some(v) => {
                m.insert(user, v);
                applog::log(format!("手机观看 #{user}：开始"));
            }
            None => applog::log(format!("手机观看 #{user}：开不了（还没连上语音通道？）")),
        }
        if let Some(d) = WATCH_DIAG.lock().unwrap().as_mut() {
            d.remove(&user);
        }
    } else {
        m.remove(&user);
        voice.video.watch(user, false);
    }
}

fn clean(text: &str) -> String {
    text.chars().filter(|c| *c != '\r').take(voc_proto::MAX_CHAT_LEN).collect::<String>().trim().to_string()
}

/// 收到的图片：认得出的格式原样交给界面（Flutter 解码），认不出的丢掉
fn image_bytes(mut plain: Vec<u8>) -> Result<Vec<u8>, String> {
    match image::guess_format(&plain) {
        Ok(image::ImageFormat::Jpeg | image::ImageFormat::Png | image::ImageFormat::Gif | image::ImageFormat::WebP | image::ImageFormat::Bmp) => Ok(plain),
        _ => {
            voc_core::images::wipe(&mut plain);
            Err(tr("不是支持的图片格式（支持 PNG、JPEG、GIF、WebP、BMP）").into())
        }
    }
}

fn on_entry(s: &Live, chats: &mut Chats, rejoin: Option<u32>, entry: voc_proto::E2eEntry) {
    let Some(e2e) = &s.e2e else { return };
    let name = entry.name.clone();
    let r = e2e.lock().unwrap().on_entry(entry);
    match r {
        Err(why) => chats.push(here(s, rejoin), Line::system(format!("⚠ {why}"))),
        Ok(Trust::Changed) => chats.push(
            here(s, rejoin),
            Line::system(voc_i18n::tr!("⚠ {name} 的加密身份变了：可能换了设备，也可能有人冒充。已暂停与其加密通信。点他名字旁的 ⚠ 核对安全码，一致后点「信任」。", "name" => name)),
        ),
        Ok(_) => {}
    }
}

/// 名字：自己用本机的昵称，别人用端到端收到的真名（还没收到就用服务器给的），同名的加「 #编号」（和电脑版一样）
fn apply_names(s: &mut Live, my_real: &str) {
    let profiles: HashMap<u32, String> = match &s.e2e {
        Some(e) => {
            let mut e = e.lock().unwrap();
            e.profiles_dirty = false;
            e.profiles.iter().filter_map(|(id, p)| p.name.clone().map(|n| (*id, n))).collect()
        }
        None => HashMap::new(),
    };
    let me = s.user_id;
    for u in s.users.iter_mut() {
        let base = s.server_names.get(&u.id).cloned().unwrap_or_else(|| u.name.clone());
        u.name = if u.id == me && !my_real.is_empty() { my_real.to_string() } else { profiles.get(&u.id).cloned().unwrap_or(base) };
    }
    let mut count: HashMap<String, u32> = HashMap::new();
    for u in &s.users {
        *count.entry(u.name.clone()).or_default() += 1;
    }
    for u in s.users.iter_mut() {
        if count.get(&u.name).copied().unwrap_or(0) > 1 {
            u.name = format!("{} #{}", u.name, u.id);
        }
    }
}

/// 「同一授权码在别处在线」的错误里带着 (设备名, 登录时间)
fn parse_already_online(e: &str) -> Option<(String, u64)> {
    let rest = e.strip_prefix(net::ALREADY_ONLINE)?;
    let (dev, since) = rest.split_once('\t')?;
    Some((dev.to_string(), since.parse().unwrap_or(0)))
}
