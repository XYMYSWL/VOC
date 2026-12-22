//! 端到端加密（服务器只转发，看不到语音和聊天内容）。
//!
//! # 身份
//! 每个客户端有一个长期的 **ML-DSA-65**（FIPS 204，抗量子签名）身份密钥，保存在本机。
//! 登录后公布：身份公钥 idk、本次会话的 ML-KEM-768 公钥 ek、签名 Sign(idk, 昵称 | ek)。
//! 客户端首次见到某人时记住其身份（TOFU），以后身份变了会警告并暂停加密通信；
//! 双方也可以对照「安全码」（身份公钥的指纹）手动核验，排除服务器做中间人的可能。
//!
//! # 成对密钥
//! 每两个在线用户之间：id 小的一方对另一方的 ek 封装，并对 (对方 ek | 密文) 签名，经服务器转交；
//! 对方验签后解封装。双方用共享秘密派生成对密钥（[`crate::p2p::pair_keys`]）：
//! 用于 P2P 直连包，以及经服务器转交的加密信封（[`seal_blob`]）。
//!
//! # 语音：发送者密钥
//! 每人有一把自己的语音密钥（带编号 epoch），通过加密信封发给同频道每个人。
//! 每帧 Opus 用它加密一次，所有接收者共用同一份密文，所以服务器中转时也只是转发密文。
//! 频道成员一变就换新密钥：离开的人听不到以后的语音，新来的人听不到以前的语音。
//!
//! # 聊天
//! 每条消息对每个接收者单独用成对密钥加密（聊天量小，这样最简单也最安全）。

use base64::Engine;
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{ChaCha20Poly1305, KeyInit, Nonce};
use ml_dsa::signature::{Keypair, SignatureEncoding, Signer, Verifier};
use ml_dsa::{KeyExport, MlDsa65, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub const IDK_LEN: usize = 1952;
pub const SIG_LEN: usize = 3309;
pub const EK_LEN: usize = 1184;
pub const CT_LEN: usize = 1088;

/// 加密信封里的内容类型
pub const BLOB_SENDER_KEY: u8 = 1;
pub const BLOB_CHAT: u8 = 2;
/// 图片密钥和信息（file::ImageMeta 的 JSON）
pub const BLOB_IMAGE: u8 = 3;
/// 私聊文字（只发给一个人；旧版客户端不认识，直接忽略）
pub const BLOB_DM: u8 = 4;
/// 私聊图片的密钥和信息
pub const BLOB_DM_IMAGE: u8 = 5;
/// 能力公告（JSON [`Hello`]），建立加密后互相发一次；旧版客户端忽略
pub const BLOB_HELLO: u8 = 6;
/// 带编号的聊天（JSON [`Chat2`]），只发给公告过 [`FEATURE_CHAT2`] 的人，其余人仍发 BLOB_CHAT / BLOB_DM
pub const BLOB_CHAT2: u8 = 7;
/// 表情回应（JSON [`React`]）
pub const BLOB_REACT: u8 = 8;

/// 个人资料（JSON [`Profile`]）：只给成员看、服务器看不到的信息，例如正在放伴奏的程序名
pub const BLOB_PROFILE: u8 = 9;

/// 文件传输的请求 / 接收 / 拒绝 / 取消 / 结果（JSON [`crate::xfer::FileCtl`]，第 92 项）。文件本身只走 P2P 直连
pub const BLOB_FILE: u8 = 10;

/// 消息的撤回 / 已读回执（JSON [`MsgCtl`]，第 93-10 / 93-15 项），只发给公告过 [`FEATURE_MSG2`] 的人
pub const BLOB_MSG: u8 = 11;

/// 头像图片本身（原始字节，JPEG / PNG，第 98-75 项），只发给公告过 [`FEATURE_AVATAR`] 的人。
/// 不放进 Profile 的 JSON：省掉一层 base64，才放得进服务器转发的 16 KB 上限
pub const BLOB_AVATAR: u8 = 12;
/// 头像最大字节数（加密、base64 之后仍在服务器的 16 KB 以内）
pub const AVATAR_MAX_BYTES: usize = 11 * 1024;
/// 屏幕共享缩略图（JPEG 原始字节，第 98-59 项）：共享者每 3 秒发给同频道没在看的人；大小上限同头像
pub const BLOB_THUMB: u8 = 13;
/// 画笔标注（JSON [`Annot`]，第 98-61 项）：观看者发给共享者（和别的观看者）
pub const BLOB_ANNOT: u8 = 14;
/// 远程控制（JSON [`Rc`]，第 98-62 项）：只在共享者和控制者两个人之间
pub const BLOB_RC: u8 = 15;

/// 在线状态（第 98-76 / 98-78 项）
pub const STATUS_ONLINE: u8 = 0;
pub const STATUS_AWAY: u8 = 1;
pub const STATUS_DND: u8 = 2;
/// 名字颜色有几种（第 98-79 项）；颜色本身由客户端按主题决定
pub const NAME_COLORS: u8 = 12;
/// 自定义状态文字、称号最多几个字
pub const STATUS_TEXT_MAX: usize = 30;
pub const TITLE_MAX: usize = 8;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Profile {
    /// 正在放伴奏的程序名（服务器那边只知道「在放伴奏」）
    #[serde(default)]
    pub music: Option<String>,
    /// 真实昵称（第 60-6 项）：对服务器隐藏昵称时，服务器只知道占位名「成员-XXXX」，真名只经端到端加密发给成员
    #[serde(default)]
    pub name: Option<String>,
    /// 头像的指纹（SHA-256 前 16 位十六进制）；图片本身另用 [`BLOB_AVATAR`] 发。None = 没有头像（第 98-75 项）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    /// [`STATUS_ONLINE`] / [`STATUS_AWAY`] / [`STATUS_DND`]（第 98-76 项）
    #[serde(default, skip_serializing_if = "is_zero")]
    pub status: u8,
    /// 自定义状态文字（「在吃饭」）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_text: Option<String>,
    /// 名字颜色编号 0..NAME_COLORS（第 98-79 项）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u8>,
    /// 称号（名字旁的小标签）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 我在共享，并且允许观看者画标注（第 98-61 项）
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub share_annot: bool,
    /// 我在共享，并且允许别人请求远程控制（第 98-62 项）
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub share_rc: bool,
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

impl Profile {
    /// 收到别人的资料后清理：去掉控制字符、限制长度和取值范围
    pub fn sanitized(mut self) -> Self {
        let clean = |s: String, n: usize| -> Option<String> {
            let t: String = s.chars().filter(|c| !c.is_control()).take(n).collect::<String>().trim().to_string();
            (!t.is_empty()).then_some(t)
        };
        self.music = self.music.and_then(|m| clean(m, 64));
        self.name = self.name.and_then(|n| clean(n, 32));
        self.avatar = self.avatar.filter(|h| h.len() == 16 && h.chars().all(|c| c.is_ascii_hexdigit()));
        if self.status > STATUS_DND {
            self.status = STATUS_ONLINE;
        }
        self.status_text = self.status_text.and_then(|t| clean(t, STATUS_TEXT_MAX));
        self.color = self.color.filter(|c| *c < NAME_COLORS);
        self.title = self.title.and_then(|t| clean(t, TITLE_MAX));
        self
    }
}

/// 头像指纹：SHA-256 的前 8 字节（十六进制 16 位）
pub fn avatar_hash(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes)[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// 能力：认识 BLOB_CHAT2 / BLOB_REACT
pub const FEATURE_CHAT2: &str = "chat2";
/// 能力：收得了 10 ms 一包的语音（按实际时长估抖动、补包），第 36-3 项
pub const FEATURE_VOICE10: &str = "voice10";
/// 能力：认识画面的交错标记（udp::VIDEO_INTERLEAVED，第 34-5 项）
pub const FEATURE_VIDEO_INTERLEAVE: &str = "video_il";
/// 能力：认识画面帧里的截屏时间（udp::VIDEO_TS，第 56-c 项）
pub const FEATURE_VIDEO_TS: &str = "video_ts";
/// 能力：认识带冗余的语音包（udp::voice_red，上一两帧顺带塞进下一包），第 34-3 项
pub const FEATURE_VOICE_RED: &str = "voice_red";
/// 能力：认识带冗余的伴奏 / 共享声音包（格式同 udp::voice_red，第 90 / 91 项）
pub const FEATURE_STREAM_RED: &str = "stream_red";
/// 能力：能收发文件（BLOB_FILE + udp::FILE，第 92 项）
pub const FEATURE_FILE: &str = "file";
/// 能力：认识回复引用（[`Chat2::reply`]）、撤回和已读回执（BLOB_MSG），第 93 项
pub const FEATURE_MSG2: &str = "msg2";
/// 能力：认识消息编辑、投票、小命令（[`MsgCtl::Edit`] / [`MsgCtl::Vote`] / [`Special`]），第 98-43 / 55 / 56 项
pub const FEATURE_MSG3: &str = "msg3";
/// 能力：收得了共享缩略图（BLOB_THUMB）、画笔标注（BLOB_ANNOT），第 98-59 / 61 项
pub const FEATURE_THUMB: &str = "thumb";
pub const FEATURE_ANNOT: &str = "annot";
pub const FEATURE_RC: &str = "rc";
/// 能力：收得了头像（BLOB_AVATAR）、认识资料里的状态 / 颜色 / 称号（第 98-75～79 项）
pub const FEATURE_AVATAR: &str = "avatar";
/// 直连收到的语音 / 伴奏 / 共享声音缺号时，直接问发的人补发（udp::AUDIO_NACK 走直连，第 104 项）。
/// 只给公告过它的人发这种请求（旧版本不认识这个包）
pub const FEATURE_AUDIO_NACK_P2P: &str = "audio_nack_p2p";
/// 远程控制的输入也走 P2P 直连（udp::RC，第 104 项）：只给公告过它的人直连发
pub const FEATURE_RC_P2P: &str = "rc_p2p";

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Hello {
    #[serde(default)]
    pub features: Vec<String>,
}

/// 带编号的聊天消息：编号由发送者生成，(发送者, 编号) 唯一，回应靠它找到消息
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Chat2 {
    pub id: u64,
    pub text: String,
    /// 私聊
    #[serde(default)]
    pub dm: bool,
    /// 回复的是哪条消息（第 93-11 项；旧版本不认识这个字段，照常只显示正文）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<ReplyRef>,
    /// 投票 / 小命令的结果（第 98-55 / 98-56 项）。旧版本不认识，只显示 text 里的文字说明
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub special: Option<Special>,
    /// 只发给这个语音频道里的人（第 110-C-16 条）；没有 = 发给服务器上所有人。旧版本不认识，照常显示在一起
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ch: Option<u32>,
}

/// 特殊消息（第 98-55 / 98-56 项）
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "k")]
pub enum Special {
    /// 投票：2～[`POLL_MAX_OPTIONS`] 个选项，multi = 可多选
    Poll {
        question: String,
        options: Vec<String>,
        #[serde(default)]
        multi: bool,
    },
    /// 小命令的结果：cmd = roll / coin / pick；spec = 参数（「2d6」「1-100」）；result = 结果（数字、heads / tails、选中的那一项）
    Cmd { cmd: String, spec: String, result: String },
}

pub const POLL_MAX_OPTIONS: usize = 10;
pub const POLL_QUESTION_MAX: usize = 200;
pub const POLL_OPTION_MAX: usize = 60;

impl Special {
    /// 收到后清理：长度、个数；认不出的返回 None（当普通消息显示）
    pub fn sanitized(self) -> Option<Self> {
        let clean = |s: &str, n: usize| s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(n).collect::<String>().trim().to_string();
        match self {
            Special::Poll { question, options, multi } => {
                let options: Vec<String> = options.iter().take(POLL_MAX_OPTIONS).map(|o| clean(o, POLL_OPTION_MAX)).filter(|o| !o.is_empty()).collect();
                let question = clean(&question, POLL_QUESTION_MAX);
                (options.len() >= 2 && !question.is_empty()).then_some(Special::Poll { question, options, multi })
            }
            Special::Cmd { cmd, spec, result } => {
                ["roll", "coin", "pick"].contains(&cmd.as_str()).then(|| Special::Cmd { cmd, spec: clean(&spec, 40), result: clean(&result, 60) })
            }
        }
    }
}

/// 被回复的消息：(发送者, 编号) + 显示用的名字和开头几个字
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct ReplyRef {
    pub from: u32,
    pub id: u64,
    pub name: String,
    pub text: String,
}

/// 引用里最多带几个字
pub const REPLY_SNIPPET: usize = 40;

impl ReplyRef {
    /// 收到的引用：名字最多 32 个字、正文最多 REPLY_SNIPPET 个字，去掉换行等控制字符
    pub fn sanitized(self) -> Self {
        let clean = |s: &str, n: usize| s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(n).collect::<String>();
        Self { from: self.from, id: self.id, name: clean(&self.name, 32), text: clean(&self.text, REPLY_SNIPPET) }
    }
}

/// 撤回 / 已读（第 93-10 / 93-15 项）
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "t")]
pub enum MsgCtl {
    /// 发送者撤回自己的消息 (我, id)
    Recall {
        id: u64,
        #[serde(default)]
        dm: bool,
    },
    /// 你发给我的消息（频道 / 私聊里），编号不超过 upto 的我都看过了
    Read {
        upto: u64,
        #[serde(default)]
        dm: bool,
        /// 看的是哪里：[`READ_ALL`] = 大家，其他 = 那个语音频道；没有 = 旧版本（两处在一起显示，都算看过）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ch: Option<u32>,
    },
    /// 发送者改了自己的消息 (我, id)，显示「已编辑」（第 98-43 项）。只发给公告过 [`FEATURE_MSG3`] 的人
    Edit {
        id: u64,
        text: String,
        #[serde(default)]
        dm: bool,
    },
    /// 我在 (from, id) 这个投票里选了哪几项（选项序号；空 = 撤回我的票），第 98-55 项
    Vote {
        from: u32,
        id: u64,
        choices: Vec<u8>,
        #[serde(default)]
        dm: bool,
    },
    /// 发起人结束自己的投票 (我, id)
    PollClose {
        id: u64,
        #[serde(default)]
        dm: bool,
    },
}

/// [`MsgCtl::Read`] 的 ch：看的是「大家」（频道编号从 1 开始）
pub const READ_ALL: u32 = 0;

impl MsgCtl {
    /// 私聊里的
    pub fn is_dm(&self) -> bool {
        match self {
            MsgCtl::Recall { dm, .. } | MsgCtl::Read { dm, .. } | MsgCtl::Edit { dm, .. } | MsgCtl::Vote { dm, .. } | MsgCtl::PollClose { dm, .. } => *dm,
        }
    }
    /// 对方要认识什么能力才发
    pub fn feature(&self) -> &'static str {
        match self {
            MsgCtl::Recall { .. } | MsgCtl::Read { .. } => FEATURE_MSG2,
            _ => FEATURE_MSG3,
        }
    }
}

/// 对某条消息的表情回应：on = 加上 / 取消
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct React {
    /// 被回应的消息：(发送者, 编号)
    pub from: u32,
    pub id: u64,
    pub emoji: String,
    pub on: bool,
    #[serde(default)]
    pub dm: bool,
}

/// 可以用的回应表情（收到别的就忽略，防止塞进奇怪的长字符串）
pub const REACTIONS: [&str; 6] = ["👍", "😂", "❤", "😮", "😢", "👎"];

const CTX_EK: &[u8] = b"voc e2e ek v1";
const CTX_PAIR: &[u8] = b"voc e2e pair v1";

pub fn b64(b: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD_NO_PAD.encode(b)
}

pub fn unb64(s: &str) -> Option<Vec<u8>> {
    if s.len() > 64 * 1024 {
        return None;
    }
    base64::engine::general_purpose::STANDARD_NO_PAD.decode(s).ok()
}

// ------------------------------------------------------------ 身份

pub struct Identity {
    sk: SigningKey<MlDsa65>,
    pub public: Vec<u8>,
}

impl Identity {
    pub fn generate() -> Self {
        Self::from_seed(&crate::auth::random_bytes::<32>())
    }

    pub fn from_seed(seed: &[u8; 32]) -> Self {
        let sk = SigningKey::<MlDsa65>::from_seed(&(*seed).into());
        let public = sk.verifying_key().encode().to_vec();
        Self { sk, public }
    }

    /// 32 字节种子（保存在本机配置里）
    pub fn seed(&self) -> [u8; 32] {
        let s = self.sk.to_bytes();
        s.as_slice().try_into().expect("seed is 32 bytes")
    }

    fn sign(&self, ctx: &[u8], msg: &[u8]) -> Vec<u8> {
        let mut m = ctx.to_vec();
        m.push(0);
        m.extend_from_slice(msg);
        self.sk.sign(&m).to_bytes().to_vec()
    }

    /// 对「昵称 | 会话公钥」签名
    pub fn sign_ek(&self, name: &str, ek: &[u8]) -> Vec<u8> {
        self.sign(CTX_EK, &name_ek_msg(name, ek))
    }

    /// 对「对方会话公钥 | 封装密文」签名
    pub fn sign_pair(&self, peer_ek: &[u8], ct: &[u8]) -> Vec<u8> {
        let mut m = peer_ek.to_vec();
        m.extend_from_slice(ct);
        self.sign(CTX_PAIR, &m)
    }
}

fn name_ek_msg(name: &str, ek: &[u8]) -> Vec<u8> {
    let mut m = (name.len() as u32).to_le_bytes().to_vec();
    m.extend_from_slice(name.as_bytes());
    m.extend_from_slice(ek);
    m
}

fn verify(idk: &[u8], ctx: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    let Ok(arr) = ml_dsa::EncodedVerifyingKey::<MlDsa65>::try_from(idk) else { return false };
    let vk = VerifyingKey::<MlDsa65>::decode(&arr);
    let Ok(sig) = ml_dsa::Signature::<MlDsa65>::try_from(sig) else { return false };
    let mut m = ctx.to_vec();
    m.push(0);
    m.extend_from_slice(msg);
    vk.verify(&m, &sig).is_ok()
}

pub fn verify_ek(idk: &[u8], name: &str, ek: &[u8], sig: &[u8]) -> bool {
    ek.len() == EK_LEN && verify(idk, CTX_EK, &name_ek_msg(name, ek), sig)
}

pub fn verify_pair(idk: &[u8], my_ek: &[u8], ct: &[u8], sig: &[u8]) -> bool {
    let mut m = my_ek.to_vec();
    m.extend_from_slice(ct);
    ct.len() == CT_LEN && verify(idk, CTX_PAIR, &m, sig)
}

/// 身份指纹（用于记住身份）
pub fn fingerprint(idk: &[u8]) -> String {
    let h = Sha256::digest([b"voc idk fp\0".as_slice(), idk].concat());
    crate::auth::to_hex(&h[..16])
}

/// 安全码：30 位数字，分 6 组。双方当面/电话对一下，一致就说明没有中间人。
pub fn safety_code(idk: &[u8]) -> String {
    let h = Sha256::digest([b"voc safety code\0".as_slice(), idk].concat());
    (0..6)
        .map(|i| {
            let v = u32::from_le_bytes(h[i * 4..i * 4 + 4].try_into().unwrap()) % 100_000;
            format!("{v:05}")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// ------------------------------------------------------------ 成对信封

/// 用成对密钥加密一个信封（随机 nonce）
pub fn seal_blob(key: &[u8; 32], kind: u8, data: &[u8]) -> Vec<u8> {
    let nonce = crate::auth::random_bytes::<12>();
    let mut pt = vec![kind];
    pt.extend_from_slice(data);
    let ct = ChaCha20Poly1305::new(key.into()).encrypt(&Nonce::from(nonce), pt.as_slice()).expect("enc");
    let mut out = nonce.to_vec();
    out.extend_from_slice(&ct);
    out
}

pub fn open_blob(key: &[u8; 32], blob: &[u8]) -> Option<(u8, Vec<u8>)> {
    if blob.len() < 12 + 16 + 1 {
        return None;
    }
    let nonce: [u8; 12] = blob[..12].try_into().ok()?;
    let pt = ChaCha20Poly1305::new(key.into()).decrypt(&Nonce::from(nonce), &blob[12..]).ok()?;
    Some((pt[0], pt[1..].to_vec()))
}

// ------------------------------------------------------------ 语音发送者密钥

fn frame_nonce(epoch: u16, ctr: u32) -> Nonce {
    let mut n = [0u8; 12];
    n[..2].copy_from_slice(&epoch.to_le_bytes());
    n[2..6].copy_from_slice(&ctr.to_le_bytes());
    Nonce::from(n)
}

/// 视频用的密钥由语音密钥派生（独立的密钥和计数器，和语音互不影响）
fn video_key(key: &[u8; 32]) -> ChaCha20Poly1305 {
    let mut out = [0u8; 32];
    hkdf::Hkdf::<Sha256>::new(None, key).expand(b"voc video v1", &mut out).expect("hkdf");
    ChaCha20Poly1305::new((&out).into())
}

/// 伴奏 / 屏幕共享声音：各自从语音密钥派生独立的密钥和计数器（不打乱语音的帧序号）
pub const STREAM_MUSIC: u8 = 0;
pub const STREAM_SHARE: u8 = 1;
/// 屏幕共享的鼠标位置
pub const STREAM_CURSOR: u8 = 2;
const STREAMS: usize = 3;

fn stream_key(key: &[u8; 32], stream: u8) -> ChaCha20Poly1305 {
    let label: &[u8] = match stream {
        STREAM_MUSIC => b"voc music v1",
        STREAM_SHARE => b"voc share-audio v1",
        _ => b"voc cursor v1",
    };
    let mut out = [0u8; 32];
    hkdf::Hkdf::<Sha256>::new(None, key).expand(label, &mut out).expect("hkdf");
    ChaCha20Poly1305::new((&out).into())
}

fn stream_aad(sender_id: u32, stream: u8) -> [u8; 6] {
    let mut a = [b'S'; 6];
    a[..4].copy_from_slice(&sender_id.to_le_bytes());
    a[5] = stream;
    a
}

/// 64 帧防重放窗口：先检查（不更新）
fn replay_seen(max: Option<u32>, window: u64, ctr: u32) -> bool {
    matches!(max, Some(m) if ctr <= m && (m - ctr >= 64 || window & (1u64 << (m - ctr)) != 0))
}

/// 解密成功后记下这个计数器
fn replay_mark(max: &mut Option<u32>, window: &mut u64, ctr: u32) {
    match *max {
        Some(m) if ctr <= m => *window |= 1u64 << (m - ctr),
        Some(m) => {
            let shift = ctr - m;
            *window = if shift >= 64 { 0 } else { *window << shift } | 1;
            *max = Some(ctr);
        }
        None => {
            *max = Some(ctr);
            *window = 1;
        }
    }
}

fn video_aad(sender_id: u32) -> [u8; 5] {
    let mut a = [b'V'; 5];
    a[..4].copy_from_slice(&sender_id.to_le_bytes());
    a
}

/// 自己的语音 / 视频密钥
pub struct SenderKey {
    pub epoch: u16,
    pub key: [u8; 32],
    ctr: u32,
    aead: ChaCha20Poly1305,
    video_ctr: u32,
    video_aead: ChaCha20Poly1305,
    stream_ctr: [u32; STREAMS],
    stream_aead: [ChaCha20Poly1305; STREAMS],
}

impl SenderKey {
    pub fn new(epoch: u16) -> Self {
        let key = crate::auth::random_bytes::<32>();
        Self {
            epoch,
            key,
            ctr: 0,
            aead: ChaCha20Poly1305::new((&key).into()),
            video_ctr: 0,
            video_aead: video_key(&key),
            stream_ctr: [0; STREAMS],
            stream_aead: [stream_key(&key, STREAM_MUSIC), stream_key(&key, STREAM_SHARE), stream_key(&key, STREAM_CURSOR)],
        }
    }

    /// 加密一帧伴奏 / 共享声音：epoch(2) | ctr(4) | AEAD
    pub fn encrypt_stream(&mut self, sender_id: u32, stream: u8, frame: &[u8]) -> Vec<u8> {
        let i = (stream as usize).min(STREAMS - 1);
        let ctr = self.stream_ctr[i];
        self.stream_ctr[i] = ctr.wrapping_add(1);
        let ct = self.stream_aead[i]
            .encrypt(&frame_nonce(self.epoch, ctr), Payload { msg: frame, aad: &stream_aad(sender_id, stream) })
            .expect("enc");
        let mut out = self.epoch.to_le_bytes().to_vec();
        out.extend_from_slice(&ctr.to_le_bytes());
        out.extend_from_slice(&ct);
        out
    }

    /// 加密一整帧视频（加密后再分片）：epoch(2) | ctr(4) | AEAD
    pub fn encrypt_video(&mut self, sender_id: u32, frame: &[u8]) -> Vec<u8> {
        let ctr = self.video_ctr;
        self.video_ctr = self.video_ctr.wrapping_add(1);
        let ct = self
            .video_aead
            .encrypt(&frame_nonce(self.epoch, ctr), Payload { msg: frame, aad: &video_aad(sender_id) })
            .expect("enc");
        let mut out = self.epoch.to_le_bytes().to_vec();
        out.extend_from_slice(&ctr.to_le_bytes());
        out.extend_from_slice(&ct);
        out
    }

    /// 发给别人的密钥内容：epoch | key
    pub fn export(&self) -> Vec<u8> {
        let mut v = self.epoch.to_le_bytes().to_vec();
        v.extend_from_slice(&self.key);
        v
    }

    /// 加密一帧：epoch(2) | ctr(4) | AEAD(帧, aad = 发送者 id)
    pub fn encrypt(&mut self, sender_id: u32, frame: &[u8]) -> Vec<u8> {
        let ctr = self.ctr;
        self.ctr = self.ctr.wrapping_add(1);
        let ct = self
            .aead
            .encrypt(&frame_nonce(self.epoch, ctr), Payload { msg: frame, aad: &sender_id.to_le_bytes() })
            .expect("enc");
        let mut out = self.epoch.to_le_bytes().to_vec();
        out.extend_from_slice(&ctr.to_le_bytes());
        out.extend_from_slice(&ct);
        out
    }

    /// 计数器快用完时应换密钥（20 ms 一帧，2^31 帧约 1.4 年，实际不会触发）
    pub fn exhausted(&self) -> bool {
        self.ctr > u32::MAX / 2
    }
}

struct EpochKey {
    aead: ChaCha20Poly1305,
    max: Option<u32>,
    window: u64,
    video_aead: ChaCha20Poly1305,
    video_max: Option<u32>,
    stream_aead: [ChaCha20Poly1305; STREAMS],
    stream_max: [Option<u32>; STREAMS],
    stream_window: [u64; STREAMS],
}

/// 某个发送者的语音密钥（保留最近几个 epoch，换密钥时在途的包也能解）
#[derive(Default)]
pub struct ReceiverKeys {
    epochs: Vec<(u16, EpochKey)>,
}

impl ReceiverKeys {
    pub fn install(&mut self, exported: &[u8]) -> bool {
        if exported.len() != 34 {
            return false;
        }
        let epoch = u16::from_le_bytes([exported[0], exported[1]]);
        let key: [u8; 32] = exported[2..].try_into().unwrap();
        self.epochs.retain(|(e, _)| *e != epoch);
        self.epochs.push((
            epoch,
            EpochKey {
                aead: ChaCha20Poly1305::new((&key).into()),
                max: None,
                window: 0,
                video_aead: video_key(&key),
                video_max: None,
                stream_aead: [stream_key(&key, STREAM_MUSIC), stream_key(&key, STREAM_SHARE), stream_key(&key, STREAM_CURSOR)],
                stream_max: [None; STREAMS],
                stream_window: [0; STREAMS],
            },
        ));
        if self.epochs.len() > 3 {
            self.epochs.remove(0);
        }
        true
    }

    pub fn has_any(&self) -> bool {
        !self.epochs.is_empty()
    }

    /// 解密一帧，返回 (帧计数器, Opus 数据)。重放/篡改/未知密钥返回 None。
    pub fn decrypt(&mut self, sender_id: u32, blob: &[u8]) -> Option<(u32, Vec<u8>)> {
        if blob.len() < 6 + 16 {
            return None;
        }
        let epoch = u16::from_le_bytes([blob[0], blob[1]]);
        let ctr = u32::from_le_bytes(blob[2..6].try_into().ok()?);
        let (_, k) = self.epochs.iter_mut().find(|(e, _)| *e == epoch)?;
        // 防重放（恶意服务器可能重放旧包）
        if let Some(m) = k.max {
            if ctr <= m && (m - ctr >= 64 || k.window & (1u64 << (m - ctr)) != 0) {
                return None;
            }
        }
        let pt = k
            .aead
            .decrypt(&frame_nonce(epoch, ctr), Payload { msg: &blob[6..], aad: &sender_id.to_le_bytes() })
            .ok()?;
        match k.max {
            Some(m) if ctr <= m => k.window |= 1u64 << (m - ctr),
            Some(m) => {
                let shift = ctr - m;
                k.window = if shift >= 64 { 0 } else { k.window << shift } | 1;
                k.max = Some(ctr);
            }
            None => {
                k.max = Some(ctr);
                k.window = 1;
            }
        }
        Some((ctr, pt))
    }
}

impl ReceiverKeys {
    /// 解密一帧伴奏 / 共享声音，返回 (该流自己的帧计数器, Opus)。重放/篡改返回 None。
    pub fn decrypt_stream(&mut self, sender_id: u32, stream: u8, blob: &[u8]) -> Option<(u32, Vec<u8>)> {
        if blob.len() < 6 + 16 || stream as usize >= STREAMS {
            return None;
        }
        let i = stream as usize;
        let epoch = u16::from_le_bytes([blob[0], blob[1]]);
        let ctr = u32::from_le_bytes(blob[2..6].try_into().ok()?);
        let (_, k) = self.epochs.iter_mut().find(|(e, _)| *e == epoch)?;
        if replay_seen(k.stream_max[i], k.stream_window[i], ctr) {
            return None;
        }
        let pt = k.stream_aead[i]
            .decrypt(&frame_nonce(epoch, ctr), Payload { msg: &blob[6..], aad: &stream_aad(sender_id, stream) })
            .ok()?;
        replay_mark(&mut k.stream_max[i], &mut k.stream_window[i], ctr);
        Some((ctr, pt))
    }

    /// 解密一整帧视频。帧计数器必须递增（旧帧 / 重放直接丢弃——视频只要最新的）。
    pub fn decrypt_video(&mut self, sender_id: u32, blob: &[u8]) -> Option<Vec<u8>> {
        if blob.len() < 6 + 16 {
            return None;
        }
        let epoch = u16::from_le_bytes([blob[0], blob[1]]);
        let ctr = u32::from_le_bytes(blob[2..6].try_into().ok()?);
        let (_, k) = self.epochs.iter_mut().find(|(e, _)| *e == epoch)?;
        if k.video_max.is_some_and(|m| ctr <= m) {
            return None;
        }
        let pt = k
            .video_aead
            .decrypt(&frame_nonce(epoch, ctr), Payload { msg: &blob[6..], aad: &video_aad(sender_id) })
            .ok()?;
        k.video_max = Some(ctr);
        Some(pt)
    }
}

/// 所有发送者的语音密钥
#[derive(Default)]
pub struct ReceiverKeyring {
    pub by_sender: HashMap<u32, ReceiverKeys>,
}

#[cfg(test)]
mod tests {
    #[test]
    fn chat2_reply_is_backward_compatible() {
        // 旧格式（没有 reply）能解；没有回复时不写 reply 字段（旧版本收到的和以前一样）
        let old: super::Chat2 = serde_json::from_str(r#"{"id":5,"text":"hi"}"#).unwrap();
        assert_eq!(old.reply, None);
        assert!(!serde_json::to_string(&old).unwrap().contains("reply"));
        // 带回复的新格式，旧版本的结构（这里用一个只有 id / text / dm 的）也能解（多出的字段忽略）
        #[derive(serde::Deserialize)]
        struct OldChat2 {
            id: u64,
            text: String,
        }
        let new = super::Chat2 {
            id: 6,
            text: "ok".into(),
            dm: true,
            reply: Some(super::ReplyRef { from: 2, id: 5, name: "a\nb".into(), text: "x".repeat(100) }),
            special: None,
            ch: Some(3),
        };
        let json = serde_json::to_string(&new).unwrap();
        let o: OldChat2 = serde_json::from_str(&json).unwrap();
        assert_eq!((o.id, o.text.as_str()), (6, "ok"));
        let back: super::Chat2 = serde_json::from_str(&json).unwrap();
        assert_eq!((back.ch, old.ch), (Some(3), None), "只发给本频道的标记；旧消息没有");
        let r = back.reply.unwrap().sanitized();
        assert_eq!(r.name, "a b");
        assert_eq!(r.text.chars().count(), super::REPLY_SNIPPET);
    }

    /// 投票 / 小命令：旧版本只看到 text；清理掉超长和不认识的（第 98-55 / 56 项）
    #[test]
    fn special_messages_sanitize_and_fall_back() {
        let poll = super::Special::Poll { question: "今晚\n打哪个图".into(), options: vec!["A".into(), " ".into(), "B".into()], multi: true };
        let msg = super::Chat2 { id: 1, text: "📊 投票".into(), dm: false, reply: None, special: Some(poll), ch: None };
        let json = serde_json::to_string(&msg).unwrap();
        #[derive(serde::Deserialize)]
        struct Old {
            text: String,
        }
        assert_eq!(serde_json::from_str::<Old>(&json).unwrap().text, "📊 投票");
        let back: super::Chat2 = serde_json::from_str(&json).unwrap();
        match back.special.unwrap().sanitized().unwrap() {
            super::Special::Poll { question, options, multi } => {
                assert_eq!(question, "今晚 打哪个图");
                assert_eq!(options, vec!["A", "B"]);
                assert!(multi);
            }
            _ => panic!(),
        }
        let one = super::Special::Poll { question: "q".into(), options: vec!["only".into()], multi: false };
        assert!(one.sanitized().is_none(), "a poll needs two options");
        assert!(super::Special::Cmd { cmd: "rm".into(), spec: String::new(), result: String::new() }.sanitized().is_none());
        for c in [super::MsgCtl::Edit { id: 3, text: "x".into(), dm: true }, super::MsgCtl::Vote { from: 2, id: 3, choices: vec![1], dm: false }, super::MsgCtl::PollClose { id: 3, dm: false }] {
            let j = serde_json::to_string(&c).unwrap();
            assert_eq!(serde_json::from_str::<super::MsgCtl>(&j).unwrap(), c);
            assert_eq!(c.feature(), super::FEATURE_MSG3);
        }
    }

    #[test]
    fn msg_ctl_json() {
        for c in [super::MsgCtl::Recall { id: 7, dm: true }, super::MsgCtl::Read { upto: 9, dm: false, ch: Some(3) }] {
            let j = serde_json::to_string(&c).unwrap();
            assert_eq!(serde_json::from_str::<super::MsgCtl>(&j).unwrap(), c);
        }
        assert_eq!(serde_json::from_str::<super::MsgCtl>(r#"{"t":"Read","upto":3}"#).unwrap(), super::MsgCtl::Read { upto: 3, dm: false, ch: None });
    }
    use super::*;

    #[test]
    fn identity_signatures() {
        let id = Identity::generate();
        assert_eq!(id.public.len(), IDK_LEN);
        let again = Identity::from_seed(&id.seed());
        assert_eq!(again.public, id.public);

        let ek = vec![7u8; EK_LEN];
        let sig = id.sign_ek("小明", &ek);
        assert_eq!(sig.len(), SIG_LEN);
        assert!(verify_ek(&id.public, "小明", &ek, &sig));
        // 服务器改名、换公钥、换身份都会验签失败
        assert!(!verify_ek(&id.public, "小红", &ek, &sig));
        assert!(!verify_ek(&id.public, "小明", &vec![8u8; EK_LEN], &sig));
        assert!(!verify_ek(&Identity::generate().public, "小明", &ek, &sig));

        let ct = vec![1u8; CT_LEN];
        let ps = id.sign_pair(&ek, &ct);
        assert!(verify_pair(&id.public, &ek, &ct, &ps));
        assert!(!verify_pair(&id.public, &vec![0u8; EK_LEN], &ct, &ps));
    }

    #[test]
    fn safety_codes() {
        let a = Identity::generate();
        let c = safety_code(&a.public);
        assert_eq!(c.len(), 35);
        assert_eq!(c, safety_code(&a.public));
        assert_ne!(c, safety_code(&Identity::generate().public));
    }

    #[test]
    fn blobs() {
        let k = [9u8; 32];
        let b = seal_blob(&k, BLOB_CHAT, "你好".as_bytes());
        assert_eq!(open_blob(&k, &b), Some((BLOB_CHAT, "你好".as_bytes().to_vec())));
        assert!(open_blob(&[8u8; 32], &b).is_none());
    }

    #[test]
    fn sender_key_frames() {
        let mut sk = SenderKey::new(3);
        let mut rk = ReceiverKeys::default();
        assert!(rk.install(&sk.export()));
        let f0 = sk.encrypt(42, b"opus-0");
        let f1 = sk.encrypt(42, b"opus-1");
        assert!(!f0.windows(6).any(|w| w == b"opus-0"), "frame must be encrypted");
        assert_eq!(rk.decrypt(42, &f1), Some((1, b"opus-1".to_vec())));
        assert_eq!(rk.decrypt(42, &f0), Some((0, b"opus-0".to_vec()))); // 乱序
        assert!(rk.decrypt(42, &f0).is_none()); // 重放
        assert!(rk.decrypt(43, &sk.encrypt(42, b"x")).is_none()); // 冒充别的发送者
        // 换密钥后旧 epoch 仍可解在途包，新 epoch 也能解
        let mut sk2 = SenderKey::new(4);
        rk.install(&sk2.export());
        assert!(rk.decrypt(42, &sk.encrypt(42, b"late")).is_some());
        assert!(rk.decrypt(42, &sk2.encrypt(42, b"new")).is_some());
        // 没有密钥的人解不开
        assert!(ReceiverKeys::default().decrypt(42, &sk2.encrypt(42, b"y")).is_none());
    }

    #[test]
    fn video_frames() {
        let mut sk = SenderKey::new(1);
        let mut rk = ReceiverKeys::default();
        rk.install(&sk.export());
        let v0 = sk.encrypt_video(5, b"h264-key-frame");
        let v1 = sk.encrypt_video(5, b"h264-p-frame");
        // 视频和语音的计数器互不影响
        let a0 = sk.encrypt(5, b"audio");
        assert_eq!(rk.decrypt(5, &a0).map(|x| x.1), Some(b"audio".to_vec()));
        assert_eq!(rk.decrypt_video(5, &v0), Some(b"h264-key-frame".to_vec()));
        assert_eq!(rk.decrypt_video(5, &v1), Some(b"h264-p-frame".to_vec()));
        assert!(rk.decrypt_video(5, &v1).is_none(), "replay");
        assert!(rk.decrypt_video(6, &sk.encrypt_video(5, b"x")).is_none(), "wrong sender");
        // 视频密文不能当语音解
        assert!(rk.decrypt(5, &sk.encrypt_video(5, b"y")).is_none());
    }

    #[test]
    fn music_and_share_streams_are_independent() {
        let mut sk = SenderKey::new(3);
        let mut rk = ReceiverKeys::default();
        assert!(rk.install(&sk.export()));
        let v0 = sk.encrypt(7, b"voice-0");
        let m0 = sk.encrypt_stream(7, STREAM_MUSIC, b"music-0");
        let m1 = sk.encrypt_stream(7, STREAM_MUSIC, b"music-1");
        let s0 = sk.encrypt_stream(7, STREAM_SHARE, b"share-0");
        let v1 = sk.encrypt(7, b"voice-1");
        // 语音计数器不受伴奏影响：0, 1 连续
        assert_eq!(rk.decrypt(7, &v0).unwrap().0, 0);
        assert_eq!(rk.decrypt(7, &v1).unwrap().0, 1);
        // 伴奏、共享声音各自从 0 数
        assert_eq!(rk.decrypt_stream(7, STREAM_MUSIC, &m0), Some((0, b"music-0".to_vec())));
        assert_eq!(rk.decrypt_stream(7, STREAM_MUSIC, &m1), Some((1, b"music-1".to_vec())));
        assert_eq!(rk.decrypt_stream(7, STREAM_SHARE, &s0), Some((0, b"share-0".to_vec())));
        // 重放、换流、换发送者、当语音解都不行
        assert!(rk.decrypt_stream(7, STREAM_MUSIC, &m0).is_none(), "replay");
        assert!(rk.decrypt_stream(7, STREAM_SHARE, &m1).is_none(), "wrong stream");
        assert!(rk.decrypt_stream(8, STREAM_MUSIC, &m1).is_none(), "wrong sender");
        assert!(rk.decrypt(7, &m1).is_none(), "music is not voice");
    }
}


/// 画笔标注的一段（第 98-61 项）：坐标按共享画面的比例（0～65535 对应左到右 / 上到下）
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Annot {
    /// 画在谁的共享上（共享者的编号）
    #[serde(rename = "o")]
    pub share: u32,
    /// 这一笔的编号（同一个人的同一笔分几段发）
    #[serde(rename = "s")]
    pub stroke: u32,
    /// 0 画笔、1 箭头、2 激光笔（几秒后淡出）
    #[serde(rename = "t", default)]
    pub tool: u8,
    /// 颜色编号（同名字颜色的 12 种）
    #[serde(rename = "c", default)]
    pub color: u8,
    /// 这一段的点
    #[serde(rename = "p", default)]
    pub points: Vec<[u16; 2]>,
    /// 清除这个人画的全部
    #[serde(rename = "x", default, skip_serializing_if = "std::ops::Not::not")]
    pub clear: bool,
}

impl Annot {
    /// 收到后清理：点数上限、工具和颜色范围
    pub fn sanitized(mut self) -> Self {
        self.points.truncate(256);
        if self.tool > 2 {
            self.tool = 0;
        }
        self.color %= NAME_COLORS;
        self
    }
}


/// 远程控制（第 98-62 项）
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "k")]
pub enum Rc {
    /// 观看者 → 共享者：请求控制（keyboard = 也要键盘）
    Request {
        #[serde(default)]
        keyboard: bool,
    },
    /// 共享者 → 请求的人：同意（keyboard = 键盘也给）
    Grant {
        #[serde(default)]
        keyboard: bool,
    },
    /// 共享者 → 请求的人：拒绝（或 30 秒没人点）
    Deny,
    /// 任何一方：结束控制
    Stop,
    /// 控制者 → 共享者：一批输入。seq 只增不减（防重放）
    Input { seq: u64, ev: Vec<RcEv> },
}

/// 一个输入事件。坐标按共享画面的比例 0～65535
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(tag = "t")]
pub enum RcEv {
    #[serde(rename = "m")]
    Move { x: u16, y: u16 },
    /// 0 左键、1 右键、2 中键
    #[serde(rename = "b")]
    Button { b: u8, down: bool },
    /// 滚轮：一格 = 120
    #[serde(rename = "w")]
    Wheel { dx: i16, dy: i16 },
    /// Windows 虚拟键码
    #[serde(rename = "k")]
    Key { vk: u16, down: bool },
}

/// 一批里最多多少个事件
pub const RC_MAX_EVENTS: usize = 64;
