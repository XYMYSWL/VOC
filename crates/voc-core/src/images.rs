//! 聊天图片的传输：端到端加密分块上传、接收端拼块解密（第 104 项从电脑版拆出来，手机版也用）。
//! 图片只在内存里，不写任何文件；自己的缓冲用完就覆盖清零（阅后即焚）。
//! 解密出来的明文交给创建时给的解码函数：电脑版解成界面贴图，手机版原样交给 Flutter 显示。

use crate::net::Outgoing;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use voc_i18n::tr;
use voc_proto::file::{self, ImageMeta, CHUNK_PLAIN};

/// 上传速度上限（字节 / 秒）：和语音共用 TCP 连接，别把它挤满
const UPLOAD_BPS: f64 = 4.0 * 1024.0 * 1024.0;
/// 接收多久没收完就作废
const RECEIVE_TTL: Duration = Duration::from_secs(120);
/// 同时最多接收几张
const MAX_INCOMING: usize = 6;

/// 覆盖清零
pub fn wipe(v: &mut Vec<u8>) {
    v.fill(0);
    v.clear();
}

/// 新图片的编号和密钥
pub fn new_id_and_key() -> (u64, [u8; 32]) {
    let r = voc_proto::auth::random_bytes::<40>();
    (u64::from_le_bytes(r[..8].try_into().unwrap()), r[8..].try_into().unwrap())
}

/// 后台加密并匀速上传；progress 记录已发出的块数。发完把明文覆盖清零。
pub fn spawn_upload(tx: Sender<Outgoing>, id: u64, key: [u8; 32], mut bytes: Vec<u8>, progress: Arc<AtomicU32>) {
    let _ = std::thread::Builder::new().name("image-upload".into()).spawn(move || {
        let total = file::chunk_count(bytes.len());
        let start = Instant::now();
        let mut sent_bytes = 0usize;
        for (seq, chunk) in bytes.chunks(CHUNK_PLAIN).enumerate() {
            let cipher = file::encrypt_chunk(&key, id, seq as u32, chunk);
            if tx.send(Outgoing::File(file::client_chunk(id, seq as u32, total, &cipher))).is_err() {
                break;
            }
            sent_bytes += chunk.len();
            progress.store(seq as u32 + 1, Ordering::Relaxed);
            // 限速
            let due = Duration::from_secs_f64(sent_bytes as f64 / UPLOAD_BPS);
            if let Some(wait) = due.checked_sub(start.elapsed()) {
                std::thread::sleep(wait);
            }
        }
        wipe(&mut bytes);
    });
}

/// 正在接收的一张图
struct Incoming {
    meta: Option<ImageMeta>,
    /// 密文块
    chunks: Vec<Option<Vec<u8>>>,
    got: u32,
    total: u32,
    last: Instant,
}

/// 接收进度 / 结果（T = 解码函数给的东西）
pub enum ImageEvent<T> {
    Progress { key: (u32, u64), got: u32, total: u32 },
    Ready { key: (u32, u64), image: T },
    Failed { key: (u32, u64), reason: String },
}

/// 把解密好的明文变成要显示的东西（拿走明文，用完自己清零）
pub type Decoder<T> = Arc<dyn Fn(Vec<u8>) -> Result<T, String> + Send + Sync>;

/// 接收端：按 (发送者, 图片 id) 拼块，收齐后在后台解密、解码
pub struct ImageStore<T> {
    incoming: HashMap<(u32, u64), Incoming>,
    done_tx: Sender<ImageEvent<T>>,
    done_rx: Receiver<ImageEvent<T>>,
    decode: Decoder<T>,
}

impl<T: Send + 'static> ImageStore<T> {
    pub fn new(decode: Decoder<T>) -> Self {
        let (done_tx, done_rx) = mpsc::channel();
        Self { incoming: HashMap::new(), done_tx, done_rx, decode }
    }

    fn entry(&mut self, key: (u32, u64), total: u32) -> Option<&mut Incoming> {
        if !self.incoming.contains_key(&key) {
            if self.incoming.len() >= MAX_INCOMING {
                return None;
            }
            self.incoming.insert(
                key,
                Incoming { meta: None, chunks: vec![None; total as usize], got: 0, total, last: Instant::now() },
            );
        }
        let e = self.incoming.get_mut(&key)?;
        (e.total == total).then_some(e)
    }

    /// 收到密钥和信息（端到端信封）
    pub fn on_meta(&mut self, from: u32, meta: ImageMeta) -> Vec<ImageEvent<T>> {
        let key = (from, meta.id);
        let total = meta.chunks;
        let Some(e) = self.entry(key, total) else { return vec![ImageEvent::Failed { key, reason: tr("同时接收的图片太多").into() }] };
        e.meta = Some(meta);
        e.last = Instant::now();
        self.try_finish(key)
    }

    /// 收到一块密文（服务器转来的）
    pub fn on_chunk(&mut self, data: &[u8]) -> Vec<ImageEvent<T>> {
        let Some((from, id, seq, total, cipher)) = file::read_server_chunk(data) else { return Vec::new() };
        let key = (from, id);
        let Some(e) = self.entry(key, total) else { return Vec::new() };
        e.last = Instant::now();
        let slot = &mut e.chunks[seq as usize];
        if slot.is_none() {
            *slot = Some(cipher.to_vec());
            e.got += 1;
        }
        let mut ev = vec![ImageEvent::Progress { key, got: e.got, total: e.total }];
        ev.extend(self.try_finish(key));
        ev
    }

    /// 密钥和所有块都到了：后台解密、解码
    fn try_finish(&mut self, key: (u32, u64)) -> Vec<ImageEvent<T>> {
        let ready = self.incoming.get(&key).is_some_and(|e| e.meta.is_some() && e.got == e.total);
        if !ready {
            return Vec::new();
        }
        let mut e = self.incoming.remove(&key).unwrap();
        let meta = e.meta.take().unwrap();
        let tx = self.done_tx.clone();
        let decode = self.decode.clone();
        let _ = std::thread::Builder::new().name("image-decode".into()).spawn(move || {
            let r = (|| -> Result<T, String> {
                let k: [u8; 32] = voc_proto::e2e::unb64(&meta.key)
                    .and_then(|b| b.try_into().ok())
                    .ok_or(tr("图片密钥格式不对"))?;
                let mut plain = Vec::with_capacity(meta.size as usize);
                for (seq, c) in e.chunks.iter_mut().enumerate() {
                    let mut c = c.take().ok_or(tr("缺块"))?;
                    let p = file::decrypt_chunk(&k, meta.id, seq as u32, &c).ok_or(tr("图片校验失败（可能被篡改）"));
                    wipe(&mut c);
                    let mut p = p?;
                    plain.extend_from_slice(&p);
                    wipe(&mut p);
                }
                if plain.len() != meta.size as usize {
                    wipe(&mut plain);
                    return Err(tr("图片大小不对").into());
                }
                decode(plain)
            })();
            let _ = tx.send(match r {
                Ok(image) => ImageEvent::Ready { key, image },
                Err(reason) => ImageEvent::Failed { key, reason },
            });
        });
        Vec::new()
    }

    /// 后台解码完成的、以及超时的
    pub fn poll(&mut self) -> Vec<ImageEvent<T>> {
        let mut ev: Vec<ImageEvent<T>> = self.done_rx.try_iter().collect();
        let now = Instant::now();
        let stale: Vec<(u32, u64)> =
            self.incoming.iter().filter(|(_, e)| now.duration_since(e.last) > RECEIVE_TTL).map(|(k, _)| *k).collect();
        for key in stale {
            if let Some(mut e) = self.incoming.remove(&key) {
                for c in e.chunks.iter_mut().flatten() {
                    wipe(c);
                }
                ev.push(ImageEvent::Failed { key, reason: tr("接收超时（对方网络太慢或已断开）").into() });
            }
        }
        ev
    }

    /// 关闭 VOC：没收完的也清零
    pub fn wipe_all(&mut self) {
        for e in self.incoming.values_mut() {
            for c in e.chunks.iter_mut().flatten() {
                wipe(c);
            }
        }
        self.incoming.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> ImageStore<Vec<u8>> {
        ImageStore::new(Arc::new(Ok))
    }

    /// 发送端加密分块 → 服务器格式 → 接收端拼块、解密（块乱序、密钥后到也行）
    #[test]
    fn roundtrip_through_store() {
        let data: Vec<u8> = (0..100_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let (id, key) = new_id_and_key();
        let total = file::chunk_count(data.len());
        let meta = ImageMeta { id, key: voc_proto::e2e::b64(&key), size: data.len() as u32, chunks: total, mime: "image/png".into(), width: 1, height: 1 };
        let mut st = store();
        let mut wire: Vec<Vec<u8>> = data
            .chunks(CHUNK_PLAIN)
            .enumerate()
            .map(|(s, p)| file::server_chunk(9, &file::client_chunk(id, s as u32, total, &file::encrypt_chunk(&key, id, s as u32, p))))
            .collect();
        wire.reverse();
        for w in &wire {
            st.on_chunk(w);
        }
        st.on_meta(9, meta);
        let t = Instant::now();
        loop {
            if let Some(ImageEvent::Ready { key: k, image }) = st.poll().into_iter().find(|e| matches!(e, ImageEvent::Ready { .. })) {
                assert_eq!(k, (9, id));
                assert_eq!(image, data);
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(5), "did not finish");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn tampered_chunk_is_rejected() {
        let data = vec![1u8; 500];
        let (id, key) = new_id_and_key();
        let mut st = store();
        let mut c = file::encrypt_chunk(&key, id, 0, &data);
        c[3] ^= 0xff;
        st.on_chunk(&file::server_chunk(5, &file::client_chunk(id, 0, 1, &c)));
        st.on_meta(5, ImageMeta { id, key: voc_proto::e2e::b64(&key), size: 500, chunks: 1, mime: "image/png".into(), width: 1, height: 1 });
        let t = Instant::now();
        loop {
            if let Some(ImageEvent::Failed { reason, .. }) = st.poll().into_iter().next() {
                assert!(reason.contains("篡改"), "{reason}");
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn wipe_zeroes_buffer() {
        let mut v = vec![7u8; 100];
        let p = v.as_ptr();
        wipe(&mut v);
        assert!(v.is_empty());
        assert!(unsafe { std::slice::from_raw_parts(p, 100) }.iter().all(|&b| b == 0));
    }
}
