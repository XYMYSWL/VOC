//! 手机版的屏幕共享 / 摄像头发送端（第 100 项）：手机系统自己采集、用硬件编码（Android MediaCodec / iOS VideoToolbox），
//! 编好的一帧交给 [`ExtSharer::push`]；这里和电脑版的 encode_loop 一样端到端加密、切片、加冗余校验包，
//! 能直连的观看者直发、其余经服务器中转（Link::send_video，观看者要补发时也从这里记下的分片里补）。
//! 码率按观看者回报的丢包 / 拥堵慢慢调，手机端每秒读一次 [`ExtSharer::target_bps`] 设给编码器。

use super::Codec;
use crate::voice::VoiceState;
use std::sync::Arc;
use std::time::{Duration, Instant};
use voc_proto::udp;

pub struct ExtSharer {
    state: Arc<VoiceState>,
    /// 设定码率（bps）和现在按网络缩放的比例
    bps: u32,
    scale: f32,
    frame_no: u32,
    fec: f32,
    buf: Vec<u8>,
    watchers_ver: u32,
    key_req: bool,
    keys_this_sec: u32,
    sec_start: Instant,
}

impl ExtSharer {
    pub fn new(state: Arc<VoiceState>, bps: u32) -> Self {
        Self { state, bps: bps.max(200_000), scale: 1.0, frame_no: 0, fec: 0.0, buf: Vec::new(), watchers_ver: u32::MAX, key_req: true, keys_this_sec: 0, sec_start: Instant::now() }
    }

    /// 有人要关键帧（丢了包恢复不了 / 新来的观看者）
    pub fn request_keyframe(&mut self) {
        self.key_req = true;
        self.keys_this_sec += 1;
    }

    /// 手机端每帧前问一次：要不要编关键帧（观看者有变化时也要）
    pub fn take_key_request(&mut self) -> bool {
        if let Some(link) = self.state.current_link() {
            let v = link.watchers_version();
            if v != self.watchers_ver {
                self.watchers_ver = v;
                if link.has_watchers() {
                    self.key_req = true;
                }
            }
        }
        std::mem::take(&mut self.key_req)
    }

    /// 编码器该用的码率
    pub fn target_bps(&self) -> u32 {
        (self.bps as f32 * self.scale) as u32
    }

    /// 有人在看（没人看时手机端可以少编一点）
    pub fn has_watchers(&self) -> bool {
        self.state.current_link().is_some_and(|l| l.has_watchers())
    }

    /// 发一帧编好的画面（H.264 是带起始码的 Annex B；关键帧要带上 SPS / PPS）
    pub fn push(&mut self, codec: Codec, data: &[u8], key: bool, width: u32, height: u32) {
        let Some(link) = self.state.current_link() else { return };
        if self.sec_start.elapsed() >= Duration::from_secs(1) {
            self.tick(&link);
        }
        if !link.has_watchers() {
            return;
        }
        let Some(e2e) = self.state.e2e.lock().unwrap().clone() else { return };
        // 帧负载：H.264 原样；HEVC / AV1 前加 宽(u16) | 高(u16)（和电脑版 with_dims 一样）
        let payload = if codec == Codec::H264 {
            data.to_vec()
        } else {
            let mut p = Vec::with_capacity(data.len() + 4);
            p.extend_from_slice(&(width as u16).to_le_bytes());
            p.extend_from_slice(&(height as u16).to_le_bytes());
            p.extend_from_slice(data);
            p
        };
        let sealed = e2e.lock().unwrap().encrypt_video(&payload);
        if sealed.len() > udp::MAX_FRAGS as usize * udp::VIDEO_FRAG {
            crate::applog::log(format!("手机共享：一帧 {} 字节超过上限，丢弃", sealed.len()));
            self.key_req = true;
            return;
        }
        let flags = udp::video_flags(key, codec.id());
        let mut frags = udp::video_fragments(self.frame_no, flags, &sealed);
        let r = if key { udp::key_fec_ratio(self.fec) } else { self.fec };
        if r > 0.0 {
            frags.extend(udp::rs_parities(self.frame_no, flags, &sealed, r));
        }
        self.frame_no = self.frame_no.wrapping_add(1);
        link.send_video(&frags, &mut self.buf, false);
    }

    /// 每秒：按观看者回报调冗余和码率
    fn tick(&mut self, link: &crate::voice::Link) {
        let (sent, nacked) = link.take_video_loss();
        let lossy = sent >= 50 && nacked as f32 / sent as f32 >= 0.05;
        let pressure = lossy || link.congested() || link.take_pace_drops() > 0 || self.keys_this_sec >= 2;
        self.scale = if pressure { (self.scale * 0.8).max(0.3) } else { (self.scale * 1.05).min(1.0) };
        self.keys_this_sec = 0;
        self.fec = link.layer_fec_plan(false).max();
        link.set_video_bps(self.target_bps());
        self.sec_start = Instant::now();
    }
}
