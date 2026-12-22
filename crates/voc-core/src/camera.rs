//! 摄像头（第 98-120 项）：用 Media Foundation 读摄像头，交出 BGRA 画面，送进屏幕共享那一整套（编码、分片、冗余、补发、端到端加密）。
//! 摄像头当成「共享的一种来源」：同一时间只能共享屏幕或摄像头其中一个。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CamDevice {
    pub name: String,
    /// 设备的符号链接（每台电脑上固定，用来认出是哪个摄像头）
    pub id: String,
}

/// 测试用的假摄像头（VOC_TEST_SHARE_PATTERN）：程序自己画一个会动的画面，不碰真摄像头，也不录屏幕
pub const TEST_PATTERN: &str = "test:pattern";

#[cfg(windows)]
fn pattern(want_h: u32, want_fps: u32, stop: &AtomicBool, mut on_frame: impl FnMut(usize, usize, &[u8])) {
    let h = want_h.max(16) as usize & !1;
    let w = (h * 16 / 9) & !1;
    let mut px = vec![255u8; w * h * 4];
    let gap = std::time::Duration::from_secs_f64(1.0 / want_fps.max(1) as f64);
    let (mut n, mut next) = (0usize, std::time::Instant::now());
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        // 每帧只重画四分之一，画面一直在动、又不太费 CPU
        for (y, row) in px.chunks_exact_mut(w * 4).enumerate().skip(n % 4).step_by(4) {
            for (x, p) in row.chunks_exact_mut(4).enumerate() {
                let (a, b) = ((x / 16 + n) as u8, (y / 8 + n / 2) as u8);
                (p[0], p[1], p[2]) = (a, b, a ^ b);
            }
        }
        on_frame(w, h, &px);
        n += 1;
        next += gap;
        std::thread::sleep(next.saturating_duration_since(std::time::Instant::now()));
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows::core::{GUID, PWSTR};
    use windows::Win32::Media::MediaFoundation::*;

    fn string(a: &IMFActivate, key: &GUID) -> String {
        let mut p = PWSTR::null();
        let mut n = 0u32;
        unsafe {
            if a.GetAllocatedString(key, &mut p, &mut n).is_err() || p.is_null() {
                return String::new();
            }
            let s = p.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
            s
        }
    }

    fn activates() -> Vec<IMFActivate> {
        let _ = crate::mf::enc::mf_init();
        let mut out = Vec::new();
        unsafe {
            let mut attr: Option<IMFAttributes> = None;
            if MFCreateAttributes(&mut attr, 1).is_err() {
                return out;
            }
            let Some(attr) = attr else { return out };
            if attr.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID).is_err() {
                return out;
            }
            let mut pp: *mut Option<IMFActivate> = std::ptr::null_mut();
            let mut n = 0u32;
            if MFEnumDeviceSources(&attr, &mut pp, &mut n).is_err() || pp.is_null() {
                return out;
            }
            for i in 0..n as usize {
                if let Some(a) = (*pp.add(i)).take() {
                    out.push(a);
                }
            }
            windows::Win32::System::Com::CoTaskMemFree(Some(pp as *const _));
        }
        out
    }

    pub fn list() -> Vec<CamDevice> {
        activates()
            .iter()
            .map(|a| CamDevice { name: string(a, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME), id: string(a, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK) })
            .collect()
    }

    fn frame_size(t: &IMFMediaType) -> Option<(u32, u32)> {
        let v = unsafe { t.GetUINT64(&MF_MT_FRAME_SIZE) }.ok()?;
        Some(((v >> 32) as u32, v as u32))
    }

    fn frame_rate(t: &IMFMediaType) -> f32 {
        unsafe { t.GetUINT64(&MF_MT_FRAME_RATE) }.ok().map(|v| (v >> 32) as f32 / (v as u32).max(1) as f32).unwrap_or(0.0)
    }

    /// 打开摄像头，挑最接近 want_h（且帧率够）的分辨率，一直读到 stop；每一帧交给 on_frame(宽, 高, BGRA)
    pub fn run(id: &str, want_h: u32, want_fps: u32, stop: Arc<AtomicBool>, mut on_frame: impl FnMut(usize, usize, &[u8])) -> Result<(), String> {
        if id == super::TEST_PATTERN {
            super::pattern(want_h, want_fps, &stop, on_frame);
            return Ok(());
        }
        let act = activates().into_iter().find(|a| string(a, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK) == id).ok_or_else(|| voc_i18n::tr("找不到这个摄像头（拔掉了？）").to_string())?;
        unsafe {
            let src: IMFMediaSource = act.ActivateObject().map_err(|e| voc_i18n::tr!("摄像头打不开：{e}（被别的程序占用了，或在 Windows 设置里关了摄像头权限）", "e" => e))?;
            let mut attr: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attr, 2).map_err(|e| e.to_string())?;
            let attr = attr.ok_or("attributes")?;
            // 让读取器自己把摄像头的格式（YUY2 / MJPG / NV12）转成 RGB32
            let _ = attr.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
            let reader = MFCreateSourceReaderFromMediaSource(&src, &attr).map_err(|e| e.to_string())?;
            let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            // 挑分辨率：高度最接近 want_h、帧率不低于 want_fps 的优先
            let mut best: Option<(i64, IMFMediaType)> = None;
            let mut i = 0;
            while let Ok(t) = reader.GetNativeMediaType(stream, i) {
                i += 1;
                let Some((_, h)) = frame_size(&t) else { continue };
                let fps = frame_rate(&t);
                let score = (h as i64 - want_h as i64).abs() * 10 + if fps + 0.5 < want_fps as f32 { 5000 } else { 0 };
                if best.as_ref().is_none_or(|b| score < b.0) {
                    best = Some((score, t));
                }
            }
            if let Some((_, t)) = &best {
                let _ = reader.SetCurrentMediaType(stream, None, t);
            }
            let out = MFCreateMediaType().map_err(|e| e.to_string())?;
            out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| e.to_string())?;
            out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(|e| e.to_string())?;
            reader.SetCurrentMediaType(stream, None, &out).map_err(|e| voc_i18n::tr!("摄像头格式不支持：{e}", "e" => e))?;
            let cur = reader.GetCurrentMediaType(stream).map_err(|e| e.to_string())?;
            let (w, h) = frame_size(&cur).ok_or("frame size")?;
            let (w, h) = (w as usize, h as usize);
            // 默认步长为负 = 画面是倒着存的（最后一行在前）
            let stride = cur.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).unwrap_or(w as i32 * 4);
            let mut frame = vec![0u8; w * h * 4];
            while !stop.load(Ordering::Relaxed) {
                let mut flags = 0u32;
                let mut sample: Option<IMFSample> = None;
                if reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample)).is_err() {
                    return Err(voc_i18n::tr("摄像头断开了").into());
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 || flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                    return Err(voc_i18n::tr("摄像头断开了").into());
                }
                let Some(sample) = sample else { continue };
                let Ok(buf) = sample.ConvertToContiguousBuffer() else { continue };
                let mut p = std::ptr::null_mut();
                let mut len = 0u32;
                if buf.Lock(&mut p, None, Some(&mut len)).is_err() {
                    continue;
                }
                let data = std::slice::from_raw_parts(p, len as usize);
                if data.len() >= w * h * 4 {
                    let row = w * 4;
                    for y in 0..h {
                        let sy = if stride < 0 { h - 1 - y } else { y };
                        frame[y * row..(y + 1) * row].copy_from_slice(&data[sy * row..(sy + 1) * row]);
                    }
                    // RGB32 的第四个字节没定义：设成不透明
                    for px in frame.chunks_exact_mut(4) {
                        px[3] = 255;
                    }
                    let _ = buf.Unlock();
                    on_frame(w, h, &frame);
                } else {
                    let _ = buf.Unlock();
                }
            }
            let _ = src.Shutdown();
        }
        Ok(())
    }
}

#[cfg(windows)]
pub use win::{list, run};

#[cfg(not(windows))]
pub fn list() -> Vec<CamDevice> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn run(_id: &str, _h: u32, _fps: u32, _stop: Arc<AtomicBool>, _f: impl FnMut(usize, usize, &[u8])) -> Result<(), String> {
    Err("not supported".into())
}

#[cfg(test)]
mod tests {
    /// 列摄像头不会打开它（不亮灯）；有就打出来看看
    #[test]
    fn list_cameras() {
        for c in super::list() {
            assert!(!c.id.is_empty());
            println!("{} ({})", c.name, c.id.len());
        }
    }

    /// 真摄像头读两秒（会亮灯，默认不跑）：cargo test camera::tests::read_real -- --ignored
    #[test]
    #[ignore]
    fn read_real() {
        use std::sync::atomic::AtomicBool;
        use std::sync::Arc;
        let Some(c) = super::list().into_iter().next() else { return };
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(2));
            s2.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        let mut n = 0;
        super::run(&c.id, 720, 30, stop, |w, h, d| {
            assert_eq!(d.len(), w * h * 4);
            n += 1;
        })
        .unwrap();
        assert!(n > 10, "{n} frames");
    }
}
