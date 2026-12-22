//! VOC 手机版的 Rust 层（第 100 项）。Flutter 界面通过下面几个 C 函数（dart:ffi）调用：
//!
//! - `voc_init(数据文件夹, 语言)`：启动一次，开后台会话线程
//! - `voc_cmd(JSON)`：发一个操作（登录、进出频道、闭麦、发消息……），返回 `{"ok":true, …}` 或 `{"error":"…"}`
//! - `voc_poll(上次的版本号)`：界面要显示的整份状态（JSON），没变就返回空指针
//! - `voc_live()`：谁在说话、我的麦克风电平这些变得快的东西（JSON），界面每 100 ms 取一次
//! - `voc_free(指针)`：释放上面返回的字符串
//! - 屏幕共享 / 摄像头：手机系统采集、硬件编码，`voc_share_push` 推进来；看别人的共享：`voc_video_pull` 取出来交给系统的硬件解码器
//!
//! 语音、网络、加密都在 voc-core 的线程里跑，界面卡住或切到后台也不影响通话。

pub mod chats;
pub mod session;

use std::ffi::{c_char, CStr, CString};
use std::sync::OnceLock;

static ENGINE: OnceLock<session::Handle> = OnceLock::new();

fn to_c(s: String) -> *mut c_char {
    CString::new(s).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

unsafe fn from_c(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    CStr::from_ptr(p).to_string_lossy().into_owned()
}

/// 启动（重复调用只算第一次）。返回 0 = 成功
///
/// # Safety
/// 两个参数是以 0 结尾的 UTF-8 字符串（可以是空指针）
#[no_mangle]
pub unsafe extern "C" fn voc_init(data_dir: *const c_char, lang: *const c_char) -> i32 {
    let dir = from_c(data_dir);
    let lang = from_c(lang);
    ENGINE.get_or_init(|| session::start(std::path::PathBuf::from(dir), &lang));
    0
}

/// 发一个操作，见 session::Cmd
///
/// # Safety
/// json 是以 0 结尾的 UTF-8 字符串
#[no_mangle]
pub unsafe extern "C" fn voc_cmd(json: *const c_char) -> *mut c_char {
    let Some(h) = ENGINE.get() else { return to_c(r#"{"error":"not started"}"#.into()) };
    let r = match serde_json::from_str::<session::Cmd>(&from_c(json)) {
        Ok(c) => h.cmd(c),
        Err(e) => Err(format!("bad command: {e}")),
    };
    to_c(match r {
        Ok(v) => v.to_string(),
        Err(e) => serde_json::json!({ "error": e }).to_string(),
    })
}

/// 状态有变化时返回整份状态，否则空指针
#[no_mangle]
pub extern "C" fn voc_poll(since: u64) -> *mut c_char {
    match ENGINE.get().and_then(|h| h.snapshot_since(since)) {
        Some(s) => to_c(s),
        None => std::ptr::null_mut(),
    }
}

/// 谁在说话、我的电平
#[no_mangle]
pub extern "C" fn voc_live() -> *mut c_char {
    match ENGINE.get() {
        Some(h) => to_c(h.live()),
        None => std::ptr::null_mut(),
    }
}

/// # Safety
/// p 必须是上面几个函数返回的指针（或空指针），只释放一次
#[no_mangle]
pub unsafe extern "C" fn voc_free(p: *mut c_char) {
    if !p.is_null() {
        drop(CString::from_raw(p));
    }
}

// ------------------------------------------------------------ 屏幕共享 / 摄像头（手机系统采集、编码）

/// 推一帧编好的画面（codec：1 = H.264，见 voc_proto::udp::CODEC_*；H.264 是带起始码的 Annex B，关键帧带 SPS / PPS）
///
/// # Safety
/// data 指向 len 个字节
#[no_mangle]
pub unsafe extern "C" fn voc_share_push(data: *const u8, len: usize, key: bool, codec: u8, width: u32, height: u32) {
    if data.is_null() || len == 0 {
        return;
    }
    let bytes = std::slice::from_raw_parts(data, len);
    if let Some(sh) = session::SHARER.lock().unwrap().as_mut() {
        sh.push(voc_core::codec::Codec::from_id(codec), bytes, key, width, height);
    }
}

/// 共享屏幕时的手机声音（第 106 项）：16 位交错样本，samples = 样本总数（帧数 × 声道数），channels 声道，rate 采样率。
/// 没在共享声音时直接扔掉
///
/// # Safety
/// data 指向 samples 个 i16
#[no_mangle]
pub unsafe extern "C" fn voc_share_audio_push(data: *const i16, samples: usize, channels: u32, rate: u32) {
    if data.is_null() || samples == 0 {
        return;
    }
    let pcm = std::slice::from_raw_parts(data, samples);
    if let Some(a) = session::SHARE_AUDIO.lock().unwrap().as_mut() {
        a.push_i16(pcm, channels as usize, rate);
    }
}

/// 编码器下一帧要不要编成关键帧
#[no_mangle]
pub extern "C" fn voc_share_key_requested() -> bool {
    session::SHARER.lock().unwrap().as_mut().is_some_and(|s| s.take_key_request())
}

/// 编码器该用的码率（bps）；没在共享返回 0
#[no_mangle]
pub extern "C" fn voc_share_target_bps() -> u32 {
    session::SHARER.lock().unwrap().as_ref().map_or(0, |s| s.target_bps())
}

// ------------------------------------------------------------ 看别人的共享（手机系统的硬件解码器）

/// 取 peer 的下一帧编好的画面，写进 buf（最多 cap 字节，最多等 timeout_ms）。
/// 返回字节数；0 = 没有新帧；-1 = 已经不看了；-2 = buf 放不下（这一帧扔掉，要关键帧）
///
/// # Safety
/// buf 指向 cap 个可写字节
#[no_mangle]
pub unsafe extern "C" fn voc_video_pull(peer: u32, buf: *mut u8, cap: usize, timeout_ms: u32) -> i64 {
    let Some(view) = session::view_of(peer) else { return -1 };
    let Some(f) = view.pull_encoded(std::time::Duration::from_millis(timeout_ms as u64)) else { return 0 };
    if f.data.len() > cap || buf.is_null() {
        view.mark_decode_failed();
        return -2;
    }
    std::ptr::copy_nonoverlapping(f.data.as_ptr(), buf, f.data.len());
    LAST_META.lock().unwrap().insert(peer, (f.codec.id(), f.width, f.height));
    let (len, cid) = (f.data.len(), f.codec.id());
    session::diag_update(peer, |d| {
        d.pulled += 1;
        d.codec = cid;
        d.bytes += len as u64;
        if d.pulled == 1 {
            voc_core::applog::log(format!("手机观看 #{peer}：第一帧交给系统解码器（{}，{len} 字节）", f.codec.label()));
        }
    });
    len as i64
}

/// 系统解码器的结果（第 105 项诊断）：0 = 解出一帧；其他 = 出错（iOS 的 OSStatus / 安卓的错误码；
/// -2 = 格式不支持，-3 = 参数集建不起格式）。前几次写进诊断日志
#[no_mangle]
pub extern "C" fn voc_video_status(peer: u32, code: i32) {
    session::diag_update(peer, |d| {
        if code == 0 {
            d.decoded += 1;
            if d.decoded == 1 {
                voc_core::applog::log(format!("手机观看 #{peer}：解出第一帧"));
            }
        } else {
            d.err = code;
            d.errors += 1;
            if d.errors <= 5 {
                voc_core::applog::log(format!("手机观看 #{peer}：解码出错 {code}（已交给解码器 {} 帧，解出 {} 帧）", d.pulled, d.decoded));
            }
        }
    });
}

static LAST_META: std::sync::Mutex<std::collections::BTreeMap<u32, (u8, u32, u32)>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

/// 上一次取到的帧：格式（高 16 位）| 宽（中间 24 位）| 高（低 24 位）；HEVC / AV1 才有宽高
#[no_mangle]
pub extern "C" fn voc_video_meta(peer: u32) -> u64 {
    LAST_META.lock().unwrap().get(&peer).map_or(0, |(c, w, h)| (*c as u64) << 48 | (*w as u64 & 0xFF_FFFF) << 24 | (*h as u64 & 0xFF_FFFF))
}

/// 解码器出错 / 刚建好：要关键帧
#[no_mangle]
pub extern "C" fn voc_video_failed(peer: u32) {
    if let Some(v) = session::view_of(peer) {
        v.mark_decode_failed();
    }
}

#[cfg(target_os = "android")]
mod android {
    //! 给 Kotlin 的 JNI 包装（io.github.xymyswl.voc.VocNative）
    use jni_sys::{jboolean, jclass, jint, jlong, jobject, JNIEnv};

    unsafe fn direct(env: *mut JNIEnv, buf: jobject) -> Option<(*mut u8, usize)> {
        let addr = (**env).GetDirectBufferAddress?(env, buf) as *mut u8;
        let cap = (**env).GetDirectBufferCapacity?(env, buf);
        (!addr.is_null() && cap > 0).then_some((addr, cap as usize))
    }

    #[no_mangle]
    pub unsafe extern "system" fn Java_io_github_xymyswl_voc_VocNative_sharePush(
        env: *mut JNIEnv,
        _c: jclass,
        buf: jobject,
        offset: jint,
        size: jint,
        key: jboolean,
        codec: jint,
        width: jint,
        height: jint,
    ) {
        let Some((addr, cap)) = direct(env, buf) else { return };
        let (off, n) = (offset.max(0) as usize, size.max(0) as usize);
        if off + n <= cap {
            super::voc_share_push(addr.add(off), n, key != 0, codec as u8, width as u32, height as u32);
        }
    }

    #[no_mangle]
    pub extern "system" fn Java_io_github_xymyswl_voc_VocNative_shareKeyRequested(_e: *mut JNIEnv, _c: jclass) -> jboolean {
        super::voc_share_key_requested() as jboolean
    }

    #[no_mangle]
    pub extern "system" fn Java_io_github_xymyswl_voc_VocNative_shareTargetBps(_e: *mut JNIEnv, _c: jclass) -> jint {
        super::voc_share_target_bps().min(i32::MAX as u32) as jint
    }

    #[no_mangle]
    pub unsafe extern "system" fn Java_io_github_xymyswl_voc_VocNative_videoPull(env: *mut JNIEnv, _c: jclass, peer: jint, buf: jobject, timeout_ms: jint) -> jint {
        let Some((addr, cap)) = direct(env, buf) else { return -2 };
        super::voc_video_pull(peer as u32, addr, cap, timeout_ms.max(0) as u32).clamp(i32::MIN as i64, i32::MAX as i64) as jint
    }

    #[no_mangle]
    pub extern "system" fn Java_io_github_xymyswl_voc_VocNative_videoMeta(_e: *mut JNIEnv, _c: jclass, peer: jint) -> jlong {
        super::voc_video_meta(peer as u32) as jlong
    }

    #[no_mangle]
    pub extern "system" fn Java_io_github_xymyswl_voc_VocNative_videoFailed(_e: *mut JNIEnv, _c: jclass, peer: jint) {
        super::voc_video_failed(peer as u32)
    }

    /// 共享声音（第 106 项）：buf 是直接缓冲区，bytes 字节的 16 位交错样本
    #[no_mangle]
    pub unsafe extern "system" fn Java_io_github_xymyswl_voc_VocNative_shareAudioPush(env: *mut JNIEnv, _c: jclass, buf: jobject, bytes: jint, channels: jint, rate: jint) {
        let Some((addr, cap)) = direct(env, buf) else { return };
        let n = (bytes.max(0) as usize).min(cap) / 2;
        super::voc_share_audio_push(addr as *const i16, n, channels as u32, rate as u32)
    }

    #[no_mangle]
    pub extern "system" fn Java_io_github_xymyswl_voc_VocNative_videoStatus(_e: *mut JNIEnv, _c: jclass, peer: jint, code: jint) {
        super::voc_video_status(peer as u32, code)
    }
}

/// Android：MainActivity 启动时调（Kotlin 里 `VocNative.initAndroid(applicationContext)`），
/// 把 JavaVM 和应用的 Context 交给 cpal（列声卡设备要用）
#[cfg(target_os = "android")]
#[no_mangle]
pub unsafe extern "system" fn Java_io_github_xymyswl_voc_VocNative_initAndroid(
    env: *mut jni_sys::JNIEnv,
    _class: jni_sys::jclass,
    context: jni_sys::jobject,
) {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let mut vm: *mut jni_sys::JavaVM = std::ptr::null_mut();
        let get_vm = (**env).GetJavaVM.expect("GetJavaVM");
        if get_vm(env, &mut vm) != 0 || vm.is_null() {
            return;
        }
        let new_ref = (**env).NewGlobalRef.expect("NewGlobalRef");
        let ctx = new_ref(env, context);
        ndk_context::initialize_android_context(vm.cast(), ctx.cast());
    });
}
