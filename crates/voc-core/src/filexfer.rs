//! 文件传输（第 92 项）：一次发给一个人，最大 500 MB，只走 P2P 直连（打不通就不传），服务器只转交端到端加密的请求 / 回复。
//!
//! - 发送方选文件 → 后台算 SHA-256 → 发请求（文件名、大小、校验值）→ 等对方点「接收…」选好保存位置 → 直连分块发；
//! - 接收方写到「文件名.part」，收齐后自己算一遍校验值，对上了才改成正式文件名；取消 / 失败删掉 .part；
//! - 可靠传输自己做：对方回确认（连续收到多少块 + 后面的位图），按发出时间判断丢包、补发；
//!   速度按往返时间控制——一轮里最小的往返时间比空闲时多出 40 ms 以上（线路开始排队、语音要变卡了）就退到实际送达速度以下，
//!   丢包突然比平时多 10% 以上也减速（线路本来就有的随机丢包只补发、不减速），
//!   否则慢慢加速，最多用到「直连上行预算」减去语音和画面占的那部分。语音和画面不经过这里，照常直接发。
//! - 直连断了先暂停，1 分钟内恢复就接着传，否则失败。
//!
//! 协议格式见 [`voc_proto::xfer`]。

use voc_i18n::tr;
use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use voc_proto::xfer::{self, Ack, FileCtl, CHUNK, WINDOW};

/// 请求发出后 / 收到后多久没人理就作废（用户定 2 分钟）
pub const OFFER_TTL: Duration = Duration::from_secs(120);
/// 直连断了最多等多久（用户定 1 分钟）
pub const PAUSE_MAX: Duration = Duration::from_secs(60);
/// 同时最多收几个文件（再多的自动回「忙」）
pub const MAX_INCOMING: usize = 3;
/// 发完等对方核对结果最多多久
const VERIFY_WAIT: Duration = Duration::from_secs(120);

// ------------------------------------------------------------ 状态（界面线程和传输线程共用）

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    /// 发送方：在算校验值
    Hashing,
    /// 发送方：请求已发出，等对方接收（截止时间）
    Offered(Instant),
    /// 接收方：等我点「接收…」（截止时间）
    Incoming(Instant),
    /// 接收方：「另存为」对话框开着
    Choosing(Instant),
    /// 在传（直连断了时 paused_since 有值）
    Running,
    /// 接收方：收齐了在核对；发送方：发完了等对方核对
    Verifying,
    /// 成功（接收方带保存的位置）
    Done(Option<PathBuf>),
    /// 失败 / 取消 / 拒绝 / 过期（原因）
    Failed(String),
}

pub struct Shared {
    stage: Mutex<Stage>,
    /// 已经确认送到的字节数
    pub done: AtomicU64,
    /// 现在的速度（字节 / 秒）
    pub rate: AtomicU64,
    /// 界面让传输线程停下（取消 / 断线 / 对方说完成了）
    pub cancel: AtomicBool,
    /// 直连断了从什么时候开始（在暂停等它恢复）
    pub paused_since: Mutex<Option<Instant>>,
    started: Mutex<Option<Instant>>,
}

impl Shared {
    pub fn new(stage: Stage) -> Arc<Self> {
        Arc::new(Self {
            stage: Mutex::new(stage),
            done: AtomicU64::new(0),
            rate: AtomicU64::new(0),
            cancel: AtomicBool::new(false),
            paused_since: Mutex::new(None),
            started: Mutex::new(None),
        })
    }

    pub fn stage(&self) -> Stage {
        self.stage.lock().unwrap().clone()
    }

    /// 改状态；已经结束（成功 / 失败）的不再改
    pub fn set(&self, s: Stage) -> bool {
        let mut cur = self.stage.lock().unwrap();
        if matches!(*cur, Stage::Done(_) | Stage::Failed(_)) {
            return false;
        }
        if s == Stage::Running && self.started.lock().unwrap().is_none() {
            *self.started.lock().unwrap() = Some(Instant::now());
        }
        *cur = s;
        true
    }

    pub fn finished(&self) -> bool {
        matches!(*self.stage.lock().unwrap(), Stage::Done(_) | Stage::Failed(_))
    }

    /// 平均速度（从开始传算，字节 / 秒）
    pub fn avg_rate(&self) -> u64 {
        let Some(t) = *self.started.lock().unwrap() else { return 0 };
        let s = t.elapsed().as_secs_f64();
        if s < 0.5 {
            return 0;
        }
        (self.done.load(Ordering::Relaxed) as f64 / s) as u64
    }

    pub fn paused_for(&self) -> Option<Duration> {
        self.paused_since.lock().unwrap().map(|t| t.elapsed())
    }

    fn set_paused(&self, on: bool) {
        let mut p = self.paused_since.lock().unwrap();
        match (on, p.is_some()) {
            (true, false) => *p = Some(Instant::now()),
            (false, true) => *p = None,
            _ => {}
        }
    }
}

// ------------------------------------------------------------ 线路

/// 传输线程怎么发包：真实情况是直连（[`LinkWire`]），测试里是模拟线路
pub trait Wire: Send {
    /// 直连发一个 udp::FILE 包；现在没直连返回 false
    fn send(&mut self, data: &[u8]) -> bool;
    /// 现在和对方有没有直连
    fn direct(&self) -> bool;
    /// 文件最多能用多少上行（字节 / 秒）
    fn cap_bytes(&self) -> f64;
}

pub struct LinkWire {
    pub voice: Arc<crate::voice::VoiceState>,
    pub peer: u32,
    buf: Vec<u8>,
}

impl LinkWire {
    pub fn new(voice: Arc<crate::voice::VoiceState>, peer: u32) -> Self {
        Self { voice, peer, buf: Vec::with_capacity(1500) }
    }
}

impl Wire for LinkWire {
    fn send(&mut self, data: &[u8]) -> bool {
        self.voice.current_link().is_some_and(|l| l.send_file(self.peer, data, &mut self.buf))
    }
    fn direct(&self) -> bool {
        self.voice.current_link().is_some_and(|l| l.file_direct(self.peer))
    }
    fn cap_bytes(&self) -> f64 {
        self.voice.current_link().map_or(125_000.0, |l| l.file_cap_bps() as f64 / 8.0)
    }
}

// ------------------------------------------------------------ 收到的包交给对应的传输线程

type Routes = HashMap<(u32, u64), mpsc::Sender<Vec<u8>>>;
static ROUTES: LazyLock<Mutex<Routes>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// 直连收到一个 udp::FILE 包（接收线程调用）
pub fn on_packet(peer: u32, data: &[u8]) {
    let Some(id) = xfer::packet_id(data) else { return };
    if let Some(tx) = ROUTES.lock().unwrap().get(&(peer, id)) {
        let _ = tx.send(data.to_vec());
    }
}

/// 登记一个传输的收包通道；返回的东西扔掉时自动注销
pub struct Route {
    key: (u32, u64),
}

impl Route {
    pub fn register(peer: u32, id: u64) -> (Self, mpsc::Receiver<Vec<u8>>) {
        let (tx, rx) = mpsc::channel();
        ROUTES.lock().unwrap().insert((peer, id), tx);
        (Self { key: (peer, id) }, rx)
    }
}

impl Drop for Route {
    fn drop(&mut self) {
        ROUTES.lock().unwrap().remove(&self.key);
    }
}

// ------------------------------------------------------------ 发送方的可靠传输 / 控速

/// 起始速度 256 KB/s，最低 32 KB/s
const START_RATE: f64 = 256.0 * 1024.0;
const MIN_RATE: f64 = 32.0 * 1024.0;
/// 往返时间比空闲时多出这么多（ms）就算线路在排队，减速
const QUEUE_MS: f64 = 40.0;
/// 一轮的丢包比平时多出这么多（突然变多 = 多半是自己发太快被路由器丢）就减速；
/// 线路本来就有的随机丢包（Wi-Fi、模拟丢包）不减速，补发就是了
const LOSS_SPIKE: f64 = 0.10;

pub struct SendEngine {
    pub id: u64,
    pub n: u32,
    size: u64,
    acked: Vec<u64>,
    acked_count: u32,
    /// 最小的还没确认的块
    cum: u32,
    /// 发出去还没确认的：块 → 最后一次发的时间
    inflight: HashMap<u32, Instant>,
    /// 判定丢了、等补发的
    lost: BTreeSet<u32>,
    next_new: u32,
    pub rate: f64,
    tokens: f64,
    last_tick: Instant,
    srtt: f64,
    rttvar: f64,
    /// 最小往返时间：本 10 秒窗口和上一个窗口里的最小值
    min_cur: f64,
    min_prev: f64,
    min_since: Instant,
    /// 一轮（约一个往返）的统计
    epoch_start: Instant,
    epoch_sent: u32,
    epoch_lost: u32,
    epoch_limited: bool,
    /// 这一轮里最小的往返时间（抖动大时也看得出线路有没有在排队）、这一轮新确认了多少块（实际送达速度）
    epoch_min_rtt: f64,
    epoch_acked: u32,
    /// 平时的丢包率（每轮平滑）
    loss_avg: f64,
    last_down: Instant,
    /// 新确认的块里最晚发出的那块的发送时间（按时间判丢包，补发的块也对）
    latest_acked_sent: Option<Instant>,
    t0: Instant,
    pub last_ack: Instant,
    pub retransmits: u64,
}

impl SendEngine {
    pub fn new(id: u64, size: u64, now: Instant) -> Self {
        let n = xfer::chunk_count(size);
        Self {
            id,
            n,
            size,
            acked: vec![0; (n as usize).div_ceil(64)],
            acked_count: 0,
            cum: 0,
            inflight: HashMap::new(),
            lost: BTreeSet::new(),
            next_new: 0,
            rate: START_RATE,
            tokens: (CHUNK * 4) as f64,
            last_tick: now,
            srtt: 0.0,
            rttvar: 0.0,
            min_cur: f64::MAX,
            min_prev: f64::MAX,
            min_since: now,
            epoch_start: now,
            epoch_sent: 0,
            epoch_lost: 0,
            epoch_limited: false,
            epoch_min_rtt: f64::MAX,
            epoch_acked: 0,
            loss_avg: 0.0,
            last_down: now,
            latest_acked_sent: None,
            t0: now,
            last_ack: now,
            retransmits: 0,
        }
    }

    fn is_acked(&self, s: u32) -> bool {
        self.acked[(s / 64) as usize] & (1 << (s % 64)) != 0
    }

    fn mark(&mut self, s: u32) -> bool {
        if s >= self.n || self.is_acked(s) {
            return false;
        }
        self.acked[(s / 64) as usize] |= 1 << (s % 64);
        self.acked_count += 1;
        self.epoch_acked += 1;
        true
    }

    pub fn done(&self) -> bool {
        self.acked_count == self.n
    }

    pub fn acked_bytes(&self) -> u64 {
        if self.done() {
            return self.size;
        }
        // 最后一块可能不满，没收齐前按整块算误差不到 1 KB
        (self.acked_count as u64 * CHUNK as u64).min(self.size)
    }

    fn min_rtt(&self) -> f64 {
        self.min_cur.min(self.min_prev)
    }

    fn rto(&self) -> Duration {
        let ms = if self.srtt == 0.0 { 1000.0 } else { (self.srtt + 4.0 * self.rttvar + 50.0).clamp(200.0, 3000.0) };
        Duration::from_secs_f64(ms / 1000.0)
    }

    pub fn ts(&self, now: Instant) -> u32 {
        // 0 留给「没有」
        (now.duration_since(self.t0).as_millis() as u32).max(1)
    }

    pub fn on_ack(&mut self, a: &Ack, now: Instant) {
        if a.id != self.id {
            return;
        }
        self.last_ack = now;
        if a.echo_ts != 0 {
            let rtt = (self.ts(now).wrapping_sub(a.echo_ts)) as f64;
            if rtt < 60_000.0 {
                if self.srtt == 0.0 {
                    self.srtt = rtt;
                    self.rttvar = rtt / 2.0;
                } else {
                    self.rttvar = 0.75 * self.rttvar + 0.25 * (self.srtt - rtt).abs();
                    self.srtt = 0.875 * self.srtt + 0.125 * rtt;
                }
                if now.duration_since(self.min_since) > Duration::from_secs(10) {
                    self.min_prev = self.min_cur;
                    self.min_cur = f64::MAX;
                    self.min_since = now;
                }
                self.min_cur = self.min_cur.min(rtt);
                self.epoch_min_rtt = self.epoch_min_rtt.min(rtt);
            }
        }
        // 连续收到的部分
        let cum = a.cum.min(self.n);
        for s in self.cum..cum {
            if self.mark(s) {
                if let Some(t) = self.inflight.remove(&s) {
                    self.latest_acked_sent = Some(self.latest_acked_sent.map_or(t, |l| l.max(t)));
                }
            }
        }
        // 位图里的
        let keys: Vec<u32> = self.inflight.keys().copied().filter(|s| a.has(*s)).collect();
        for s in keys {
            self.mark(s);
            let t = self.inflight.remove(&s).unwrap();
            self.latest_acked_sent = Some(self.latest_acked_sent.map_or(t, |l| l.max(t)));
        }
        while self.cum < self.n && self.is_acked(self.cum) {
            self.cum += 1;
        }
        self.detect_loss(now);
    }

    /// 比某个已确认的包更早发出、又过了一小会儿还没确认的，算丢了；超过重传超时的也算
    fn detect_loss(&mut self, now: Instant) {
        // 容忍的乱序：四分之一往返或往返时间的波动（抖动大的线路包会乱序到，别当成丢了）
        let slack = Duration::from_secs_f64(((self.srtt / 4.0).max(self.rttvar) + 5.0) / 1000.0);
        let rto = self.rto();
        let latest = self.latest_acked_sent;
        let lost: Vec<u32> = self
            .inflight
            .iter()
            .filter(|(_, t)| latest.is_some_and(|l| **t + slack < l) || now.duration_since(**t) > rto)
            .map(|(s, _)| *s)
            .collect();
        for s in lost {
            self.inflight.remove(&s);
            self.lost.insert(s);
            self.epoch_lost += 1;
        }
    }

    /// 每轮调一次：补令牌、按上一轮的往返时间 / 丢包调速度
    pub fn tick(&mut self, now: Instant, cap: f64) {
        self.detect_loss(now);
        let cap = cap.max(MIN_RATE);
        let dt = now.duration_since(self.last_tick).as_secs_f64();
        self.last_tick = now;
        let burst = (self.rate * 0.02).max((CHUNK * 8) as f64);
        self.tokens = (self.tokens + self.rate * dt).min(burst);
        let epoch = Duration::from_secs_f64((self.srtt.max(50.0)) / 1000.0);
        let elapsed = now.duration_since(self.epoch_start);
        if elapsed >= epoch && self.srtt > 0.0 && self.epoch_min_rtt < f64::MAX {
            let loss = self.epoch_lost as f64 / self.epoch_sent.max(1) as f64;
            // 这一轮最小的往返时间比空闲时多出来的 = 线路上排着的队（这一轮的包没有一个不排队的）
            let queue = self.epoch_min_rtt - self.min_rtt();
            let delivered = self.epoch_acked as f64 * CHUNK as f64 / elapsed.as_secs_f64();
            let since_down = now.duration_since(self.last_down);
            let spike = self.epoch_sent >= 20 && loss > self.loss_avg + LOSS_SPIKE;
            if self.epoch_sent >= 10 {
                self.loss_avg = self.loss_avg * 0.9 + loss * 0.1;
            }
            if queue > QUEUE_MS && since_down >= epoch {
                // 退到实际送达速度以下，把排着的队排空（语音不被堵）
                self.rate = (self.rate * 0.85).min(delivered * 0.9).max(MIN_RATE);
                self.last_down = now;
            } else if spike && since_down >= epoch {
                self.rate *= 0.85;
                self.last_down = now;
            } else if self.epoch_limited && queue < QUEUE_MS / 2.0 && since_down >= epoch * 2 {
                self.rate += (self.rate * 0.08).max(8.0 * 1024.0);
            }
            self.rate = self.rate.clamp(MIN_RATE, cap);
            self.epoch_start = now;
            self.epoch_sent = 0;
            self.epoch_lost = 0;
            self.epoch_acked = 0;
            self.epoch_min_rtt = f64::MAX;
            self.epoch_limited = false;
        }
        self.rate = self.rate.min(cap);
    }

    /// 下一块要发的（补发优先）；没令牌 / 窗口满了返回 None
    pub fn next(&mut self, now: Instant) -> Option<u32> {
        let _ = now;
        if self.tokens < CHUNK as f64 {
            self.epoch_limited = true;
            return None;
        }
        while let Some(s) = self.lost.pop_first() {
            if !self.is_acked(s) {
                self.retransmits += 1;
                return Some(s);
            }
        }
        // 在途的不超过约两个往返能发的量（最少 64 KB），也不超过接收方位图能记的范围
        let rtt = if self.srtt == 0.0 { 200.0 } else { self.srtt + 100.0 };
        let max_inflight = ((self.rate * rtt / 1000.0 * 2.0) as usize / CHUNK).max(64);
        if self.next_new < self.n && self.next_new < self.cum + WINDOW && self.inflight.len() < max_inflight {
            let s = self.next_new;
            self.next_new += 1;
            return Some(s);
        }
        None
    }

    pub fn on_sent(&mut self, s: u32, now: Instant) {
        self.inflight.insert(s, now);
        self.tokens -= CHUNK as f64;
        self.epoch_sent += 1;
    }
}

// ------------------------------------------------------------ 接收方

pub struct RecvEngine {
    pub id: u64,
    pub n: u32,
    got: Vec<u64>,
    pub count: u32,
    cum: u32,
    highest: u32,
    last_ts: u32,
    pending: u32,
    first_pending: Option<Instant>,
    gap: bool,
}

impl RecvEngine {
    pub fn new(id: u64, size: u64) -> Self {
        let n = xfer::chunk_count(size);
        Self { id, n, got: vec![0; (n as usize).div_ceil(64)], count: 0, cum: 0, highest: 0, last_ts: 0, pending: 0, first_pending: None, gap: false }
    }

    fn has(&self, s: u32) -> bool {
        self.got[(s / 64) as usize] & (1 << (s % 64)) != 0
    }

    /// 收到一块：新的返回 true（要写进文件）
    pub fn on_data(&mut self, seq: u32, ts: u32, now: Instant) -> bool {
        if seq >= self.n {
            return false;
        }
        self.last_ts = ts;
        self.pending += 1;
        self.first_pending.get_or_insert(now);
        if self.has(seq) {
            // 重复的（确认丢了对方在补发）：尽快再确认一次
            self.gap = true;
            return false;
        }
        if seq > self.cum && !self.has(seq.saturating_sub(1)) && seq != self.highest + 1 {
            self.gap = true;
        }
        self.got[(seq / 64) as usize] |= 1 << (seq % 64);
        self.count += 1;
        self.highest = self.highest.max(seq);
        if seq == self.cum {
            while self.cum < self.n && self.has(self.cum) {
                self.cum += 1;
            }
        } else {
            self.gap = true;
        }
        true
    }

    pub fn complete(&self) -> bool {
        self.count == self.n
    }

    /// 该回确认了：攒了 8 块、有空洞 / 重复、或者第一块没确认的已经等了 10 ms
    pub fn want_ack(&self, now: Instant) -> bool {
        self.pending > 0 && (self.pending >= 8 || self.gap || self.first_pending.is_some_and(|t| now.duration_since(t) >= Duration::from_millis(10)))
    }

    pub fn make_ack(&mut self) -> Ack {
        self.pending = 0;
        self.first_pending = None;
        self.gap = false;
        let mut bitmap = Vec::new();
        if self.highest > self.cum {
            let bits = (self.highest - self.cum).min(WINDOW);
            bitmap = vec![0u8; (bits as usize).div_ceil(8)];
            for i in 0..bits {
                let s = self.cum + 1 + i;
                if s < self.n && self.has(s) {
                    bitmap[(i / 8) as usize] |= 1 << (i % 8);
                }
            }
        }
        Ack { id: self.id, cum: self.cum, echo_ts: self.last_ts, got: self.count, bitmap }
    }
}

// ------------------------------------------------------------ 读写文件（按位置）

#[cfg(windows)]
fn read_at(f: &File, buf: &mut [u8], off: u64) -> std::io::Result<usize> {
    use std::os::windows::fs::FileExt;
    let mut done = 0;
    while done < buf.len() {
        let n = f.seek_read(&mut buf[done..], off + done as u64)?;
        if n == 0 {
            break;
        }
        done += n;
    }
    Ok(done)
}

#[cfg(windows)]
fn write_at(f: &File, buf: &[u8], off: u64) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    let mut done = 0;
    while done < buf.len() {
        let n = f.seek_write(&buf[done..], off + done as u64)?;
        if n == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::WriteZero, "write"));
        }
        done += n;
    }
    Ok(())
}

#[cfg(unix)]
fn read_at(f: &File, buf: &mut [u8], off: u64) -> std::io::Result<usize> {
    use std::os::unix::fs::FileExt;
    let mut done = 0;
    while done < buf.len() {
        let n = f.read_at(&mut buf[done..], off + done as u64)?;
        if n == 0 {
            break;
        }
        done += n;
    }
    Ok(done)
}

#[cfg(unix)]
fn write_at(f: &File, buf: &[u8], off: u64) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    f.write_all_at(buf, off)
}

/// 整个文件的 SHA-256（十六进制）；cancel 置上就停
pub fn hash_file(path: &Path, cancel: &AtomicBool) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut f = File::open(path).map_err(|e| tr!("打不开文件：{e}", "e" => e))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(tr("已取消").into());
        }
        let n = f.read(&mut buf).map_err(|e| tr!("读文件出错：{e}", "e" => e))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(voc_proto::p2p::hex(&h.finalize()))
}

/// .part 文件的位置：保存位置后面加 .part
pub fn part_path(target: &Path) -> PathBuf {
    let mut s = target.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

// ------------------------------------------------------------ 传输线程

/// 线程结束时的结果
pub enum Outcome {
    /// 成功（接收方：保存的位置）
    Ok(Option<PathBuf>),
    /// 界面让停的（取消 / 对方说完成了 / 断线），不用再告诉对方
    Stopped,
    /// 出错了：原因（要告诉对方取消）
    Err(String),
}

/// 发送：按控速把文件分块发出去，直到全部确认
pub fn run_send(mut wire: impl Wire, rx: mpsc::Receiver<Vec<u8>>, file: File, id: u64, size: u64, sh: Arc<Shared>) -> Outcome {
    let mut eng = SendEngine::new(id, size, Instant::now());
    let mut buf = vec![0u8; CHUNK];
    let mut last_rate_at = Instant::now();
    let mut last_done = 0u64;
    let mut log_at = Instant::now();
    loop {
        if sh.cancel.load(Ordering::Relaxed) {
            return Outcome::Stopped;
        }
        let now = Instant::now();
        while let Ok(p) = rx.try_recv() {
            if let Some(a) = xfer::read_ack(&p) {
                eng.on_ack(&a, now);
            }
        }
        sh.done.store(eng.acked_bytes(), Ordering::Relaxed);
        if now.duration_since(last_rate_at) >= Duration::from_millis(500) {
            let d = eng.acked_bytes();
            let r = (d - last_done) as f64 / now.duration_since(last_rate_at).as_secs_f64();
            let old = sh.rate.load(Ordering::Relaxed) as f64;
            sh.rate.store(if old == 0.0 { r } else { old * 0.5 + r * 0.5 } as u64, Ordering::Relaxed);
            last_done = d;
            last_rate_at = now;
        }
        if now.duration_since(log_at) >= Duration::from_secs(5) {
            log_at = now;
            crate::applog::log(format!(
                "文件：发送 #{id:x} {:.1}% 控速 {:.0} KB/s 往返 {:.0} ms（空闲 {:.0}）补发 {} 块",
                eng.acked_bytes() as f64 * 100.0 / size.max(1) as f64,
                eng.rate / 1024.0,
                eng.srtt,
                if eng.min_rtt() == f64::MAX { 0.0 } else { eng.min_rtt() },
                eng.retransmits
            ));
        }
        if eng.done() {
            crate::applog::log(format!("文件：发送 #{id:x} 全部送到（补发 {} 块）", eng.retransmits));
            return Outcome::Ok(None);
        }
        if !wire.direct() {
            sh.set_paused(true);
            if sh.paused_for().is_some_and(|d| d > PAUSE_MAX) {
                return Outcome::Err(tr("直连断了超过 1 分钟").into());
            }
            std::thread::sleep(Duration::from_millis(50));
            eng.last_ack = Instant::now();
            continue;
        }
        sh.set_paused(false);
        if now.duration_since(eng.last_ack) > PAUSE_MAX {
            return Outcome::Err(tr("对方 1 分钟没有回应").into());
        }
        eng.tick(now, wire.cap_bytes());
        while let Some(s) = eng.next(now) {
            let off = s as u64 * CHUNK as u64;
            let len = (size - off).min(CHUNK as u64) as usize;
            match read_at(&file, &mut buf[..len], off) {
                Ok(n) if n == len => {}
                Ok(_) => return Outcome::Err(tr("文件在发送过程中变短了").into()),
                Err(e) => return Outcome::Err(tr!("读文件出错：{e}", "e" => e)),
            }
            let p = xfer::data_packet(id, s, eng.ts(now), &buf[..len]);
            wire.send(&p);
            eng.on_sent(s, now);
        }
        // 等确认或下一批令牌（Windows 上一般 1～2 ms 醒一次；醒得晚时令牌按时间补，速度不受影响）
        if let Ok(p) = rx.recv_timeout(Duration::from_millis(2)) {
            if let Some(a) = xfer::read_ack(&p) {
                eng.on_ack(&a, Instant::now());
            }
        }
    }
}

/// 接收：写进 .part，收齐后核对校验值、改名
pub fn run_recv(mut wire: impl Wire, rx: mpsc::Receiver<Vec<u8>>, target: PathBuf, id: u64, size: u64, sha256: String, sh: Arc<Shared>) -> Outcome {
    let part = part_path(&target);
    let res = recv_inner(&mut wire, &rx, &part, &target, id, size, &sha256, &sh);
    if !matches!(res, Outcome::Ok(_)) {
        let _ = std::fs::remove_file(&part);
    }
    res
}

#[allow(clippy::too_many_arguments)]
fn recv_inner(wire: &mut impl Wire, rx: &mpsc::Receiver<Vec<u8>>, part: &Path, target: &Path, id: u64, size: u64, sha256: &str, sh: &Shared) -> Outcome {
    let file = match std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(part) {
        Ok(f) => f,
        Err(e) => return Outcome::Err(tr!("建不了文件：{e}", "e" => e)),
    };
    if let Err(e) = file.set_len(size) {
        return Outcome::Err(tr!("磁盘空间不够或写不了：{e}", "e" => e));
    }
    let mut eng = RecvEngine::new(id, size);
    let mut last_data = Instant::now();
    let mut last_rate_at = Instant::now();
    let mut last_done = 0u64;
    let done_bytes = |e: &RecvEngine| if e.complete() { size } else { (e.count as u64 * CHUNK as u64).min(size) };
    while !eng.complete() {
        if sh.cancel.load(Ordering::Relaxed) {
            return Outcome::Stopped;
        }
        let first = rx.recv_timeout(Duration::from_millis(5)).ok();
        let now = Instant::now();
        for p in first.into_iter().chain(std::iter::from_fn(|| rx.try_recv().ok())) {
            let Some((pid, seq, ts, data)) = xfer::read_data(&p) else { continue };
            if pid != id {
                continue;
            }
            last_data = now;
            let off = seq as u64 * CHUNK as u64;
            // 每块都是满的，只有最后一块可以短
            if seq >= eng.n || data.len() as u64 != (size - off).min(CHUNK as u64) {
                continue;
            }
            if eng.on_data(seq, ts, now) {
                if let Err(e) = write_at(&file, data, off) {
                    return Outcome::Err(tr!("写文件出错：{e}", "e" => e));
                }
            }
            if eng.want_ack(now) {
                wire.send(&xfer::ack_packet(&eng.make_ack()));
            }
        }
        if eng.want_ack(now) {
            wire.send(&xfer::ack_packet(&eng.make_ack()));
        }
        sh.done.store(done_bytes(&eng), Ordering::Relaxed);
        if now.duration_since(last_rate_at) >= Duration::from_millis(500) {
            let d = done_bytes(&eng);
            let r = (d - last_done) as f64 / now.duration_since(last_rate_at).as_secs_f64();
            let old = sh.rate.load(Ordering::Relaxed) as f64;
            sh.rate.store(if old == 0.0 { r } else { old * 0.5 + r * 0.5 } as u64, Ordering::Relaxed);
            last_done = d;
            last_rate_at = now;
        }
        sh.set_paused(!wire.direct());
        if now.duration_since(last_data) > PAUSE_MAX {
            return Outcome::Err(if wire.direct() { tr("对方 1 分钟没有发数据过来").into() } else { tr("直连断了超过 1 分钟").into() });
        }
    }
    // 收齐：最后的确认多发几遍（对方据此知道发完了；真丢了也没关系，对方会等我们核对完的结果）
    let fin = xfer::ack_packet(&eng.make_ack());
    for _ in 0..3 {
        wire.send(&fin);
    }
    sh.done.store(size, Ordering::Relaxed);
    sh.set(Stage::Verifying);
    if let Err(e) = file.sync_all() {
        return Outcome::Err(tr!("写文件出错：{e}", "e" => e));
    }
    drop(file);
    match hash_file(part, &sh.cancel) {
        Ok(h) if h.eq_ignore_ascii_case(sha256) => {}
        Ok(_) => return Outcome::Err(tr("收到的文件校验不对（传输出错），没有保存").into()),
        Err(e) => return if sh.cancel.load(Ordering::Relaxed) { Outcome::Stopped } else { Outcome::Err(e) },
    }
    if target.exists() {
        // 「另存为」时已经确认过要覆盖
        let _ = std::fs::remove_file(target);
    }
    match std::fs::rename(part, target) {
        Ok(()) => Outcome::Ok(Some(target.to_path_buf())),
        Err(e) => Outcome::Err(tr!("改名失败：{e}", "e" => e)),
    }
}

// ------------------------------------------------------------ 界面线程用的管理器

/// 一个传输（发出的或收到的）
pub struct Item {
    pub mine: bool,
    pub name: String,
    pub size: u64,
    pub sha256: String,
    /// 发送方：源文件；接收方：选好的保存位置
    pub path: Option<PathBuf>,
    pub shared: Arc<Shared>,
    hash_rx: Option<mpsc::Receiver<Result<String, String>>>,
    dialog_rx: Option<mpsc::Receiver<Option<PathBuf>>>,
    /// 传输线程结束时的结果
    done_rx: Option<mpsc::Receiver<Outcome>>,
    /// 发送方发完了、等对方核对的开始时间
    verify_since: Option<Instant>,
    /// 结束事件已经报过
    reported: bool,
}

/// 选文件对话框的结果：(对方, 对方名字, 路径)
type Pick = (u32, String, Option<PathBuf>);

pub struct Files {
    voice: Arc<crate::voice::VoiceState>,
    pub items: HashMap<(u32, u64), Item>,
    /// 要经服务器（端到端加密）发给对方的控制消息
    pub out: Vec<(u32, FileCtl)>,
    #[cfg_attr(not(windows), allow(dead_code))]
    pick_tx: mpsc::Sender<Pick>,
    pick_rx: mpsc::Receiver<Pick>,
    /// 选文件对话框开着
    pub picking: bool,
    ctx: Option<crate::Wake>,
    /// 上次保存到的文件夹（第 93-12 项：下次「另存为」默认打开这里；App 存进配置）
    pub save_dir: Option<PathBuf>,
}

/// 给界面的事件
pub enum Event {
    /// 选好了要发的文件（交给 App 检查条件后调 start_send）
    Picked { peer: u32, peer_name: String, path: PathBuf },
    /// 结束了：(key, 是不是我发的, 状态)；给测试日志 / 提醒用
    Finished { key: (u32, u64), mine: bool, stage: Stage },
}

impl Files {
    pub fn new(voice: Arc<crate::voice::VoiceState>) -> Self {
        let (pick_tx, pick_rx) = mpsc::channel();
        Self { voice, items: HashMap::new(), out: Vec::new(), pick_tx, pick_rx, picking: false, ctx: None, save_dir: None }
    }

    pub fn set_wake(&mut self, wake: crate::Wake) {
        self.ctx = Some(wake);
    }

    /// 我正在发的（一次只发一个，用户定）
    pub fn sending(&self) -> Option<&Item> {
        self.items.values().find(|i| i.mine && !i.shared.finished())
    }

    pub fn incoming_active(&self) -> usize {
        self.items.values().filter(|i| !i.mine && !i.shared.finished()).count()
    }

    /// 打开「选择要发送的文件」对话框（后台线程，不卡界面）
    /// 手机版由界面选文件 / 保存位置，再调 start_send / accept_to（第 100 项）
    #[cfg(windows)]
    pub fn pick(&mut self, peer: u32, peer_name: String) {
        if self.picking {
            return;
        }
        self.picking = true;
        let tx = self.pick_tx.clone();
        let ctx = self.ctx.clone();
        let _ = std::thread::Builder::new().name("file-pick".into()).spawn(move || {
            let p = rfd::FileDialog::new().set_title(tr!("选择要发给 {peer_name} 的文件（最大 500 MB）", "peer_name" => peer_name)).pick_file();
            let _ = tx.send((peer, peer_name, p));
            if let Some(c) = ctx {
                c();
            }
        });
    }

    /// 发一个文件：检查大小、开始算校验值。返回传输编号和界面要显示的信息；不能发时返回原因
    pub fn start_send(&mut self, peer: u32, path: PathBuf) -> Result<(u64, Arc<Shared>, String, u64), String> {
        if self.sending().is_some() {
            return Err(tr("上一个文件还没传完，一次只能发一个").into());
        }
        let meta = std::fs::metadata(&path).map_err(|e| tr!("打不开文件：{e}", "e" => e))?;
        if !meta.is_file() {
            return Err(tr("只能发文件，不能发文件夹").into());
        }
        let size = meta.len();
        if size == 0 {
            return Err(tr("文件是空的").into());
        }
        if size > xfer::MAX_FILE_BYTES {
            return Err(tr!("文件太大（{0}），最大 500 MB", "0" => fmt_size(size)));
        }
        let name = xfer::safe_name(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        let id = rand_id();
        let shared = Shared::new(Stage::Hashing);
        let (tx, rx) = mpsc::channel();
        let (p, sh, ctx) = (path.clone(), shared.clone(), self.ctx.clone());
        let _ = std::thread::Builder::new().name("file-hash".into()).spawn(move || {
            let _ = tx.send(hash_file(&p, &sh.cancel));
            if let Some(c) = ctx {
                c();
            }
        });
        self.items.insert(
            (peer, id),
            Item { mine: true, name: name.clone(), size, sha256: String::new(), path: Some(path), shared: shared.clone(), hash_rx: Some(rx), dialog_rx: None, done_rx: None, verify_since: None, reported: false },
        );
        Ok((id, shared, name, size))
    }

    /// 收到对方的请求：Ok = 要显示的卡片；Err = 自动回绝了（原因写给自己看）
    pub fn on_offer(&mut self, peer: u32, id: u64, name: &str, size: u64, sha256: &str) -> Result<(Arc<Shared>, String), String> {
        if size == 0 || size > xfer::MAX_FILE_BYTES || sha256.len() != 64 || self.items.contains_key(&(peer, id)) {
            self.out.push((peer, FileCtl::Reject { id, why: "invalid".into() }));
            return Err(tr("对方发来的文件请求不对（大小超过 500 MB 或格式不对），已自动拒绝").into());
        }
        if self.incoming_active() >= MAX_INCOMING {
            self.out.push((peer, FileCtl::Reject { id, why: "busy".into() }));
            return Err(tr!("同时最多收 {MAX_INCOMING} 个文件，这个已自动拒绝", "MAX_INCOMING" => MAX_INCOMING));
        }
        let name = xfer::safe_name(name);
        let shared = Shared::new(Stage::Incoming(Instant::now() + OFFER_TTL));
        self.items.insert(
            (peer, id),
            Item { mine: false, name: name.clone(), size, sha256: sha256.to_ascii_lowercase(), path: None, shared: shared.clone(), hash_rx: None, dialog_rx: None, done_rx: None, verify_since: None, reported: false },
        );
        Ok((shared, name))
    }

    /// 点了「接收…」：弹「另存为」对话框（后台线程）
    /// 手机版由界面选文件 / 保存位置，再调 start_send / accept_to（第 100 项）
    #[cfg(windows)]
    pub fn accept(&mut self, key: (u32, u64), peer_name: &str) {
        let Some(it) = self.items.get_mut(&key) else { return };
        let Stage::Incoming(deadline) = it.shared.stage() else { return };
        it.shared.set(Stage::Choosing(deadline));
        let (tx, rx) = mpsc::channel();
        it.dialog_rx = Some(rx);
        let (name, title, ctx) = (it.name.clone(), tr!("保存 {peer_name} 发来的文件（{0}）", "peer_name" => peer_name, "0" => fmt_size(it.size)), self.ctx.clone());
        let dir = self.save_dir.clone().filter(|d| d.is_dir());
        let _ = std::thread::Builder::new().name("file-save".into()).spawn(move || {
            let mut d = rfd::FileDialog::new().set_title(title).set_file_name(name);
            if let Some(dir) = dir {
                d = d.set_directory(dir);
            }
            let p = d.save_file();
            let _ = tx.send(p);
            if let Some(c) = ctx {
                c();
            }
        });
    }

    /// 选好保存位置（测试里直接给）：开接收线程，告诉对方可以发了
    pub fn accept_to(&mut self, key: (u32, u64), target: PathBuf) {
        if let Some(d) = target.parent().filter(|d| !d.as_os_str().is_empty()) {
            self.save_dir = Some(d.to_path_buf());
        }
        let Some(it) = self.items.get_mut(&key) else { return };
        if it.shared.finished() {
            return;
        }
        it.path = Some(target.clone());
        let (route, rx) = Route::register(key.0, key.1);
        let (done_tx, done_rx) = mpsc::channel();
        it.done_rx = Some(done_rx);
        let wire = LinkWire::new(self.voice.clone(), key.0);
        let (id, size, sha, sh, ctx) = (key.1, it.size, it.sha256.clone(), it.shared.clone(), self.ctx.clone());
        it.shared.set(Stage::Running);
        let _ = std::thread::Builder::new().name("file-recv".into()).spawn(move || {
            let _route = route;
            let r = run_recv(wire, rx, target, id, size, sha, sh);
            let _ = done_tx.send(r);
            if let Some(c) = ctx {
                c();
            }
        });
        self.out.push((key.0, FileCtl::Accept { id: key.1 }));
    }

    pub fn reject(&mut self, key: (u32, u64)) {
        if let Some(it) = self.items.get(&key) {
            if it.shared.set(Stage::Failed(tr("你拒绝了").into())) {
                self.out.push((key.0, FileCtl::Reject { id: key.1, why: "declined".into() }));
            }
        }
    }

    /// 我点了取消
    pub fn cancel(&mut self, key: (u32, u64)) {
        if let Some(it) = self.items.get(&key) {
            it.shared.cancel.store(true, Ordering::Relaxed);
            if it.shared.set(Stage::Failed(tr("你取消了").into())) {
                self.out.push((key.0, FileCtl::Cancel { id: key.1, why: String::new() }));
            }
        }
    }

    /// 对方发来的回复 / 取消 / 结果
    pub fn on_ctl(&mut self, peer: u32, c: FileCtl) {
        let key = (peer, c.id());
        let Some(it) = self.items.get_mut(&key) else { return };
        match c {
            FileCtl::Offer { .. } => {}
            FileCtl::Accept { id } if it.mine && matches!(it.shared.stage(), Stage::Offered(_)) => {
                let Some(path) = it.path.clone() else { return };
                let file = match File::open(&path) {
                    Ok(f) => f,
                    Err(e) => {
                        it.shared.set(Stage::Failed(tr!("打不开文件：{e}", "e" => e)));
                        self.out.push((peer, FileCtl::Cancel { id, why: tr("发送方打不开文件").into() }));
                        return;
                    }
                };
                let (route, rx) = Route::register(peer, id);
                let (done_tx, done_rx) = mpsc::channel();
                it.done_rx = Some(done_rx);
                let wire = LinkWire::new(self.voice.clone(), peer);
                let (size, sh, ctx) = (it.size, it.shared.clone(), self.ctx.clone());
                it.shared.set(Stage::Running);
                crate::applog::log(format!("文件：#{peer} 接收了 #{id:x}（{}），开始直连发送", fmt_size(size)));
                let _ = std::thread::Builder::new().name("file-send".into()).spawn(move || {
                    let _route = route;
                    let r = run_send(wire, rx, file, id, size, sh);
                    let _ = done_tx.send(r);
                    if let Some(c) = ctx {
                        c();
                    }
                });
            }
            FileCtl::Accept { .. } => {}
            FileCtl::Reject { why, .. } if it.mine => {
                let t = match why.as_str() {
                    "declined" => tr("对方拒绝了").to_string(),
                    "timeout" => tr("对方 2 分钟没有接收，已过期").to_string(),
                    "busy" => tr!("对方正在收别的文件（同时最多 {MAX_INCOMING} 个），没有接收", "MAX_INCOMING" => MAX_INCOMING),
                    _ => tr("对方没有接收").to_string(),
                };
                it.shared.set(Stage::Failed(t));
            }
            FileCtl::Reject { .. } => {}
            FileCtl::Cancel { why, .. } => {
                it.shared.cancel.store(true, Ordering::Relaxed);
                let why: String = why.chars().filter(|c| !c.is_control()).take(80).collect();
                let t = match (why.as_str(), it.mine) {
                    ("timeout", _) => tr("对方等了 2 分钟没收到回应，已取消").to_string(),
                    ("", _) => tr("对方取消了").to_string(),
                    (w, _) => tr!("对方那边出错，已取消：{w}", "w" => w),
                };
                it.shared.set(Stage::Failed(t));
            }
            FileCtl::Done { ok, .. } if it.mine => {
                // 对方核对完了：发送线程可以停了（最后的确认丢了也不再补发）
                it.shared.cancel.store(true, Ordering::Relaxed);
                it.shared.done.store(it.size, Ordering::Relaxed);
                it.shared.set(if ok { Stage::Done(None) } else { Stage::Failed(tr("对方收到的文件校验不对（传输出错），没有保存").into()) });
            }
            FileCtl::Done { .. } => {}
        }
    }

    /// 每帧调：收后台结果、处理超时；online = 现在在线的人
    pub fn tick(&mut self, online: &[u32]) -> Vec<Event> {
        let mut ev = Vec::new();
        while let Ok((peer, peer_name, p)) = self.pick_rx.try_recv() {
            self.picking = false;
            if let Some(path) = p {
                ev.push(Event::Picked { peer, peer_name, path });
            }
        }
        let now = Instant::now();
        for (key, it) in self.items.iter_mut() {
            let (peer, id) = *key;
            if let Some(rx) = &it.hash_rx {
                if let Ok(r) = rx.try_recv() {
                    it.hash_rx = None;
                    match r {
                        Ok(h) => {
                            it.sha256 = h.clone();
                            if it.shared.set(Stage::Offered(now + OFFER_TTL)) {
                                self.out.push((peer, FileCtl::Offer { id, name: it.name.clone(), size: it.size, sha256: h }));
                            }
                        }
                        Err(e) => {
                            it.shared.set(Stage::Failed(e));
                        }
                    }
                }
            }
            if let Some(rx) = &it.dialog_rx {
                if let Ok(r) = rx.try_recv() {
                    it.dialog_rx = None;
                    if let (Some(path), Stage::Choosing(_)) = (r, it.shared.stage()) {
                        // 不在 items 的借用里开线程：先记下，循环外再开
                        it.path = Some(path);
                    } else if let Stage::Choosing(d) = it.shared.stage() {
                        // 关掉了对话框没选：回到等接收，至少再给 30 秒
                        it.shared.set(Stage::Incoming(d.max(now + Duration::from_secs(30))));
                    }
                }
            }
            if let Some(rx) = &it.done_rx {
                if let Ok(r) = rx.try_recv() {
                    it.done_rx = None;
                    match r {
                        Outcome::Ok(path) if it.mine => {
                            // 全部送到：等对方核对的结果
                            it.shared.set(Stage::Verifying);
                            it.verify_since = Some(now);
                            let _ = path;
                        }
                        Outcome::Ok(path) => {
                            it.shared.set(Stage::Done(path));
                            self.out.push((peer, FileCtl::Done { id, ok: true }));
                        }
                        Outcome::Stopped => {}
                        Outcome::Err(e) => {
                            let bad_hash = e == tr("收到的文件校验不对（传输出错），没有保存");
                            if it.shared.set(Stage::Failed(e.clone())) {
                                self.out.push((peer, if bad_hash && !it.mine { FileCtl::Done { id, ok: false } } else { FileCtl::Cancel { id, why: e } }));
                            }
                        }
                    }
                }
            }
            match it.shared.stage() {
                Stage::Offered(d) if now > d => {
                    it.shared.set(Stage::Failed(tr("对方 2 分钟没有接收，已过期").into()));
                    self.out.push((peer, FileCtl::Cancel { id, why: "timeout".into() }));
                }
                Stage::Incoming(d) if now > d => {
                    it.shared.set(Stage::Failed(tr("2 分钟没有接收，已过期").into()));
                    self.out.push((peer, FileCtl::Reject { id, why: "timeout".into() }));
                }
                Stage::Verifying if it.mine && it.verify_since.is_some_and(|t| now.duration_since(t) > VERIFY_WAIT) => {
                    it.shared.set(Stage::Failed(tr("发完了，但对方一直没有回报核对结果").into()));
                }
                _ => {}
            }
            if !it.shared.finished() && !online.contains(&peer) {
                it.shared.cancel.store(true, Ordering::Relaxed);
                it.shared.set(Stage::Failed(tr("对方下线了").into()));
            }
            if !it.reported && it.shared.finished() {
                it.reported = true;
                ev.push(Event::Finished { key: *key, mine: it.mine, stage: it.shared.stage() });
            }
        }
        // 对话框选好位置的：开接收
        let chosen: Vec<((u32, u64), PathBuf)> = self
            .items
            .iter()
            .filter(|(_, i)| !i.mine && i.done_rx.is_none() && matches!(i.shared.stage(), Stage::Choosing(_)) && i.dialog_rx.is_none())
            .filter_map(|(k, i)| i.path.clone().map(|p| (*k, p)))
            .collect();
        for (k, p) in chosen {
            self.accept_to(k, p);
        }
        // 结束很久的不再留在表里（卡片自己拿着状态）
        self.items.retain(|_, i| !(i.shared.finished() && i.done_rx.is_none() && i.hash_rx.is_none() && i.dialog_rx.is_none()));
        ev
    }

    /// 有在进行的传输（界面要一直刷新进度）
    pub fn active(&self) -> bool {
        self.items.values().any(|i| !i.shared.finished())
    }

    /// 断线 / 退出：全部停掉（.part 由接收线程删）
    pub fn abort_all(&mut self, why: &str) {
        for it in self.items.values() {
            it.shared.cancel.store(true, Ordering::Relaxed);
            it.shared.set(Stage::Failed(why.to_string()));
        }
        self.items.clear();
        self.out.clear();
    }
}

fn rand_id() -> u64 {
    u64::from_le_bytes(voc_proto::auth::random_bytes::<8>()) | 1
}

pub fn fmt_size(n: u64) -> String {
    let n = n as f64;
    if n >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.2} GB", n / 1024.0 / 1024.0 / 1024.0)
    } else if n >= 1024.0 * 1024.0 {
        format!("{:.1} MB", n / 1024.0 / 1024.0)
    } else if n >= 1024.0 {
        format!("{:.0} KB", n / 1024.0)
    } else {
        tr!("{n} 字节", "n" => n)
    }
}

pub fn fmt_secs(s: u64) -> String {
    if s >= 3600 {
        tr!("{0} 小时 {1} 分", "0" => s / 3600, "1" => s % 3600 / 60)
    } else if s >= 60 {
        tr!("{0} 分 {1} 秒", "0" => s / 60, "1" => s % 60)
    } else {
        tr!("{s} 秒", "s" => s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// 模拟线路：单向延迟、丢包、带宽（排队）
    struct SimNet {
        q: VecDeque<(Instant, Vec<u8>)>,
        delay: Duration,
        loss: f64,
        bw: f64,
        busy_until: Instant,
        rng: u64,
        sent: u64,
        dropped: u64,
        max_queue: Duration,
    }

    impl SimNet {
        fn new(delay_ms: u64, loss: f64, bw: f64) -> Self {
            Self { q: VecDeque::new(), delay: Duration::from_millis(delay_ms), loss, bw, busy_until: Instant::now(), rng: 0x9E37_79B9_7F4A_7C15, sent: 0, dropped: 0, max_queue: Duration::ZERO }
        }
        fn rand(&mut self) -> f64 {
            self.rng ^= self.rng << 13;
            self.rng ^= self.rng >> 7;
            self.rng ^= self.rng << 17;
            (self.rng >> 11) as f64 / (1u64 << 53) as f64
        }
        fn push(&mut self, now: Instant, p: Vec<u8>) {
            self.sent += 1;
            if self.rand() < self.loss {
                self.dropped += 1;
                return;
            }
            // 瓶颈带宽：排队；队列超过 300 ms 的直接丢（路由器缓冲满）
            let start = self.busy_until.max(now);
            let queued = start.duration_since(now);
            self.max_queue = self.max_queue.max(queued);
            if queued > Duration::from_millis(300) {
                self.dropped += 1;
                return;
            }
            self.busy_until = start + Duration::from_secs_f64(p.len() as f64 / self.bw);
            self.q.push_back((self.busy_until + self.delay, p));
        }
        fn pop(&mut self, now: Instant) -> Option<Vec<u8>> {
            if self.q.front().is_some_and(|(t, _)| *t <= now) {
                return self.q.pop_front().map(|(_, p)| p);
            }
            None
        }
    }

    /// 在模拟时间里跑完一次传输：返回（用时秒、发出的包数、最大排队 ms、收到的数据对不对）
    fn simulate(size: u64, delay_ms: u64, loss: f64, bw: f64, cap: f64) -> (f64, u64, u128, bool) {
        let data: Vec<u8> = (0..size).map(|i| (i * 31 % 251) as u8).collect();
        let t0 = Instant::now();
        let mut now = t0;
        let mut tx = SendEngine::new(1, size, now);
        let mut rx = RecvEngine::new(1, size);
        let mut out = vec![0u8; size as usize];
        let mut fwd = SimNet::new(delay_ms, loss, bw);
        let mut back = SimNet::new(delay_ms, loss, 10e6);
        let step = Duration::from_millis(1);
        while !tx.done() {
            now += step;
            assert!(now.duration_since(t0) < Duration::from_secs(600), "too slow: {} / {}", tx.acked_count, tx.n);
            while let Some(p) = back.pop(now) {
                tx.on_ack(&xfer::read_ack(&p).unwrap(), now);
            }
            tx.tick(now, cap);
            while let Some(s) = tx.next(now) {
                let off = s as usize * CHUNK;
                let end = (off + CHUNK).min(size as usize);
                fwd.push(now, xfer::data_packet(1, s, tx.ts(now), &data[off..end]));
                tx.on_sent(s, now);
            }
            while let Some(p) = fwd.pop(now) {
                let (_, seq, ts, d) = xfer::read_data(&p).unwrap();
                if rx.on_data(seq, ts, now) {
                    let off = seq as usize * CHUNK;
                    out[off..off + d.len()].copy_from_slice(d);
                }
                if rx.want_ack(now) {
                    back.push(now, xfer::ack_packet(&rx.make_ack()));
                }
            }
            if rx.want_ack(now) {
                back.push(now, xfer::ack_packet(&rx.make_ack()));
            }
        }
        (now.duration_since(t0).as_secs_f64(), fwd.sent, fwd.max_queue.as_millis(), out == data)
    }

    #[test]
    fn transfer_clean_link() {
        // 2 MB、单向 20 ms、不丢包、瓶颈 2 MB/s、预算 4 MB/s
        let (secs, sent, q, ok) = simulate(2 << 20, 20, 0.0, 2e6, 4e6);
        println!("clean: {secs:.1} s, {sent} pkts, max queue {q} ms");
        assert!(ok);
        assert!(secs < 6.0, "{secs}");
    }

    #[test]
    fn transfer_lossy_link() {
        // 1 MB、单向 60 ms、两个方向都丢 10%
        let (secs, sent, q, ok) = simulate(1 << 20, 60, 0.10, 2e6, 4e6);
        let n = xfer::chunk_count(1 << 20) as u64;
        println!("lossy 10%: {secs:.1} s, {sent} pkts for {n} chunks, max queue {q} ms");
        assert!(ok);
        assert!(sent < n * 2, "too many retransmits");
    }

    #[test]
    fn transfer_heavy_loss() {
        // 512 KB、丢 30%（也要能传完，只是慢）
        let (secs, _, _, ok) = simulate(512 << 10, 125, 0.30, 2e6, 4e6);
        println!("lossy 30%: {secs:.1} s");
        assert!(ok);
    }

    #[test]
    fn rate_backs_off_before_queue_hurts_voice() {
        // 瓶颈只有 500 KB/s，但预算给了 4 MB/s：控速要按往返时间退下来，排队不能一直涨到 300 ms
        let (secs, _, q, ok) = simulate(4 << 20, 20, 0.0, 500e3, 4e6);
        println!("bottleneck: {secs:.1} s, max queue {q} ms");
        assert!(ok);
        assert!(secs < 4.0 * 1.05 * 1024.0 * 1024.0 / 500e3 + 3.0, "{secs}");
        assert!(q < 300, "{q}");
    }

    #[test]
    fn respects_budget_cap() {
        // 线路很快（10 MB/s），预算只有 500 KB/s：不超预算
        let (secs, _, _, ok) = simulate(2 << 20, 10, 0.0, 10e6, 500e3);
        println!("cap: {secs:.1} s");
        assert!(ok);
        assert!(secs > 2.0 * 1024.0 * 1024.0 / 500e3 * 0.95, "{secs}");
    }

    #[test]
    fn last_chunk_short_and_receiver_ack_bitmap() {
        let size = CHUNK as u64 * 3 + 10;
        let now = Instant::now();
        let mut r = RecvEngine::new(9, size);
        assert_eq!(r.n, 4);
        assert!(r.on_data(0, 5, now));
        assert!(r.on_data(2, 6, now));
        assert!(!r.on_data(2, 7, now), "duplicate");
        assert!(!r.on_data(4, 7, now), "out of range");
        let a = r.make_ack();
        assert_eq!((a.cum, a.echo_ts, a.got), (1, 7, 2));
        assert!(a.has(0) && !a.has(1) && a.has(2) && !a.has(3));
        assert!(r.on_data(1, 8, now) && r.on_data(3, 9, now));
        assert!(r.complete());
        assert_eq!(r.make_ack().cum, 4);
    }

    #[test]
    fn hash_and_part_path() {
        let dir = std::env::temp_dir().join(format!("voc-xfer-{}", rand_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.bin");
        std::fs::write(&f, b"abc").unwrap();
        assert_eq!(hash_file(&f, &AtomicBool::new(false)).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(hash_file(&f, &AtomicBool::new(true)).is_err());
        assert_eq!(part_path(&f), dir.join("a.bin.part"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 线程版：发送和接收两个线程经内存线路传一个真文件，校验、改名、.part 清掉
    #[test]
    fn threads_send_and_receive_file() {
        struct Mem {
            tx: mpsc::Sender<Vec<u8>>,
            loss: u32,
            n: u32,
        }
        impl Wire for Mem {
            fn send(&mut self, d: &[u8]) -> bool {
                self.n += 1;
                if self.loss > 0 && self.n % self.loss == 0 {
                    return true; // 丢
                }
                let _ = self.tx.send(d.to_vec());
                true
            }
            fn direct(&self) -> bool {
                true
            }
            fn cap_bytes(&self) -> f64 {
                20e6
            }
        }
        let dir = std::env::temp_dir().join(format!("voc-xfer-{}", rand_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.bin");
        let data: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 253) as u8).collect();
        std::fs::write(&src, &data).unwrap();
        let sha = hash_file(&src, &AtomicBool::new(false)).unwrap();
        let (to_recv, recv_rx) = mpsc::channel();
        let (to_send, send_rx) = mpsc::channel();
        let (sa, sb) = (Shared::new(Stage::Running), Shared::new(Stage::Running));
        let size = data.len() as u64;
        let target = dir.join("out.bin");
        let t = target.clone();
        let sb2 = sb.clone();
        let sha2 = sha.clone();
        let r = std::thread::spawn(move || run_recv(Mem { tx: to_send, loss: 13, n: 0 }, recv_rx, t, 5, size, sha2, sb2));
        let s = run_send(Mem { tx: to_recv, loss: 7, n: 0 }, send_rx, File::open(&src).unwrap(), 5, size, sa.clone());
        assert!(matches!(s, Outcome::Ok(None)));
        match r.join().unwrap() {
            Outcome::Ok(Some(p)) => assert_eq!(p, target),
            _ => panic!("receive failed"),
        }
        assert_eq!(std::fs::read(&target).unwrap(), data);
        assert!(!part_path(&target).exists());
        assert_eq!(sb.done.load(Ordering::Relaxed), size);

        // 校验值不对：不保存，.part 删掉
        let (to_recv, recv_rx) = mpsc::channel();
        let (to_send, send_rx) = mpsc::channel();
        let target2 = dir.join("bad.bin");
        let t2 = target2.clone();
        let r = std::thread::spawn(move || run_recv(Mem { tx: to_send, loss: 0, n: 0 }, recv_rx, t2, 6, size, "00".repeat(32), Shared::new(Stage::Running)));
        let _ = run_send(Mem { tx: to_recv, loss: 0, n: 0 }, send_rx, File::open(&src).unwrap(), 6, size, Shared::new(Stage::Running));
        match r.join().unwrap() {
            Outcome::Err(e) => assert!(e.contains("校验不对"), "{e}"),
            _ => panic!("bad hash accepted"),
        }
        assert!(!target2.exists() && !part_path(&target2).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
