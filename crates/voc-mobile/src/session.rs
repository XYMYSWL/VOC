//! 手机版的会话（第 100 项）：一个后台线程跑登录、频道、语音、端到端聊天，界面只读状态快照、发操作。
//! 做法和电脑版 App::poll_network 一样（同一套 voc-core），先只做语音 + 文字聊天；屏幕共享、摄像头、图片、文件以后加。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use voc_core::audio::{self, AudioStreams, Mixer, Settings};
use voc_core::denoise::{self, DenoiseMode, DenoiseSlot};
use voc_core::e2e::{BlobIn, E2e, Trust};
use voc_core::net::{self, Conn, NetEvent};
use voc_core::{applog, voice};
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
/// 聊天最多留多少条（和电脑版一样）
const MAX_LINES: usize = 1000;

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
    /// reply = 回复哪条：[发送者, 编号]；文字以 / 开头是小命令（/roll /coin /pick）
    Chat {
        text: String,
        #[serde(default)]
        reply: Option<(u32, u64)>,
    },
    Dm {
        to: u32,
        text: String,
        #[serde(default)]
        reply: Option<(u32, u64)>,
    },
    /// 第 104 项（手机聊天补齐）。to = 私聊对象，没有 = 频道
    Poll {
        question: String,
        options: Vec<String>,
        #[serde(default)]
        multi: bool,
        #[serde(default)]
        to: Option<u32>,
    },
    Edit {
        key: (u32, u64),
        text: String,
        #[serde(default)]
        to: Option<u32>,
    },
    Recall {
        key: (u32, u64),
        #[serde(default)]
        to: Option<u32>,
    },
    React {
        key: (u32, u64),
        emoji: String,
        on: bool,
        #[serde(default)]
        to: Option<u32>,
    },
    Vote {
        key: (u32, u64),
        choices: Vec<u8>,
        #[serde(default)]
        to: Option<u32>,
    },
    ClosePoll {
        key: (u32, u64),
        #[serde(default)]
        to: Option<u32>,
    },
    /// 发图片：path 是原生那边选好、转成 JPEG 放在缓存目录里的临时文件（读完就删）
    SendImage {
        path: String,
        #[serde(default)]
        to: Option<u32>,
    },
    /// 取一张图片的数据（base64），界面显示用
    Image { from: u32, id: u64 },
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

/// 聊天的一行
#[derive(Serialize, Clone, Debug, Default)]
struct Line {
    /// user / system / image
    kind: &'static str,
    from: String,
    from_id: u32,
    text: String,
    ts: u64,
    mine: bool,
    /// (发送者, 消息编号)：回复 / 编辑 / 撤回 / 回应 / 投票 / 图片用（第 104 项起界面也要）
    key: Option<(u32, u64)>,
    edited: bool,
    /// 回复的是哪条（第 104 项，手机聊天补齐）
    #[serde(skip_serializing_if = "Option::is_none")]
    reply: Option<voc_proto::e2e::ReplyRef>,
    /// 表情回应：(表情, 谁)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    reactions: Vec<(String, Vec<u32>)>,
    /// 投票
    #[serde(skip_serializing_if = "Option::is_none")]
    poll: Option<PollView>,
    /// 图片：接收 / 发送进度和结果（图片本身用 image 命令按 key 取）
    #[serde(skip_serializing_if = "Option::is_none")]
    image: Option<ImageView>,
}

/// 一个投票：每个人投了哪几项（后投的覆盖先投的）
#[derive(Serialize, Clone, Debug)]
struct PollView {
    question: String,
    options: Vec<String>,
    multi: bool,
    votes: std::collections::BTreeMap<u32, Vec<u8>>,
    closed: bool,
}

#[derive(Serialize, Clone, Debug)]
struct ImageView {
    /// receiving / sending / ready / failed
    state: &'static str,
    got: u32,
    total: u32,
    width: u32,
    height: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

impl Line {
    fn system(text: impl Into<String>) -> Self {
        Line { kind: "system", text: text.into(), ts: voc_proto::now_millis(), ..Default::default() }
    }
}

/// 收到 / 发出的消息：投票变成投票卡片，小命令的结果按看的人自己的语言显示（第 104 项，和电脑版一样）
fn user_line(from: String, from_id: u32, text: String, ts: u64, mine: bool, key: Option<(u32, u64)>, reply: Option<voc_proto::e2e::ReplyRef>, special: Option<voc_proto::e2e::Special>) -> Line {
    let mut l = Line { kind: "user", from, from_id, text, ts, mine, key, reply, ..Default::default() };
    match special.and_then(|s| s.sanitized()) {
        Some(voc_proto::e2e::Special::Poll { question, options, multi }) => {
            l.text = question.clone();
            l.poll = Some(PollView { question, options, multi, votes: Default::default(), closed: false });
        }
        Some(voc_proto::e2e::Special::Cmd { cmd, spec, result }) => {
            l.text = voc_core::chatcmd::cmd_text(&l.from, &(cmd, spec, result));
        }
        None => {}
    }
    l
}

#[derive(Serialize, Clone, Debug, Default)]
struct Dm {
    peer: u32,
    name: String,
    lines: Vec<Line>,
    unread: u32,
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
    fn name_of(&self, id: u32) -> String {
        self.users.iter().find(|u| u.id == id).map(|u| u.name.clone()).unwrap_or_else(|| format!("#{id}"))
    }
}

/// 给界面的状态快照
#[derive(Serialize)]
struct Snapshot<'a> {
    v: u64,
    /// login / connecting / main / reconnecting
    screen: &'static str,
    error: &'a Option<String>,
    /// 同一授权码在别处在线：(设备名, 登录时间)，界面问要不要顶掉
    already_online: &'a Option<(String, u64)>,
    saved_server: &'a str,
    saved_name: &'a str,
    has_code: bool,
    ptt: bool,
    server_name: String,
    me: u32,
    channels: Vec<Value>,
    users: Vec<Value>,
    chat: &'a [Line],
    dms: &'a [Dm],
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
    image_data: HashMap<(u32, u64), Vec<u8>>,
    uploads: Vec<((u32, u64), Arc<std::sync::atomic::AtomicU32>)>,
    screen: Screen,
    error: Option<String>,
    already_online: Option<(String, u64)>,
    /// 这次登录用的（重连也用）
    login: Option<(String, String, String)>,
    takeover: bool,
    rejoin: Option<u32>,
    chat: Vec<Line>,
    dms: Vec<Dm>,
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
        chat: Vec::new(),
        dms: Vec::new(),
        dirty: true,
        refuse_save,
        save_error: None,
        save_due: None,
    };
    if let Some(n) = load_note {
        push(&mut eng.chat, Line::system(n.clone()));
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
                self.chat.clear();
                self.dms.clear();
            }
            Cmd::Join { channel } => self.with_live(|s| s.send(ClientMsg::JoinChannel { channel_id: channel }))?,
            Cmd::Leave => self.with_live(|s| s.send(ClientMsg::LeaveChannel))?,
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
            Cmd::Chat { text, reply } => self.send_text(None, &text, reply, None)?,
            Cmd::Dm { to, text, reply } => self.send_text(Some(to), &text, reply, None)?,
            Cmd::Poll { question, options, multi, to } => {
                let sp = voc_proto::e2e::Special::Poll { question: question.clone(), options, multi }
                    .sanitized()
                    .ok_or_else(|| tr("投票要有问题和 2～10 个选项").to_string())?;
                self.send_text(to, &format!("📊 {}", question.trim()), None, Some(sp))?;
            }
            Cmd::Edit { key, text, to } => {
                let text = clean(&text);
                let Screen::Main(s) = &self.screen else { return Err(tr("还没连上服务器").into()) };
                if key.0 != s.user_id || text.is_empty() {
                    return Err(tr("只能编辑自己发的消息").into());
                }
                let Some(e2e) = &s.e2e else { return Err(tr("端到端加密还没准备好，请稍等").into()) };
                e2e.lock().unwrap().send_msg_ctl(&ctl_targets(s, to), &MsgCtl::Edit { id: key.1, text: text.clone(), dm: to.is_some() });
                if let Some(l) = lines_mut(&mut self.chat, &mut self.dms, to).and_then(|ls| ls.iter_mut().find(|l| l.key == Some(key))) {
                    l.text = text;
                    l.edited = true;
                }
            }
            Cmd::Recall { key, to } => {
                let Screen::Main(s) = &self.screen else { return Err(tr("还没连上服务器").into()) };
                if key.0 != s.user_id {
                    return Err(tr("只能撤回自己发的消息").into());
                }
                let Some(e2e) = &s.e2e else { return Err(tr("端到端加密还没准备好，请稍等").into()) };
                e2e.lock().unwrap().send_msg_ctl(&ctl_targets(s, to), &MsgCtl::Recall { id: key.1, dm: to.is_some() });
                if let Some(l) = lines_mut(&mut self.chat, &mut self.dms, to).and_then(|ls| ls.iter_mut().find(|l| l.key == Some(key))) {
                    *l = Line::system(tr("你撤回了一条消息"));
                }
                if let Some(mut b) = self.image_data.remove(&key) {
                    voc_core::images::wipe(&mut b);
                }
            }
            Cmd::React { key, emoji, on, to } => {
                if !voc_proto::e2e::REACTIONS.contains(&emoji.as_str()) {
                    return Err(tr("不支持这个表情").into());
                }
                let Screen::Main(s) = &self.screen else { return Err(tr("还没连上服务器").into()) };
                let Some(e2e) = &s.e2e else { return Err(tr("端到端加密还没准备好，请稍等").into()) };
                let me = s.user_id;
                e2e.lock().unwrap().send_react(&ctl_targets(s, to), &voc_proto::e2e::React { from: key.0, id: key.1, emoji: emoji.clone(), on, dm: to.is_some() });
                if let Some(ls) = lines_mut(&mut self.chat, &mut self.dms, to) {
                    apply_reaction(ls, key, &emoji, me, on);
                }
            }
            Cmd::Vote { key, choices, to } => {
                let Screen::Main(s) = &self.screen else { return Err(tr("还没连上服务器").into()) };
                let Some(e2e) = &s.e2e else { return Err(tr("端到端加密还没准备好，请稍等").into()) };
                let me = s.user_id;
                e2e.lock().unwrap().send_msg_ctl(&ctl_targets(s, to), &MsgCtl::Vote { from: key.0, id: key.1, choices: choices.clone(), dm: to.is_some() });
                if let Some(ls) = lines_mut(&mut self.chat, &mut self.dms, to) {
                    apply_vote(ls, key, me, choices);
                }
            }
            Cmd::ClosePoll { key, to } => {
                let Screen::Main(s) = &self.screen else { return Err(tr("还没连上服务器").into()) };
                if key.0 != s.user_id {
                    return Err(tr("只有发起人能结束投票").into());
                }
                let Some(e2e) = &s.e2e else { return Err(tr("端到端加密还没准备好，请稍等").into()) };
                e2e.lock().unwrap().send_msg_ctl(&ctl_targets(s, to), &MsgCtl::PollClose { id: key.1, dm: to.is_some() });
                if let Some(ls) = lines_mut(&mut self.chat, &mut self.dms, to) {
                    close_poll(ls, key);
                }
            }
            Cmd::SendImage { path, to } => self.send_image(&path, to)?,
            Cmd::Image { from, id } => {
                let b = self.image_data.get(&(from, id)).ok_or_else(|| tr("图片还没收好").to_string())?;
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
            Cmd::ReadDm { peer } => {
                if let Some(t) = self.dms.iter_mut().find(|t| t.peer == peer) {
                    t.unread = 0;
                }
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
                push(&mut self.chat, Line::system(voc_i18n::tr!("已信任 {name} 的新身份，恢复加密通信", "name" => name)));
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
        }
    }

    /// 发一条文字（频道 / 私聊）：回复、小命令、投票（第 104 项）
    fn send_text(&mut self, to: Option<u32>, text: &str, reply: Option<(u32, u64)>, special: Option<voc_proto::e2e::Special>) -> Result<(), String> {
        let mut text = clean(text);
        let Screen::Main(s) = &self.screen else { return Err(tr("还没连上服务器").into()) };
        let Some(e2e) = s.e2e.clone() else { return Err(tr("端到端加密还没准备好，请稍等").into()) };
        if to.is_none() && s.me().and_then(|u| u.channel_id).is_none() {
            return Err(tr("先进一个频道才能在频道里发消息").into());
        }
        let me = s.user_id;
        let my_name = s.name_of(me);
        let mut special = special;
        if special.is_none() && text.starts_with('/') {
            let people: Vec<String> = match to {
                Some(p) => vec![my_name.clone(), s.name_of(p)],
                None => {
                    let ch = s.me().and_then(|u| u.channel_id);
                    s.users.iter().filter(|u| u.channel_id == ch).map(|u| u.name.clone()).collect()
                }
            };
            let (sp, fallback) = voc_core::chatcmd::run_command(&text, &my_name, &people)?;
            special = Some(sp);
            text = fallback;
        }
        if text.is_empty() {
            return Ok(());
        }
        let reply_ref = reply.and_then(|k| {
            let lines = match to {
                Some(p) => &self.dms.iter().find(|t| t.peer == p)?.lines,
                None => &self.chat,
            };
            let l = lines.iter().find(|l| l.key == Some(k))?;
            Some(voc_proto::e2e::ReplyRef { from: k.0, id: k.1, name: l.from.clone(), text: l.text.chars().take(voc_proto::e2e::REPLY_SNIPPET).collect() })
        });
        let id = match to {
            Some(p) => e2e.lock().unwrap().send_dm(p, &text, reply_ref.clone(), special.clone()).ok_or_else(|| tr("和对方的加密通道还没建立好，请稍等再发").to_string())?,
            None => {
                let (id, _, missing) = e2e.lock().unwrap().send_chat(&text, reply_ref.clone(), special.clone());
                if !missing.is_empty() {
                    push(&mut self.chat, Line::system(voc_i18n::tr!("以下成员暂时收不到这条消息（加密尚未建立或身份待核对）：{0}", "0" => missing.join(tr("、")))));
                }
                id
            }
        };
        let peer_name = to.map(|p| s.name_of(p)).unwrap_or_default();
        let line = user_line(my_name, me, text, voc_proto::now_millis(), true, Some((me, id)), reply_ref, special);
        match to {
            Some(p) => push(&mut dm_thread(&mut self.dms, p, &peer_name).lines, line),
            None => push(&mut self.chat, line),
        }
        Ok(())
    }

    /// 发图片（第 104 项）：读原生那边准备好的 JPEG 临时文件（读完就删），端到端加密分块上传
    fn send_image(&mut self, path: &str, to: Option<u32>) -> Result<(), String> {
        let path = PathBuf::from(path);
        let bytes = std::fs::read(&path).map_err(|e| e.to_string());
        // 只删我们自己放的临时文件（原生那边起名 voc-pick-*）
        if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("voc-pick-")) {
            let _ = std::fs::remove_file(&path);
        }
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
            None => {
                let Some(ch) = s.me().and_then(|u| u.channel_id) else { return Err(tr("先进一个频道才能在频道里发消息").into()) };
                s.users.iter().filter(|u| u.id != s.user_id && u.channel_id == Some(ch)).map(|u| u.id).collect()
            }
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
        let peer_name = to.map(|p| s.name_of(p)).unwrap_or_default();
        let progress = Arc::new(std::sync::atomic::AtomicU32::new(0));
        voc_core::images::spawn_upload(s.conn.tx.clone(), id, key, bytes.clone(), progress.clone());
        // 自己这边显示用：留一份在内存里
        self.image_data.insert((me, id), bytes);
        self.uploads.push(((me, id), progress));
        let line = Line {
            kind: "image",
            from: my_name,
            from_id: me,
            ts: voc_proto::now_millis(),
            mine: true,
            key: Some((me, id)),
            image: Some(ImageView { state: "sending", got: 0, total, width, height, error: None }),
            ..Default::default()
        };
        match to {
            Some(p) => push(&mut dm_thread(&mut self.dms, p, &peer_name).lines, line),
            None => push(&mut self.chat, line),
        }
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
                E::Progress { key, .. } | E::Ready { key, .. } | E::Failed { key, .. } => *key,
            };
            let line = self.chat.iter_mut().chain(self.dms.iter_mut().flat_map(|t| t.lines.iter_mut())).find(|l| l.key == Some(key));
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
                if let Some(v) = self.chat.iter_mut().chain(self.dms.iter_mut().flat_map(|t| t.lines.iter_mut())).find(|l| l.key == Some(*key)).and_then(|l| l.image.as_mut()) {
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
                    push(&mut self.chat, Line::system(tr("已重新连接")));
                    self.screen = Screen::Main(Box::new(l));
                    self.dirty = true;
                }
                Some(Ok(Err(e))) if e.starts_with(net::ALREADY_ONLINE) => {
                    self.already_online = parse_already_online(&e);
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
                if let Some(reason) = self.poll_network() {
                    if let Screen::Main(s) = &self.screen {
                        self.rejoin = s.me().and_then(|u| u.channel_id);
                        for u in s.e2e.iter().flat_map(|e| e.lock().unwrap().abandon()) {
                            undelivered_line(&mut self.chat, &mut self.dms, &s.users, &u);
                        }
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
                            push(&mut self.chat, Line::system(voc_i18n::tr!("语音通道建立失败：{e}", "e" => e)));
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
                        s.channels = channels;
                        s.users = users;
                        s.server_names = s.users.iter().map(|u| (u.id, u.name.clone())).collect();
                        sync_routes(s, &self.saved, &self.voice);
                        if let Some(e) = &s.e2e {
                            e.lock().unwrap().tags = s.users.iter().map(|u| (u.id, u.tag.clone())).collect();
                        }
                        apply_names(s, self.saved.name.trim());
                        if let (Some(ch), Some(me)) = (self.rejoin, s.me()) {
                            if me.channel_id.is_none() && s.channels.iter().any(|c| c.id == ch) {
                                s.send(ClientMsg::JoinChannel { channel_id: ch });
                            }
                            self.rejoin = None;
                        }
                        let my_ch = s.me().and_then(|u| u.channel_id);
                        let others: Vec<u32> = s.users.iter().filter(|u| u.id != s.user_id && my_ch.is_some() && u.channel_id == my_ch).map(|u| u.id).collect();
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
                    ServerMsg::System { text } => push(&mut self.chat, Line::system(tr_dyn(&text))),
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
                        push(&mut self.chat, Line::system(text));
                    }
                    ServerMsg::Directory { entries } => {
                        for e in entries {
                            on_entry(s, &mut self.chat, e);
                        }
                    }
                    ServerMsg::E2eJoin { entry } => on_entry(s, &mut self.chat, entry),
                    ServerMsg::PeerKey { from, ct, sig } => {
                        if let Some(e2e) = &s.e2e {
                            e2e.lock().unwrap().on_peer_key(from, &ct, &sig);
                        }
                    }
                    ServerMsg::E2eBlob { from, blob, ts } => {
                        let got = s.e2e.as_ref().and_then(|e| e.lock().unwrap().on_blob(from, &blob, ts));
                        match got {
                            Some(BlobIn::Chat(c)) => {
                                let name = s.name_of(c.from);
                                let line = user_line(name.clone(), c.from, c.text, ts, false, c.id.map(|i| (c.from, i)), c.reply, c.special);
                                if c.dm {
                                    let t = dm_thread(&mut self.dms, c.from, &name);
                                    t.unread += 1;
                                    push(&mut t.lines, line);
                                } else {
                                    push(&mut self.chat, line);
                                }
                            }
                            Some(BlobIn::Msg { from, ctl }) => {
                                let dm = ctl.is_dm();
                                let lines = if dm { self.dms.iter_mut().find(|t| t.peer == from).map(|t| &mut t.lines) } else { Some(&mut self.chat) };
                                if let Some(lines) = lines {
                                    match ctl {
                                        MsgCtl::Recall { id, .. } => {
                                            if let Some(l) = lines.iter_mut().find(|l| l.key == Some((from, id))) {
                                                *l = Line::system(voc_i18n::tr!("{peer} 撤回了一条消息", "peer" => l.from.clone()));
                                            }
                                        }
                                        MsgCtl::Edit { id, text, .. } => {
                                            if let Some(l) = lines.iter_mut().find(|l| l.key == Some((from, id))) {
                                                l.text = text.chars().filter(|c| *c != '\r').take(voc_proto::MAX_CHAT_LEN).collect();
                                                l.edited = true;
                                            }
                                        }
                                        // 投票（第 104 项，手机聊天补齐）
                                        MsgCtl::Vote { from: pf, id, choices, .. } => apply_vote(lines, (pf, id), from, choices),
                                        MsgCtl::PollClose { id, .. } => close_poll(lines, (from, id)),
                                        _ => {}
                                    }
                                }
                            }
                            Some(BlobIn::React { by, r }) => {
                                if let Some(ls) = lines_mut(&mut self.chat, &mut self.dms, r.dm.then_some(by)) {
                                    apply_reaction(ls, (r.from, r.id), &r.emoji, by, r.on);
                                }
                            }
                            // 图片（第 104 项）：先加一行「接收中」，块到齐、解密后再显示
                            Some(BlobIn::Image { from, meta, dm }) => {
                                let name = s.name_of(from);
                                let line = Line {
                                    kind: "image",
                                    from: name.clone(),
                                    from_id: from,
                                    ts,
                                    key: Some((from, meta.id)),
                                    image: Some(ImageView { state: "receiving", got: 0, total: meta.chunks, width: meta.width, height: meta.height, error: None }),
                                    ..Default::default()
                                };
                                if dm {
                                    let t = dm_thread(&mut self.dms, from, &name);
                                    t.unread += 1;
                                    push(&mut t.lines, line);
                                } else {
                                    push(&mut self.chat, line);
                                }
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
                undelivered_line(&mut self.chat, &mut self.dms, &s.users, &u);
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

    fn snapshot(&self, v: u64) -> String {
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
            Screen::Main(s) => ("main", Some(s.as_ref()), String::new()),
            Screen::Reconnecting { reason, .. } => ("reconnecting", None, reason.clone()),
        };
        let channels = live
            .map(|s| s.channels.iter().map(|c| json!({ "id": c.id, "name": c.name, "commander": c.commander })).collect())
            .unwrap_or_default();
        let users = live
            .map(|s| {
                // 线路（第 104 项）：和同频道的人现在走直连 / 队友中转 / 服务器，以及我手动选的。
                // 要在锁 e2e 之前问完：网络线程会拿着线路的锁等 e2e（第 108-6 项的死锁）
                let link = self.voice.current_link();
                let direct = link.as_ref().map(|l| l.direct_peers()).unwrap_or_default();
                let punch = link.as_ref().map(|l| l.punch_states()).unwrap_or_default();
                let relays = link.as_ref().map(|l| l.relays()).unwrap_or_default();
                // 加密身份：changed = 变了、暂停加密通信，要核对安全码（第 103 项）
                let e2e = s.e2e.as_ref().map(|e| e.lock().unwrap());
                let my_ch = s.me().and_then(|u| u.channel_id);
                let prefs = self.saved.routes.get(&s.server_key);
                s.users
                    .iter()
                    .map(|u| {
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
                            "color": prof.and_then(|p| p.color), "title": prof.and_then(|p| p.title.clone()), "avatar": avatar,
                            "vol": self.saved.volumes.get(&volume_key(&s.server_key, u)).copied().unwrap_or([1.0; 3]).map(sane_volume) })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let snap = Snapshot {
            v,
            screen,
            error: &self.error,
            already_online: &self.already_online,
            saved_server: &self.saved.server,
            saved_name: &self.saved.name,
            has_code: !self.saved.code.is_empty(),
            ptt: self.saved.ptt,
            server_name: live.map(|s| s.server_name.clone()).unwrap_or_default(),
            me: live.map(|s| s.user_id).unwrap_or(0),
            channels,
            users,
            chat: &self.chat,
            dms: &self.dms,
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

fn push(lines: &mut Vec<Line>, l: Line) {
    lines.push(l);
    if lines.len() > MAX_LINES {
        lines.drain(..lines.len() - MAX_LINES);
    }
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

/// 编辑 / 撤回 / 回应 / 投票要通知的人：私聊 = 对方，频道 = 服务器上其他人（和电脑版一样）
fn ctl_targets(s: &Live, to: Option<u32>) -> Vec<u32> {
    match to {
        Some(p) => vec![p],
        None => s.users.iter().map(|u| u.id).filter(|i| *i != s.user_id).collect(),
    }
}

/// 频道（to = None）或和某人的私聊
fn lines_mut<'a>(chat: &'a mut Vec<Line>, dms: &'a mut [Dm], to: Option<u32>) -> Option<&'a mut Vec<Line>> {
    match to {
        Some(p) => dms.iter_mut().find(|t| t.peer == p).map(|t| &mut t.lines),
        None => Some(chat),
    }
}

fn apply_reaction(lines: &mut [Line], msg: (u32, u64), emoji: &str, by: u32, on: bool) {
    let Some(l) = lines.iter_mut().rev().find(|l| l.key == Some(msg)) else { return };
    match l.reactions.iter().position(|(e, _)| e == emoji) {
        Some(k) => {
            let who = &mut l.reactions[k].1;
            who.retain(|w| *w != by);
            if on {
                who.push(by);
            }
            if who.is_empty() {
                l.reactions.remove(k);
            }
        }
        None if on => l.reactions.push((emoji.to_string(), vec![by])),
        None => {}
    }
}

fn apply_vote(lines: &mut [Line], poll: (u32, u64), by: u32, mut choices: Vec<u8>) {
    let Some(p) = lines.iter_mut().rev().find(|l| l.key == Some(poll)).and_then(|l| l.poll.as_mut()) else { return };
    if p.closed {
        return;
    }
    choices.retain(|c| (*c as usize) < p.options.len());
    choices.sort_unstable();
    choices.dedup();
    if !p.multi {
        choices.truncate(1);
    }
    if choices.is_empty() {
        p.votes.remove(&by);
    } else {
        p.votes.insert(by, choices);
    }
}

fn close_poll(lines: &mut [Line], poll: (u32, u64)) {
    if let Some(p) = lines.iter_mut().rev().find(|l| l.key == Some(poll)).and_then(|l| l.poll.as_mut()) {
        p.closed = true;
    }
}

fn dm_thread<'a>(dms: &'a mut Vec<Dm>, peer: u32, name: &str) -> &'a mut Dm {
    let i = match dms.iter().position(|t| t.peer == peer) {
        Some(i) => i,
        None => {
            dms.push(Dm { peer, name: name.to_string(), lines: Vec::new(), unread: 0 });
            dms.len() - 1
        }
    };
    dms[i].name = name.to_string();
    &mut dms[i]
}

/// 有一条聊天没送到：在它所在的聊天里说清楚没送到谁（第 108-1 项）
fn undelivered_line(chat: &mut Vec<Line>, dms: &mut [Dm], users: &[UserInfo], u: &voc_core::e2e::Undelivered) {
    applog::log(format!("聊天：一条消息没送到 {} 人（加密没建立好或对方离线）", u.to.len()));
    let line = Line::system(u.notice(|id| users.iter().find(|x| x.id == id).map(|x| x.name.clone())));
    match u.to.first().and_then(|(id, _)| dms.iter_mut().find(|t| t.peer == *id)) {
        Some(t) if u.dm => push(&mut t.lines, line),
        _ => push(chat, line),
    }
}

fn on_entry(s: &mut Live, chat: &mut Vec<Line>, entry: voc_proto::E2eEntry) {
    let Some(e2e) = &s.e2e else { return };
    let name = entry.name.clone();
    match e2e.lock().unwrap().on_entry(entry) {
        Err(why) => push(chat, Line::system(format!("⚠ {why}"))),
        Ok(Trust::Changed) => push(
            chat,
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
