//! VOC 手机版的 Rust 层（第 100 项）。Flutter 界面通过下面几个 C 函数（dart:ffi）调用：
//!
//! - `voc_init(数据文件夹, 语言)`：启动一次，开后台会话线程
//! - `voc_cmd(JSON)`：发一个操作（登录、进出频道、闭麦、发消息……），返回 `{"ok":true, …}` 或 `{"error":"…"}`
//! - `voc_poll(上次的版本号)`：界面要显示的整份状态（JSON），没变就返回空指针
//! - `voc_live()`：谁在说话、我的麦克风电平这些变得快的东西（JSON），界面每 100 ms 取一次
//! - `voc_free(指针)`：释放上面返回的字符串
//!
//! 语音、网络、加密都在 voc-core 的线程里跑，界面卡住或切到后台也不影响通话。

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
