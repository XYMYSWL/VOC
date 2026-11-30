//! 文件传输（第 92 项）：只走两个人之间的 P2P 直连，不经过服务器，服务器上不留任何东西。
//!
//! - 请求、接收、拒绝、取消、结果：JSON [`FileCtl`]，放在端到端信封（`e2e::BLOB_FILE`，成对密钥加密）里经服务器转交；
//!   服务器只是把密文转给对方，不存、看不到文件名和大小。
//! - 文件内容：`udp::FILE` 包，只在已打通的直连上发，外层用两人之间的成对密钥加密（和直连语音一样）。
//!   - DATA（发送方 → 接收方）：`DATA | id u64 | seq u32 | ts u32 | 数据（最多 CHUNK 字节）`
//!   - ACK（接收方 → 发送方）：`ACK | id u64 | cum u32 | echo_ts u32 | got u32 | 位图`
//!     cum = 从 0 起连续收到了多少块（第 cum 块还没到）；位图第 i 位 = 第 cum + 1 + i 块收到了；
//!     echo_ts = 最近收到的那块 DATA 带的 ts（发送方据此算往返时间）；got = 一共收到多少块（不重复）。
//! - 完整性：发送方先算整个文件的 SHA-256 放在请求里，接收方收完后自己算一遍对上了才算成功。

use serde::{Deserialize, Serialize};

/// 单个文件最大 500 MB（用户定）
pub const MAX_FILE_BYTES: u64 = 500 * 1024 * 1024;
/// 每块数据大小（加上包头和外层加密后约 1150 字节，和画面分片差不多大，一般的线路都走得过）
pub const CHUNK: usize = 1072;
/// 接收方位图最多覆盖多少块（发送方在 cum 之后最多发这么远）
pub const WINDOW: u32 = 4096;
pub const DATA: u8 = 1;
pub const ACK: u8 = 2;
const DATA_HDR: usize = 1 + 8 + 4 + 4;
const ACK_HDR: usize = 1 + 8 + 4 + 4 + 4;

/// 经服务器转交（端到端加密）的控制消息
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "t")]
pub enum FileCtl {
    /// 发送方：想发一个文件（sha256 为十六进制）
    Offer { id: u64, name: String, size: u64, sha256: String },
    /// 接收方：已选好保存位置，可以开始发了
    Accept { id: u64 },
    /// 接收方：不收（why：declined 点了拒绝 / timeout 2 分钟没回应 / busy 同时收的太多）
    Reject { id: u64, why: String },
    /// 任意一方：取消（传到一半也可以）；why 写给对方看（可空）
    Cancel { id: u64, #[serde(default)] why: String },
    /// 接收方：收完并核对过了（ok = 校验对上、已保存）
    Done { id: u64, ok: bool },
}

impl FileCtl {
    pub fn id(&self) -> u64 {
        match self {
            FileCtl::Offer { id, .. } | FileCtl::Accept { id } | FileCtl::Reject { id, .. } | FileCtl::Cancel { id, .. } | FileCtl::Done { id, .. } => *id,
        }
    }
}

pub fn chunk_count(size: u64) -> u32 {
    size.div_ceil(CHUNK as u64) as u32
}

pub fn data_packet(id: u64, seq: u32, ts: u32, data: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(DATA_HDR + data.len());
    v.push(DATA);
    v.extend_from_slice(&id.to_le_bytes());
    v.extend_from_slice(&seq.to_le_bytes());
    v.extend_from_slice(&ts.to_le_bytes());
    v.extend_from_slice(data);
    v
}

/// (id, seq, ts, 数据)
pub fn read_data(b: &[u8]) -> Option<(u64, u32, u32, &[u8])> {
    if b.len() <= DATA_HDR || b.len() > DATA_HDR + CHUNK || b[0] != DATA {
        return None;
    }
    let id = u64::from_le_bytes(b[1..9].try_into().ok()?);
    let seq = u32::from_le_bytes(b[9..13].try_into().ok()?);
    let ts = u32::from_le_bytes(b[13..17].try_into().ok()?);
    Some((id, seq, ts, &b[DATA_HDR..]))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ack {
    pub id: u64,
    pub cum: u32,
    pub echo_ts: u32,
    pub got: u32,
    /// 第 i 位 = 第 cum + 1 + i 块收到了
    pub bitmap: Vec<u8>,
}

impl Ack {
    pub fn has(&self, seq: u32) -> bool {
        if seq < self.cum {
            return true;
        }
        if seq == self.cum {
            return false;
        }
        let i = (seq - self.cum - 1) as usize;
        self.bitmap.get(i / 8).is_some_and(|b| b & (1 << (i % 8)) != 0)
    }

    /// 位图覆盖到的最后一块（cum 之后最远收到的那块；没有就是 cum 之前那块）
    pub fn highest(&self) -> Option<u32> {
        for (bi, b) in self.bitmap.iter().enumerate().rev() {
            if *b != 0 {
                let bit = 7 - b.leading_zeros() as usize;
                return Some(self.cum + 1 + (bi * 8 + bit) as u32);
            }
        }
        self.cum.checked_sub(1)
    }
}

pub fn ack_packet(a: &Ack) -> Vec<u8> {
    let mut v = Vec::with_capacity(ACK_HDR + a.bitmap.len());
    v.push(ACK);
    v.extend_from_slice(&a.id.to_le_bytes());
    v.extend_from_slice(&a.cum.to_le_bytes());
    v.extend_from_slice(&a.echo_ts.to_le_bytes());
    v.extend_from_slice(&a.got.to_le_bytes());
    v.extend_from_slice(&a.bitmap);
    v
}

pub fn read_ack(b: &[u8]) -> Option<Ack> {
    if b.len() < ACK_HDR || b.len() > ACK_HDR + (WINDOW as usize).div_ceil(8) || b[0] != ACK {
        return None;
    }
    Some(Ack {
        id: u64::from_le_bytes(b[1..9].try_into().ok()?),
        cum: u32::from_le_bytes(b[9..13].try_into().ok()?),
        echo_ts: u32::from_le_bytes(b[13..17].try_into().ok()?),
        got: u32::from_le_bytes(b[17..21].try_into().ok()?),
        bitmap: b[ACK_HDR..].to_vec(),
    })
}

/// 包里的传输编号（DATA / ACK 都在第 1～8 字节）
pub fn packet_id(b: &[u8]) -> Option<u64> {
    (b.len() >= 9).then(|| u64::from_le_bytes(b[1..9].try_into().unwrap()))
}

/// 对方给的文件名只留最后一段、去掉 Windows 不允许的字符和控制字符，最长 120 个字；空的叫「文件」
pub fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = last
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        .take(120)
        .collect();
    let t = cleaned.trim().trim_end_matches(['.', ' ']).to_string();
    // Windows 保留名（CON、NUL、COM1…）前面加个下划线
    let stem = t.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit());
    if t.is_empty() || t == "." || t == ".." {
        "文件".to_string()
    } else if reserved {
        format!("_{t}")
    } else {
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_and_ack_roundtrip() {
        let d = data_packet(7, 3, 99, &[1, 2, 3]);
        assert_eq!(read_data(&d), Some((7, 3, 99, &[1u8, 2, 3][..])));
        assert_eq!(packet_id(&d), Some(7));
        assert!(read_data(&data_packet(7, 0, 0, &vec![0; CHUNK + 1])).is_none(), "oversized");
        assert!(read_data(&data_packet(7, 0, 0, &[])).is_none(), "empty");
        // cum = 5，收到了 7 和 9
        let a = Ack { id: 7, cum: 5, echo_ts: 1, got: 7, bitmap: vec![0b0000_1010] };
        let b = read_ack(&ack_packet(&a)).unwrap();
        assert_eq!(a, b);
        assert!(b.has(0) && b.has(4) && !b.has(5) && !b.has(6) && b.has(7) && !b.has(8) && b.has(9) && !b.has(10));
        assert_eq!(b.highest(), Some(9));
        assert_eq!(Ack { id: 1, cum: 3, echo_ts: 0, got: 3, bitmap: vec![] }.highest(), Some(2));
        assert_eq!(Ack { id: 1, cum: 0, echo_ts: 0, got: 0, bitmap: vec![0] }.highest(), None);
        assert!(read_ack(&ack_packet(&Ack { id: 1, cum: 0, echo_ts: 0, got: 0, bitmap: vec![0; WINDOW as usize / 8 + 1] })).is_none());
    }

    #[test]
    fn ctl_json() {
        let c = FileCtl::Offer { id: 5, name: "a.zip".into(), size: 10, sha256: "ab".into() };
        let j = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<FileCtl>(&j).unwrap(), c);
        assert_eq!(serde_json::from_str::<FileCtl>(r#"{"t":"Cancel","id":3}"#).unwrap(), FileCtl::Cancel { id: 3, why: String::new() });
        assert_eq!(chunk_count(0), 0);
        assert_eq!(chunk_count(CHUNK as u64), 1);
        assert_eq!(chunk_count(CHUNK as u64 + 1), 2);
        assert!(chunk_count(MAX_FILE_BYTES) < u32::MAX / 2);
    }

    #[test]
    fn names_are_sanitized() {
        assert_eq!(safe_name("..\\..\\Windows\\evil.exe"), "evil.exe");
        assert_eq!(safe_name("/etc/passwd"), "passwd");
        assert_eq!(safe_name("a<b>:c\"|?*.txt"), "abc.txt");
        assert_eq!(safe_name(".."), "文件");
        assert_eq!(safe_name("  "), "文件");
        assert_eq!(safe_name("con.txt"), "_con.txt");
        assert_eq!(safe_name("COM1"), "_COM1");
        assert_eq!(safe_name("comic.txt"), "comic.txt");
        assert_eq!(safe_name("报告.pdf. "), "报告.pdf");
        assert_eq!(safe_name(&"字".repeat(300)).chars().count(), 120);
    }
}
