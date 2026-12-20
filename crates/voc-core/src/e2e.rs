//! 客户端端到端加密管理：身份验证、成对密钥、语音发送者密钥轮换、聊天加解密。
//! 协议细节见 `voc_proto::e2e`。
//!
//! 共享方式：`Arc<Mutex<E2e>>`。界面线程处理信令并取走待发消息（[`E2e::take_outgoing`]），
//! 编码线程加密语音帧，接收线程解密语音帧。

use voc_i18n::tr;
use std::collections::HashMap;
use voc_proto::e2e::{self, b64, unb64, Identity, ReceiverKeyring, SenderKey};
use voc_proto::p2p::{self, LocalKem, PairKeys};
use voc_proto::{ClientMsg, E2eEntry};

/// 每个人最多记住几个信任过的身份（第 103 项：电脑、手机、换过的电脑……）
pub const MAX_PINS: usize = 8;

/// 记住的指纹里有没有这个
fn pinned(list: &str, fp: &str) -> bool {
    list.split(',').any(|x| x == fp)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trust {
    /// 第一次见到，已自动记住
    New,
    /// 与记住的身份一致
    Known,
    /// 身份不是以前信任过的任何一个：可能换了设备（比如用手机登录），也可能有人（包括服务器）在冒充。暂停加密通信。
    Changed,
}

pub struct Member {
    pub name: String,
    pub idk: Vec<u8>,
    ek: Vec<u8>,
    pub trust: Trust,
    pub safety: String,
    /// 对方公告的能力（BLOB_HELLO）
    pub features: Vec<String>,
}

pub struct E2e {
    pub my_id: u32,
    my_name: String,
    identity: Identity,
    kem: LocalKem,
    pub members: HashMap<u32, Member>,
    pairs: HashMap<u32, PairKeys>,
    /// 对方 PeerKey 先于身份公告到达时暂存
    pending_ct: HashMap<u32, (Vec<u8>, Vec<u8>)>,
    sender: SenderKey,
    sent_epoch: HashMap<u32, u16>,
    channel_others: Vec<u32>,
    keyring: ReceiverKeyring,
    /// 昵称 / 授权码标记 → 信任过的身份指纹，逗号分隔，最新的在前（第 103 项：同一个人的电脑、手机各一个，最多 MAX_PINS 个；
    /// 旧版只存一个指纹，照样能读）
    pub pins: HashMap<String, String>,
    pub pins_dirty: bool,
    out: Vec<ClientMsg>,
    /// 已经发过能力公告的人
    hello_sent: std::collections::HashSet<u32>,
    /// 下一条聊天的编号
    next_msg: u64,
    /// 我的个人资料（端到端发给成员）、成员发来的
    my_profile: e2e::Profile,
    pub profiles: HashMap<u32, e2e::Profile>,
    /// 有人的资料（真名）变了：界面重新套一次名字（第 60-6 项）
    pub profiles_dirty: bool,
    /// 我的头像（JPEG / PNG 原始字节）和已经把哪一版发给了谁（第 98-75 项）
    my_avatar: Option<Vec<u8>>,
    avatar_sent: HashMap<u32, String>,
    /// 成员的头像：id → (指纹, 图片字节)；界面按指纹判断要不要重新解码
    pub avatars: HashMap<u32, (String, Vec<u8>)>,
    /// 共享缩略图（第 98-59 项）：id → (图片字节, 收到的时刻)
    pub thumbs: HashMap<u32, (Vec<u8>, std::time::Instant)>,
    /// 我的真名（隐藏昵称时只经端到端发）
    real_name: Option<String>,
    /// 各人的授权码标记（服务器给的），身份核对按它记（第 60-6 项）
    pub tags: HashMap<u32, String>,
}

/// 我的外观资料（第 98-75～79 项）：设置里存着，登录后交给 [`E2e::set_look`]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub avatar: Option<Vec<u8>>,
    pub status: u8,
    pub status_text: Option<String>,
    pub color: Option<u8>,
    pub title: Option<String>,
}

pub struct ChatIn {
    pub from: u32,
    pub text: String,
    /// 私聊
    pub dm: bool,
    /// 消息编号（对方是旧版本时没有，不能回应）
    pub id: Option<u64>,
    /// 回复的是哪条（第 93-11 项）
    pub reply: Option<e2e::ReplyRef>,
    /// 投票 / 小命令结果（第 98-55 / 56 项）
    pub special: Option<e2e::Special>,
}

/// 解开的端到端信封
pub enum BlobIn {
    Chat(ChatIn),
    /// 别人发来的图片密钥和信息（图片本身随后分块到）
    Image { from: u32, meta: voc_proto::file::ImageMeta, dm: bool },
    /// 表情回应：by 对 (r.from, r.id) 这条消息加上 / 取消 r.emoji
    React { by: u32, r: e2e::React },
    /// 文件传输的请求 / 回复（第 92 项）
    File { from: u32, ctl: voc_proto::xfer::FileCtl },
    /// 撤回 / 已读（第 93 项）
    Msg { from: u32, ctl: e2e::MsgCtl },
    /// 画笔标注（第 98-61 项）
    Annot { from: u32, a: e2e::Annot },
    /// 远程控制（第 98-62 项）
    Rc { from: u32, rc: e2e::Rc },
}

impl E2e {
    pub fn new(my_id: u32, my_name: &str, identity: Identity, pins: HashMap<String, String>) -> Self {
        let mut s = Self {
            my_id,
            my_name: my_name.to_string(),
            identity,
            kem: LocalKem::default(),
            members: HashMap::new(),
            pairs: HashMap::new(),
            pending_ct: HashMap::new(),
            sender: SenderKey::new(rand_epoch()),
            sent_epoch: HashMap::new(),
            channel_others: Vec::new(),
            keyring: ReceiverKeyring::default(),
            pins,
            pins_dirty: false,
            out: Vec::new(),
            hello_sent: Default::default(),
            // 编号从当前时间起，重新登录后也不会和之前的重复
            next_msg: voc_proto::now_millis() << 10,
            my_profile: Default::default(),
            profiles: HashMap::new(),
            profiles_dirty: false,
            my_avatar: None,
            avatar_sent: HashMap::new(),
            avatars: HashMap::new(),
            thumbs: HashMap::new(),
            real_name: None,
            tags: HashMap::new(),
        };
        let sig = s.identity.sign_ek(&s.my_name, &s.kem.ek);
        s.out.push(ClientMsg::E2eAnnounce {
            entry: E2eEntry {
                id: my_id,
                name: s.my_name.clone(),
                idk: b64(&s.identity.public),
                ek: b64(&s.kem.ek),
                sig: b64(&sig),
            },
        });
        s
    }

    pub fn take_outgoing(&mut self) -> Vec<ClientMsg> {
        // 刚建立加密的人：发一次能力公告
        let new: Vec<u32> = self.pairs.keys().copied().filter(|id| self.trusted(*id) && !self.hello_sent.contains(id)).collect();
        if !new.is_empty() {
            let hello = serde_json::to_vec(&e2e::Hello { features: vec![e2e::FEATURE_CHAT2.into(), e2e::FEATURE_VOICE10.into(), e2e::FEATURE_VOICE_RED.into(), e2e::FEATURE_STREAM_RED.into(), e2e::FEATURE_FILE.into(), e2e::FEATURE_MSG2.into(), e2e::FEATURE_VIDEO_INTERLEAVE.into(), e2e::FEATURE_VIDEO_TS.into(), e2e::FEATURE_AVATAR.into(), e2e::FEATURE_MSG3.into(), e2e::FEATURE_THUMB.into(), e2e::FEATURE_ANNOT.into(), e2e::FEATURE_RC.into(), e2e::FEATURE_AUDIO_NACK_P2P.into(), e2e::FEATURE_RC_P2P.into()] })
                .expect("hello json");
            for id in new {
                let blob = e2e::seal_blob(&self.pairs[&id].blob, e2e::BLOB_HELLO, &hello);
                self.out.push(ClientMsg::E2eBlob { to: id, blob: b64(&blob) });
                self.hello_sent.insert(id);
            }
        }
        std::mem::take(&mut self.out)
    }

    /// 对方声明过某个能力（端到端加密的 Hello 里）
    pub fn member_has(&self, id: u32, feature: &str) -> bool {
        self.members.get(&id).is_some_and(|m| m.features.iter().any(|f| f == feature))
    }

    /// 对方认识带编号的聊天和表情回应
    pub fn supports_chat2(&self, id: u32) -> bool {
        self.members.get(&id).is_some_and(|m| m.features.iter().any(|f| f == e2e::FEATURE_CHAT2))
    }

    /// 一条聊天发给一个人：新版本发带编号的，旧版本发纯文字
    fn seal_chat(&self, id: u32, msg: &e2e::Chat2) -> Option<ClientMsg> {
        let k = self.pairs.get(&id).filter(|_| self.trusted(id))?;
        let blob = if self.supports_chat2(id) {
            e2e::seal_blob(&k.blob, e2e::BLOB_CHAT2, &serde_json::to_vec(msg).expect("chat json"))
        } else {
            e2e::seal_blob(&k.blob, if msg.dm { e2e::BLOB_DM } else { e2e::BLOB_CHAT }, msg.text.as_bytes())
        };
        Some(ClientMsg::E2eBlob { to: id, blob: b64(&blob) })
    }

    fn new_msg_id(&mut self) -> u64 {
        self.next_msg += 1;
        self.next_msg
    }

    /// 正在放伴奏的程序名（None = 停了）：只改这一项，其他资料不动
    pub fn set_music(&mut self, music: Option<String>) {
        if self.my_profile.music == music {
            return;
        }
        self.my_profile.music = music;
        let ids: Vec<u32> = self.members.keys().copied().collect();
        self.send_profile_to(&ids);
    }

    /// 我在共享、允许画标注（第 98-61 项）：有变化才发
    pub fn set_share_annot(&mut self, on: bool, rc: bool) {
        if self.my_profile.share_annot == on && self.my_profile.share_rc == rc {
            return;
        }
        self.my_profile.share_annot = on;
        self.my_profile.share_rc = rc;
        let ids: Vec<u32> = self.members.keys().copied().collect();
        self.send_profile_to(&ids);
    }

    /// 头像、状态、名字颜色、称号（第 98-75～79 项）：有变化才发
    pub fn set_look(&mut self, look: &Look) {
        let mut p = self.my_profile.clone();
        p.avatar = look.avatar.as_ref().map(|a| e2e::avatar_hash(a));
        p.status = look.status;
        p.status_text = look.status_text.clone();
        p.color = look.color;
        p.title = look.title.clone();
        if p == self.my_profile && self.my_avatar == look.avatar {
            return;
        }
        self.my_profile = p;
        self.my_avatar = look.avatar.clone();
        let ids: Vec<u32> = self.members.keys().copied().collect();
        self.send_profile_to(&ids);
    }


    /// 我的真名（第 60-6 项）：放进资料里发给成员
    pub fn set_real_name(&mut self, name: &str) {
        self.real_name = Some(name.to_string());
        let ids: Vec<u32> = self.members.keys().copied().collect();
        self.send_profile_to(&ids);
    }

    /// 身份核对用的键：有授权码标记按标记，没有（旧服务器）按昵称
    fn pin_key(&self, id: u32, name: &str) -> String {
        match self.tags.get(&id).filter(|t| !t.is_empty()) {
            Some(t) => format!("tag:{t}"),
            None => name.to_string(),
        }
    }

    fn send_profile_to(&mut self, to: &[u32]) {
        let mut p = self.my_profile.clone();
        p.name = self.real_name.clone();
        let json = serde_json::to_vec(&p).expect("profile json");
        for &id in to {
            if !(self.supports_chat2(id) && self.trusted(id)) {
                continue;
            }
            if let Some(k) = self.pairs.get(&id) {
                let blob = e2e::seal_blob(&k.blob, e2e::BLOB_PROFILE, &json);
                self.out.push(ClientMsg::E2eBlob { to: id, blob: b64(&blob) });
                // 头像图片：对方认识、而且这一版还没发给过他
                if let (Some(img), Some(h)) = (&self.my_avatar, &p.avatar) {
                    if self.member_has(id, e2e::FEATURE_AVATAR) && self.avatar_sent.get(&id) != Some(h) {
                        let blob = e2e::seal_blob(&k.blob, e2e::BLOB_AVATAR, img);
                        self.out.push(ClientMsg::E2eBlob { to: id, blob: b64(&blob) });
                        self.avatar_sent.insert(id, h.clone());
                    }
                }
            }
        }
    }

    /// 原样发一个信封给 to 里认识 feature 的人（缩略图、标注用）
    pub fn send_blob(&mut self, to: &[u32], kind: u8, feature: &str, data: &[u8]) {
        for &id in to {
            if !(self.member_has(id, feature) && self.trusted(id)) {
                continue;
            }
            if let Some(k) = self.pairs.get(&id) {
                let blob = e2e::seal_blob(&k.blob, kind, data);
                self.out.push(ClientMsg::E2eBlob { to: id, blob: b64(&blob) });
            }
        }
    }

    /// 表情回应：发给 to 里认识回应的人
    pub fn send_react(&mut self, to: &[u32], r: &e2e::React) {
        let json = serde_json::to_vec(r).expect("react json");
        for &id in to {
            if !(self.supports_chat2(id) && self.trusted(id)) {
                continue;
            }
            if let Some(k) = self.pairs.get(&id) {
                let blob = e2e::seal_blob(&k.blob, e2e::BLOB_REACT, &json);
                self.out.push(ClientMsg::E2eBlob { to: id, blob: b64(&blob) });
            }
        }
    }

    pub fn has_pair(&self, id: u32) -> bool {
        self.pairs.contains_key(&id)
    }

    /// P2P 直连用的成对密钥（复制一份）
    pub fn pair_keys(&self, id: u32) -> Option<PairKeys> {
        self.pairs.get(&id).map(|k| PairKeys { send: k.send, send_hp: k.send_hp, recv: k.recv, recv_hp: k.recv_hp, blob: k.blob })
    }

    fn trusted(&self, id: u32) -> bool {
        self.members.get(&id).is_some_and(|m| m.trust != Trust::Changed)
    }

    /// 收到身份公告（目录 / 新加入）。返回 Err(原因) 表示公告无效（签名不对）。
    pub fn on_entry(&mut self, e: E2eEntry) -> Result<Trust, String> {
        if e.id == self.my_id {
            return Ok(Trust::Known);
        }
        let (Some(idk), Some(ek), Some(sig)) = (unb64(&e.idk), unb64(&e.ek), unb64(&e.sig)) else {
            return Err(tr!("{0} 的加密身份格式错误", "0" => e.name));
        };
        if !e2e::verify_ek(&idk, &e.name, &ek, &sig) {
            return Err(tr!("{0} 的加密身份签名无效（可能被篡改），已忽略", "0" => e.name));
        }
        let fp = e2e::fingerprint(&idk);
        let key = self.pin_key(e.id, &e.name);
        let trust = match self.pins.get(&key) {
            None => {
                self.pins.insert(key, fp);
                self.pins_dirty = true;
                Trust::New
            }
            Some(p) if pinned(p, &fp) => Trust::Known,
            Some(_) => Trust::Changed,
        };
        // 重新公告（换了会话密钥）就作废旧的成对密钥
        self.pairs.remove(&e.id);
        self.sent_epoch.remove(&e.id);
        let safety = e2e::safety_code(&idk);
        self.members.insert(e.id, Member { name: e.name, idk, ek, trust, safety, features: Vec::new() });
        if trust != Trust::Changed {
            self.start_pair(e.id);
        }
        Ok(trust)
    }

    fn start_pair(&mut self, id: u32) {
        if self.my_id < id {
            // id 小的一方发起：封装 + 签名
            let Some(m) = self.members.get(&id) else { return };
            let Some((ct, ss)) = p2p::encapsulate(&m.ek) else { return };
            let sig = self.identity.sign_pair(&m.ek, &ct);
            let k = p2p::pair_keys(&ss, self.my_id, &self.kem.ek, id, &m.ek);
            self.out.push(ClientMsg::PeerKey { to: id, ct: b64(&ct), sig: b64(&sig) });
            self.pairs.insert(id, k);
            self.flush_sender_keys();
        } else if let Some((ct, sig)) = self.pending_ct.remove(&id) {
            self.accept_ct(id, &ct, &sig);
        }
    }

    fn accept_ct(&mut self, from: u32, ct: &[u8], sig: &[u8]) -> bool {
        let Some(m) = self.members.get(&from) else { return false };
        if m.trust == Trust::Changed || !e2e::verify_pair(&m.idk, &self.kem.ek, ct, sig) {
            return false;
        }
        let Some(ss) = self.kem.decapsulate(ct) else { return false };
        let k = p2p::pair_keys(&ss, self.my_id, &self.kem.ek, from, &m.ek);
        self.pairs.insert(from, k);
        self.flush_sender_keys();
        true
    }

    pub fn on_peer_key(&mut self, from: u32, ct: &str, sig: &str) {
        let (Some(ct), Some(sig)) = (unb64(ct), unb64(sig)) else { return };
        if from >= self.my_id {
            return; // 只接受 id 比自己小的一方发起
        }
        match self.members.get(&from).map(|m| m.trust) {
            // 身份变了、还没信任：先留着，信任后（trust → start_pair）再用。以前直接丢掉，信任后成对密钥永远建不起来（第 103 项）
            Some(Trust::Changed) | None => {
                self.pending_ct.insert(from, (ct, sig));
            }
            Some(_) => {
                self.accept_ct(from, &ct, &sig);
            }
        }
    }

    /// 诊断用：(信任状态, 成对密钥已建立, 收到了他的语音密钥, 我当前的语音密钥已发给他)
    pub fn member_status(&self, id: u32) -> Option<(Trust, bool, bool, bool)> {
        let m = self.members.get(&id)?;
        Some((
            m.trust,
            self.pairs.contains_key(&id),
            self.keyring.by_sender.get(&id).is_some_and(|k| k.has_any()),
            self.sent_epoch.get(&id) == Some(&self.sender.epoch),
        ))
    }

    /// 用户核对安全码后，接受某人的新身份。以前信任过的也留着（最多 MAX_PINS 个），他在电脑和手机之间切换就不会再暂停
    pub fn trust(&mut self, id: u32) {
        let Some((name, fp)) = self.members.get(&id).map(|m| (m.name.clone(), e2e::fingerprint(&m.idk))) else { return };
        let key = self.pin_key(id, &name);
        let mut list: Vec<String> = vec![fp.clone()];
        if let Some(old) = self.pins.get(&key) {
            list.extend(old.split(',').filter(|x| !x.is_empty() && *x != fp).map(String::from));
        }
        list.truncate(MAX_PINS);
        self.pins.insert(key, list.join(","));
        self.pins_dirty = true;
        if let Some(m) = self.members.get_mut(&id) {
            m.trust = Trust::Known;
        }
        self.start_pair(id);
    }

    /// 只保留在线的人
    pub fn retain_online(&mut self, online: &[u32]) {
        self.members.retain(|id, _| online.contains(id));
        self.pairs.retain(|id, _| online.contains(id));
        self.keyring.by_sender.retain(|id, _| online.contains(id));
        self.pending_ct.retain(|id, _| online.contains(id));
        self.avatars.retain(|id, _| online.contains(id));
        self.thumbs.retain(|id, _| online.contains(id));
        self.avatar_sent.retain(|id, _| online.contains(id));
    }

    /// 同频道成员变化：换新语音密钥并发给现在的成员（离开的人拿不到新密钥）
    pub fn set_channel_others(&mut self, mut ids: Vec<u32>) {
        ids.sort();
        if ids != self.channel_others {
            self.channel_others = ids;
            self.rotate();
        }
    }

    fn rotate(&mut self) {
        self.sender = SenderKey::new(self.sender.epoch.wrapping_add(1));
        self.sent_epoch.clear();
        self.flush_sender_keys();
    }

    /// 把当前语音密钥发给还没拿到的同频道成员
    pub fn flush_sender_keys(&mut self) {
        let export = self.sender.export();
        for &id in &self.channel_others.clone() {
            if self.sent_epoch.get(&id) == Some(&self.sender.epoch) || !self.trusted(id) {
                continue;
            }
            let Some(k) = self.pairs.get(&id) else { continue };
            let blob = e2e::seal_blob(&k.blob, e2e::BLOB_SENDER_KEY, &export);
            self.out.push(ClientMsg::E2eBlob { to: id, blob: b64(&blob) });
            self.sent_epoch.insert(id, self.sender.epoch);
        }
    }

    /// 收到加密信封。聊天消息返回给界面。
    pub fn on_blob(&mut self, from: u32, blob: &str) -> Option<BlobIn> {
        let blob = unb64(blob)?;
        if !self.trusted(from) {
            return None;
        }
        let (kind, data) = e2e::open_blob(&self.pairs.get(&from)?.blob, &blob)?;
        match kind {
            e2e::BLOB_SENDER_KEY => {
                self.keyring.by_sender.entry(from).or_default().install(&data);
                None
            }
            e2e::BLOB_CHAT | e2e::BLOB_DM => {
                Some(BlobIn::Chat(ChatIn { from, text: String::from_utf8_lossy(&data).into_owned(), dm: kind == e2e::BLOB_DM, id: None, reply: None, special: None }))
            }
            e2e::BLOB_CHAT2 => {
                let c: e2e::Chat2 = serde_json::from_slice(&data).ok()?;
                let text: String = c.text.chars().take(voc_proto::MAX_CHAT_LEN).collect();
                Some(BlobIn::Chat(ChatIn { from, text, dm: c.dm, id: Some(c.id), reply: c.reply.map(e2e::ReplyRef::sanitized), special: c.special.and_then(e2e::Special::sanitized) }))
            }
            e2e::BLOB_HELLO => {
                let h: e2e::Hello = serde_json::from_slice(&data).ok()?;
                if let Some(m) = self.members.get_mut(&from) {
                    m.features = h.features.into_iter().take(32).map(|f| f.chars().take(32).collect()).collect();
                }
                // 新认识的新版本成员：把我的资料（伴奏程序名、真名、头像、状态）也给他
                if self.my_profile != e2e::Profile::default() || self.real_name.is_some() {
                    self.send_profile_to(&[from]);
                }
                None
            }
            e2e::BLOB_PROFILE => {
                // 清理：去掉控制字符、限制长度（真名最多 32 个字，第 60-6 项）
                let p: e2e::Profile = serde_json::from_slice::<e2e::Profile>(&data).ok()?.sanitized();
                // 聊天里显示的发送者名字也换成真名
                if let (Some(n), Some(m)) = (&p.name, self.members.get_mut(&from)) {
                    m.name = n.clone();
                }
                // 不再有头像，或换了一版：丢掉旧图（新图随后用 BLOB_AVATAR 到）
                if self.avatars.get(&from).is_some_and(|(h, _)| p.avatar.as_ref() != Some(h)) {
                    self.avatars.remove(&from);
                }
                self.profiles.insert(from, p);
                self.profiles_dirty = true;
                None
            }
            e2e::BLOB_AVATAR => {
                // 只收和资料里指纹对得上的图，大小有上限；解码在界面线程做（解不开就当没有头像）
                if data.len() <= e2e::AVATAR_MAX_BYTES {
                    let h = e2e::avatar_hash(&data);
                    if self.profiles.get(&from).and_then(|p| p.avatar.as_ref()) == Some(&h) {
                        self.avatars.insert(from, (h, data));
                        self.profiles_dirty = true;
                    }
                }
                None
            }
            e2e::BLOB_THUMB => {
                if data.len() <= e2e::AVATAR_MAX_BYTES {
                    self.thumbs.insert(from, (data, std::time::Instant::now()));
                }
                None
            }
            e2e::BLOB_RC => {
                let mut rc: e2e::Rc = serde_json::from_slice(&data).ok()?;
                if let e2e::Rc::Input { ev, .. } = &mut rc {
                    ev.truncate(e2e::RC_MAX_EVENTS);
                }
                Some(BlobIn::Rc { from, rc })
            }
            e2e::BLOB_ANNOT => {
                let a: e2e::Annot = serde_json::from_slice(&data).ok()?;
                Some(BlobIn::Annot { from, a: a.sanitized() })
            }
            e2e::BLOB_REACT => {
                let r: e2e::React = serde_json::from_slice(&data).ok()?;
                e2e::REACTIONS.contains(&r.emoji.as_str()).then_some(BlobIn::React { by: from, r })
            }
            e2e::BLOB_MSG => {
                let ctl: e2e::MsgCtl = serde_json::from_slice(&data).ok()?;
                Some(BlobIn::Msg { from, ctl })
            }
            e2e::BLOB_FILE => {
                let ctl: voc_proto::xfer::FileCtl = serde_json::from_slice(&data).ok()?;
                Some(BlobIn::File { from, ctl })
            }
            e2e::BLOB_IMAGE | e2e::BLOB_DM_IMAGE => {
                let meta: voc_proto::file::ImageMeta = serde_json::from_slice(&data).ok()?;
                (meta.size as usize <= voc_proto::file::MAX_IMAGE_BYTES && meta.chunks <= voc_proto::file::MAX_CHUNKS)
                    .then_some(BlobIn::Image { from, meta, dm: kind == e2e::BLOB_DM_IMAGE })
            }
            _ => None,
        }
    }

    /// 给所有在线、已建立加密的成员发聊天。返回（消息编号，送达人数，暂时收不到的人的昵称）。
    pub fn send_chat(&mut self, text: &str, reply: Option<e2e::ReplyRef>, special: Option<e2e::Special>) -> (u64, usize, Vec<String>) {
        let msg = e2e::Chat2 { id: self.new_msg_id(), text: text.to_string(), dm: false, reply, special };
        let mut sent = 0;
        let mut missing = Vec::new();
        let ids: Vec<u32> = self.members.keys().copied().collect();
        for id in ids {
            match self.seal_chat(id, &msg) {
                Some(m) => {
                    self.out.push(m);
                    sent += 1;
                }
                None => missing.push(self.members[&id].name.clone()),
            }
        }
        (msg.id, sent, missing)
    }

    /// 私聊：只发给一个人。None = 和对方的加密还没建立（或身份待核对），没发出；否则返回消息编号
    pub fn send_dm(&mut self, to: u32, text: &str, reply: Option<e2e::ReplyRef>, special: Option<e2e::Special>) -> Option<u64> {
        let msg = e2e::Chat2 { id: self.new_msg_id(), text: text.to_string(), dm: true, reply, special };
        let m = self.seal_chat(to, &msg)?;
        self.out.push(m);
        Some(msg.id)
    }

    /// 撤回 / 已读（第 93 项）、编辑 / 投票（第 98-43 / 55 项）：发给 to 里认识这种消息的新版本成员
    pub fn send_msg_ctl(&mut self, to: &[u32], c: &e2e::MsgCtl) {
        let json = serde_json::to_vec(c).expect("msg json");
        for &id in to {
            if !(self.member_has(id, c.feature()) && self.trusted(id)) {
                continue;
            }
            if let Some(k) = self.pairs.get(&id) {
                let blob = e2e::seal_blob(&k.blob, e2e::BLOB_MSG, &json);
                self.out.push(ClientMsg::E2eBlob { to: id, blob: b64(&blob) });
            }
        }
    }

    /// 发频道聊天时收得到的人（显示「N 人已读 / 全部已读」用）：已建立加密、认识已读回执的成员
    pub fn chat_readers(&self) -> Vec<u32> {
        self.members.keys().copied().filter(|&id| self.trusted(id) && self.pairs.contains_key(&id) && self.member_has(id, e2e::FEATURE_MSG2)).collect()
    }

    /// 文件传输的请求 / 回复（第 92 项）：只经端到端信封发给对方。和他的加密还没建立时返回 false
    pub fn send_file_ctl(&mut self, to: u32, c: &voc_proto::xfer::FileCtl) -> bool {
        let (true, Some(k)) = (self.trusted(to), self.pairs.get(&to)) else { return false };
        let blob = e2e::seal_blob(&k.blob, e2e::BLOB_FILE, &serde_json::to_vec(c).expect("file json"));
        self.out.push(ClientMsg::E2eBlob { to, blob: b64(&blob) });
        true
    }

    /// 把图片密钥和信息发给指定的人（同频道成员，或私聊对象 dm = true）。返回收不到的人的名字。
    pub fn send_image_meta(&mut self, to: &[u32], meta: &voc_proto::file::ImageMeta, dm: bool) -> Vec<String> {
        let json = serde_json::to_vec(meta).expect("meta json");
        let mut missing = Vec::new();
        for &id in to {
            match (self.trusted(id), self.pairs.get(&id)) {
                (true, Some(k)) => {
                    let blob = e2e::seal_blob(&k.blob, if dm { e2e::BLOB_DM_IMAGE } else { e2e::BLOB_IMAGE }, &json);
                    self.out.push(ClientMsg::E2eBlob { to: id, blob: b64(&blob) });
                }
                _ => missing.push(self.members.get(&id).map(|m| m.name.clone()).unwrap_or_else(|| format!("#{id}"))),
            }
        }
        missing
    }

    /// 加密自己的一帧语音
    pub fn encrypt_frame(&mut self, frame: &[u8]) -> Vec<u8> {
        if self.sender.exhausted() {
            self.rotate();
        }
        self.sender.encrypt(self.my_id, frame)
    }

    /// 加密自己的一整帧视频
    pub fn encrypt_video(&mut self, frame: &[u8]) -> Vec<u8> {
        self.sender.encrypt_video(self.my_id, frame)
    }

    /// 解密别人的一整帧视频
    pub fn decrypt_video(&mut self, from: u32, blob: &[u8]) -> Option<Vec<u8>> {
        self.keyring.by_sender.get_mut(&from)?.decrypt_video(from, blob)
    }

    /// 加密自己的一帧伴奏 / 共享声音（独立的密钥和计数器）
    pub fn encrypt_stream(&mut self, stream: u8, frame: &[u8]) -> Vec<u8> {
        self.sender.encrypt_stream(self.my_id, stream, frame)
    }

    /// 解密别人的一帧伴奏 / 共享声音，返回 (该流的帧计数器, Opus)
    pub fn decrypt_stream(&mut self, from: u32, stream: u8, blob: &[u8]) -> Option<(u32, Vec<u8>)> {
        self.keyring.by_sender.get_mut(&from)?.decrypt_stream(from, stream, blob)
    }

    /// 解密别人的一帧语音，返回 (帧计数器, Opus)
    pub fn decrypt_frame(&mut self, from: u32, blob: &[u8]) -> Option<(u32, Vec<u8>)> {
        self.keyring.by_sender.get_mut(&from)?.decrypt(from, blob)
    }

}

fn rand_epoch() -> u16 {
    u16::from_le_bytes(voc_proto::auth::random_bytes::<2>())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use voc_proto::ServerMsg;

    /// 模拟服务器：把 a 的待发消息转交给 b（只处理 E2E 相关的）
    pub fn relay(from: &mut E2e, to: &mut E2e) -> Vec<ChatIn> {
        let mut chats = Vec::new();
        for m in from.take_outgoing() {
            let msg = match m {
                ClientMsg::E2eAnnounce { entry } => ServerMsg::E2eJoin { entry },
                ClientMsg::PeerKey { to: t, ct, sig } if t == to.my_id => ServerMsg::PeerKey { from: from.my_id, ct, sig },
                ClientMsg::E2eBlob { to: t, blob } if t == to.my_id => ServerMsg::E2eBlob { from: from.my_id, blob, ts: 0 },
                _ => continue,
            };
            match msg {
                ServerMsg::E2eJoin { entry } => {
                    to.on_entry(entry).unwrap();
                }
                ServerMsg::PeerKey { from, ct, sig } => to.on_peer_key(from, &ct, &sig),
                ServerMsg::E2eBlob { from, blob, .. } => {
                    if let Some(super::BlobIn::Chat(c)) = to.on_blob(from, &blob) {
                        chats.push(c);
                    }
                }
                _ => {}
            }
        }
        chats
    }

    /// 模拟服务器：多方之间按收件人投递，直到没有待发消息（三人以上的测试用）
    pub fn route_all(es: &mut [E2e]) {
        for _ in 0..8 {
            let mut mail: Vec<(u32, ClientMsg)> = Vec::new();
            for e in es.iter_mut() {
                let me = e.my_id;
                mail.extend(e.take_outgoing().into_iter().map(|m| (me, m)));
            }
            if mail.is_empty() {
                return;
            }
            for (from, m) in mail {
                for to in es.iter_mut().filter(|e| e.my_id != from) {
                    match &m {
                        ClientMsg::E2eAnnounce { entry } => {
                            let _ = to.on_entry(entry.clone());
                        }
                        ClientMsg::PeerKey { to: t, ct, sig } if *t == to.my_id => to.on_peer_key(from, ct, sig),
                        ClientMsg::E2eBlob { to: t, blob } if *t == to.my_id => {
                            to.on_blob(from, blob);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    pub fn pair_up(a: &mut E2e, b: &mut E2e) {
        for _ in 0..3 {
            relay(a, b);
            relay(b, a);
        }
    }

    #[test]
    fn voice_and_chat_end_to_end() {
        let mut a = E2e::new(1, "alice", Identity::generate(), HashMap::new());
        let mut b = E2e::new(2, "bob", Identity::generate(), HashMap::new());
        pair_up(&mut a, &mut b);
        assert!(a.has_pair(2) && b.has_pair(1));
        assert_eq!(b.members[&1].trust, Trust::New);

        a.set_channel_others(vec![2]);
        b.set_channel_others(vec![1]);
        pair_up(&mut a, &mut b);
        let f = a.encrypt_frame(b"opus");
        assert_eq!(b.decrypt_frame(1, &f).map(|x| x.1), Some(b"opus".to_vec()));

        a.send_chat("你好", None, None);
        let chats = relay(&mut a, &mut b);
        assert_eq!(chats.len(), 1);
        assert_eq!(chats[0].text, "你好");
        assert!(!chats[0].dm);

        // 私聊：只有对方收得到，并标成私聊
        assert!(a.send_dm(2, "悄悄话", None, None).is_some());
        let dms = relay(&mut a, &mut b);
        assert_eq!((dms.len(), dms[0].text.as_str(), dms[0].dm), (1, "悄悄话", true));
        assert!(a.send_dm(99, "没这个人", None, None).is_none());

        // 有人离开频道：alice 换密钥，bob 的旧密钥解不开新语音
        a.set_channel_others(vec![]);
        let f2 = a.encrypt_frame(b"secret");
        assert!(b.decrypt_frame(1, &f2).is_none(), "left member must not decrypt new frames");
    }

    /// 新版本之间：聊天带编号、能回应；对方是旧版本（没发能力公告）时退回纯文字，也不发回应
    #[test]
    fn numbered_chat_and_reactions() {
        let mut a = E2e::new(1, "alice", Identity::generate(), HashMap::new());
        let mut b = E2e::new(2, "bob", Identity::generate(), HashMap::new());
        pair_up(&mut a, &mut b);
        assert!(a.supports_chat2(2) && b.supports_chat2(1), "hello exchanged after pairing");

        let (id, sent, _) = a.send_chat("@bob 看这里", None, None);
        assert_eq!(sent, 1);
        let chats = relay(&mut a, &mut b);
        assert_eq!((chats[0].id, chats[0].text.as_str()), (Some(id), "@bob 看这里"));

        let r = voc_proto::e2e::React { from: 1, id, emoji: voc_proto::e2e::REACTIONS[0].into(), on: true, dm: false };
        b.send_react(&[1], &r);
        let mut got = None;
        for m in b.take_outgoing() {
            if let ClientMsg::E2eBlob { blob, .. } = m {
                if let Some(BlobIn::React { by, r }) = a.on_blob(2, &blob) {
                    got = Some((by, r));
                }
            }
        }
        assert_eq!(got, Some((2, r)));
        // 不认识的表情忽略
        b.send_react(&[1], &voc_proto::e2e::React { from: 1, id, emoji: "很长的一串".into(), on: true, dm: false });
        for m in b.take_outgoing() {
            if let ClientMsg::E2eBlob { blob, .. } = m {
                assert!(a.on_blob(2, &blob).is_none());
            }
        }

        // bob 是旧版本：没有能力公告 → alice 发纯文字（旧版本能显示），不发回应
        a.members.get_mut(&2).unwrap().features.clear();
        a.send_chat("老版本也能看", None, None);
        let chats = relay(&mut a, &mut b);
        assert_eq!((chats[0].id, chats[0].text.as_str()), (None, "老版本也能看"));
        a.send_react(&[2], &voc_proto::e2e::React { from: 2, id: 5, emoji: "👍".into(), on: true, dm: false });
        assert!(a.take_outgoing().is_empty());
    }

    /// 伴奏程序名只端到端给成员；后认识的成员在能力公告后也会收到
    #[test]
    fn profile_reaches_members_end_to_end() {
        let mut a = E2e::new(1, "alice", Identity::generate(), HashMap::new());
        let mut b = E2e::new(2, "bob", Identity::generate(), HashMap::new());
        a.set_music(Some("网易云音乐".into()));
        assert!(a.out.iter().all(|m| !matches!(m, ClientMsg::E2eBlob { .. })), "nobody to send to yet");
        pair_up(&mut a, &mut b);
        relay(&mut b, &mut a); // bob 的能力公告
        relay(&mut a, &mut b); // alice 回给他资料
        assert_eq!(b.profiles.get(&1).and_then(|p| p.music.as_deref()), Some("网易云音乐"));
        a.set_music(None);
        relay(&mut a, &mut b);
        assert_eq!(b.profiles[&1].music, None);
    }

    /// 头像、状态、颜色、称号端到端到达；换伴奏不会把它们冲掉；对不上指纹的头像不收（第 98-75～79 项）
    #[test]
    fn look_and_avatar_reach_members() {
        let mut a = E2e::new(1, "alice", Identity::generate(), HashMap::new());
        let mut b = E2e::new(2, "bob", Identity::generate(), HashMap::new());
        pair_up(&mut a, &mut b);
        relay(&mut b, &mut a);
        relay(&mut a, &mut b);
        let img = vec![7u8; 3000];
        let look = Look { avatar: Some(img.clone()), status: e2e::STATUS_DND, status_text: Some("在吃饭\u{7}".into()), color: Some(3), title: Some("指挥官大人超长的称号".into()) };
        a.set_look(&look);
        relay(&mut a, &mut b);
        let p = &b.profiles[&1];
        assert_eq!((p.status, p.color), (e2e::STATUS_DND, Some(3)));
        assert_eq!(p.status_text.as_deref(), Some("在吃饭"));
        assert_eq!(p.title.as_ref().map(|t| t.chars().count()), Some(e2e::TITLE_MAX));
        assert_eq!(b.avatars.get(&1).map(|(_, d)| d.len()), Some(3000));
        // 同样的外观再设一次：什么都不发
        a.set_look(&look);
        assert!(a.out.is_empty());
        // 换伴奏：外观还在，头像不重发
        a.set_music(Some("QQ音乐".into()));
        let n = a.out.len();
        relay(&mut a, &mut b);
        assert_eq!(n, 1, "only the profile, not the avatar again");
        assert_eq!(b.profiles[&1].status, e2e::STATUS_DND);
        assert!(b.avatars.contains_key(&1));
        // 去掉头像：对方也丢掉
        a.set_look(&Look { avatar: None, ..look.clone() });
        relay(&mut a, &mut b);
        assert!(!b.avatars.contains_key(&1));
        // 指纹对不上的图不收
        let k = a.pairs[&2].blob.clone();
        let bad = e2e::seal_blob(&k, e2e::BLOB_AVATAR, &img);
        assert!(b.on_blob(1, &b64(&bad)).is_none());
        assert!(!b.avatars.contains_key(&1));
    }

    #[test]
    fn changed_identity_is_flagged_and_blocked() {
        let mut a = E2e::new(1, "alice", Identity::generate(), HashMap::new());
        let mut b = E2e::new(2, "bob", Identity::generate(), HashMap::new());
        pair_up(&mut a, &mut b);
        let pins = b.pins.clone();
        assert!(pins.contains_key("alice"));

        // 下次登录，「alice」带着另一个身份出现（换了电脑，或服务器冒充）
        let mut fake = E2e::new(1, "alice", Identity::generate(), HashMap::new());
        let mut b2 = E2e::new(2, "bob", Identity::generate(), pins);
        relay(&mut b2, &mut fake);
        let entry = match fake.take_outgoing().remove(0) {
            ClientMsg::E2eAnnounce { entry } => entry,
            _ => unreachable!(),
        };
        assert_eq!(b2.on_entry(entry).unwrap(), Trust::Changed);
        assert!(!b2.has_pair(1), "no keys exchanged with an unverified identity");
        b2.set_channel_others(vec![1]);
        assert!(b2.take_outgoing().iter().all(|m| !matches!(m, ClientMsg::E2eBlob { .. })), "no sender key to changed identity");
        // 核对安全码后手动信任
        b2.trust(1);
        assert_eq!(b2.pins["alice"].split(',').next(), Some(e2e::fingerprint(&b2.members[&1].idk).as_str()));
    }

    /// 第 103 项：换了设备的一方编号更小（由他发起成对密钥）时，对方信任后也要能建起加密通道
    #[test]
    fn trust_completes_pairing_when_other_side_initiates() {
        let mut a = E2e::new(1, "alice", Identity::generate(), HashMap::new());
        let mut b = E2e::new(2, "bob", Identity::generate(), HashMap::new());
        pair_up(&mut a, &mut b);
        let pins = b.pins.clone();
        let mut b = E2e::new(2, "bob", Identity::generate(), pins);
        let mut a = E2e::new(1, "alice", Identity::generate(), HashMap::new());
        pair_up(&mut a, &mut b);
        assert_eq!(b.members[&1].trust, Trust::Changed);
        assert!(!b.has_pair(1));
        b.trust(1);
        pair_up(&mut a, &mut b);
        assert!(b.has_pair(1) && a.has_pair(2), "pairing completes after trust");
        a.set_channel_others(vec![2]);
        b.set_channel_others(vec![1]);
        pair_up(&mut a, &mut b);
        assert!(b.member_status(1).is_some_and(|(t, pair, _, _)| t == Trust::Known && pair));
    }

    fn announce(e: &mut E2e, to: &mut E2e) -> E2eEntry {
        relay(to, e);
        e.take_outgoing()
            .into_iter()
            .find_map(|m| match m {
                ClientMsg::E2eAnnounce { entry } => Some(entry),
                _ => None,
            })
            .unwrap()
    }

    /// 第 103 项：同一个人电脑、手机都信任过以后，来回切换不再暂停；没见过的第三个身份照样暂停
    #[test]
    fn trusted_devices_are_remembered() {
        let (pc, phone) = (Identity::generate(), Identity::generate());
        let pc_seed = pc.seed();
        let phone_seed = phone.seed();
        let mut b = E2e::new(2, "bob", Identity::generate(), HashMap::new());
        let mut a = E2e::new(1, "alice", pc, HashMap::new());
        assert_eq!({ let e = announce(&mut a, &mut b); b.on_entry(e) }.unwrap(), Trust::New);

        // 换到手机：第一次要核对
        let mut a = E2e::new(1, "alice", phone, HashMap::new());
        assert_eq!({ let e = announce(&mut a, &mut b); b.on_entry(e) }.unwrap(), Trust::Changed);
        b.trust(1);
        assert_eq!(b.pins["alice"].split(',').count(), 2);

        // 再换回电脑、再换手机：都认识
        let mut a = E2e::new(1, "alice", Identity::from_seed(&pc_seed), HashMap::new());
        assert_eq!({ let e = announce(&mut a, &mut b); b.on_entry(e) }.unwrap(), Trust::Known);
        let mut a = E2e::new(1, "alice", Identity::from_seed(&phone_seed), HashMap::new());
        assert_eq!({ let e = announce(&mut a, &mut b); b.on_entry(e) }.unwrap(), Trust::Known);

        // 没见过的身份：暂停
        let mut a = E2e::new(1, "alice", Identity::generate(), HashMap::new());
        assert_eq!({ let e = announce(&mut a, &mut b); b.on_entry(e) }.unwrap(), Trust::Changed);

        // 旧版存的单个指纹照样认；最多记 MAX_PINS 个
        let old = HashMap::from([("alice".to_string(), b.pins["alice"].split(',').nth(1).unwrap().to_string())]);
        let mut c = E2e::new(3, "carol", Identity::generate(), old);
        let mut a = E2e::new(1, "alice", Identity::from_seed(&pc_seed), HashMap::new());
        assert_eq!({ let e = announce(&mut a, &mut c); c.on_entry(e) }.unwrap(), Trust::Known);
        for _ in 0..MAX_PINS + 2 {
            let mut a = E2e::new(1, "alice", Identity::generate(), HashMap::new());
            { let e = announce(&mut a, &mut c); c.on_entry(e) }.unwrap();
            c.trust(1);
        }
        assert_eq!(c.pins["alice"].split(',').count(), MAX_PINS);
    }

    #[test]
    fn forged_entries_rejected() {
        let mut a = E2e::new(1, "alice", Identity::generate(), HashMap::new());
        let mut entry = match a.take_outgoing().remove(0) {
            ClientMsg::E2eAnnounce { entry } => entry,
            _ => unreachable!(),
        };
        let mut b = E2e::new(2, "bob", Identity::generate(), HashMap::new());
        // 服务器把 alice 的公告改名成 carol
        entry.name = "carol".into();
        assert!(b.on_entry(entry.clone()).is_err());
        // 服务器换掉会话公钥（想做中间人）
        entry.name = "alice".into();
        entry.ek = b64(&LocalKem::default().ek);
        assert!(b.on_entry(entry).is_err());
        assert!(b.members.is_empty());
    }

    #[test]
    fn forged_peer_key_rejected() {
        let mut a = E2e::new(1, "alice", Identity::generate(), HashMap::new());
        let mut b = E2e::new(2, "bob", Identity::generate(), HashMap::new());
        relay(&mut a, &mut b); // bob 认识 alice
        relay(&mut b, &mut a); // alice 认识 bob，会发 PeerKey
        a.take_outgoing(); // 丢弃 alice 真正的 PeerKey
        // 服务器自己封装一份冒充 alice
        let (ct, _) = p2p::encapsulate(&b.kem.ek).unwrap();
        let mallory = Identity::generate();
        let sig = mallory.sign_pair(&b.kem.ek, &ct);
        b.on_peer_key(1, &b64(&ct), &b64(&sig));
        assert!(!b.has_pair(1), "pair key with forged signature must be rejected");
    }
}
