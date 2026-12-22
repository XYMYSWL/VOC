//! 选共享画面时的小预览（第 110-C-8 条）：某个显示器、某个窗口现在的样子。
//! 只在本机显示给自己看，不发出去、不存盘。用 GDI 截一张缩小的图，比开一路真正的采集快得多。

/// 截哪里
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThumbSource {
    /// 第几个显示器（和 `monitor_names()` 的顺序一样）
    Monitor(usize),
    Window(isize),
}

/// 缩小后的画面：宽、高、RGBA
pub struct Thumb {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// 按比例缩到 max 里面，不放大（只有 Windows 上截图用得到）
#[cfg_attr(not(windows), allow(dead_code))]
pub fn fit_size(w: i32, h: i32, max: (i32, i32)) -> (i32, i32) {
    let k = (max.0 as f32 / w.max(1) as f32).min(max.1 as f32 / h.max(1) as f32).min(1.0);
    (((w as f32 * k).round() as i32).max(1), ((h as f32 * k).round() as i32).max(1))
}

/// 截一张小图；窗口最小化、没响应、已经关了时 None。会等窗口画完，要放在后台线程里调用
#[cfg(windows)]
pub fn source_thumb(src: ThumbSource, max: (i32, i32)) -> Option<Thumb> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsHungAppWindow, IsIconic, IsWindow};

    /// 用完一定释放（中途失败也不漏）
    struct Dc(HDC, Option<HGDIOBJ>, HBITMAP);
    impl Dc {
        unsafe fn new(screen: HDC, w: i32, h: i32) -> Option<Dc> {
            let dc = CreateCompatibleDC(Some(screen));
            if dc.is_invalid() {
                return None;
            }
            let bmp = CreateCompatibleBitmap(screen, w, h);
            if bmp.is_invalid() {
                let _ = DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bmp.into());
            Some(Dc(dc, Some(old), bmp))
        }
    }
    impl Drop for Dc {
        fn drop(&mut self) {
            unsafe {
                if let Some(o) = self.1.take() {
                    SelectObject(self.0, o);
                }
                let _ = DeleteObject(self.2.into());
                let _ = DeleteDC(self.0);
            }
        }
    }
    struct Screen(HDC);
    impl Drop for Screen {
        fn drop(&mut self) {
            unsafe { ReleaseDC(None, self.0) };
        }
    }

    unsafe {
        let screen = Screen(GetDC(None));
        if screen.0.is_invalid() {
            return None;
        }
        let (out, w, h) = match src {
            ThumbSource::Monitor(i) => {
                let m = windows_capture::monitor::Monitor::from_index(i + 1).ok()?;
                let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                if !GetMonitorInfoW(HMONITOR(m.as_raw_hmonitor()), &mut info).as_bool() {
                    return None;
                }
                let r = info.rcMonitor;
                let (sw, sh) = (r.right - r.left, r.bottom - r.top);
                let (w, h) = fit_size(sw, sh, max);
                let out = Dc::new(screen.0, w, h)?;
                SetStretchBltMode(out.0, HALFTONE);
                if !StretchBlt(out.0, 0, 0, w, h, Some(screen.0), r.left, r.top, sw, sh, SRCCOPY).as_bool() {
                    return None;
                }
                (out, w, h)
            }
            ThumbSource::Window(hwnd) => {
                let hw = HWND(hwnd as *mut core::ffi::c_void);
                if !IsWindow(Some(hw)).as_bool() || IsIconic(hw).as_bool() || IsHungAppWindow(hw).as_bool() {
                    return None;
                }
                let mut r = RECT::default();
                GetWindowRect(hw, &mut r).ok()?;
                let (sw, sh) = (r.right - r.left, r.bottom - r.top);
                if !(8..=16384).contains(&sw) || !(8..=16384).contains(&sh) {
                    return None;
                }
                let full = Dc::new(screen.0, sw, sh)?;
                // 2 = PW_RENDERFULLCONTENT：用显卡画的窗口（浏览器、游戏）也截得到
                if !PrintWindow(hw, full.0, PRINT_WINDOW_FLAGS(2)).as_bool() {
                    return None;
                }
                let (w, h) = fit_size(sw, sh, max);
                let out = Dc::new(screen.0, w, h)?;
                SetStretchBltMode(out.0, HALFTONE);
                if !StretchBlt(out.0, 0, 0, w, h, Some(full.0), 0, 0, sw, sh, SRCCOPY).as_bool() {
                    return None;
                }
                (out, w, h)
            }
        };
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // 从上往下
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        if GetDIBits(out.0, out.2, 0, h as u32, Some(px.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS) != h {
            return None;
        }
        for c in px.chunks_exact_mut(4) {
            c.swap(0, 2);
            c[3] = 255;
        }
        Some(Thumb { width: w as usize, height: h as usize, rgba: px })
    }
}

#[cfg(not(windows))]
pub fn source_thumb(_src: ThumbSource, _max: (i32, i32)) -> Option<Thumb> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbs_keep_their_shape() {
        assert_eq!(fit_size(1920, 1080, (420, 240)), (420, 236));
        assert_eq!(fit_size(1080, 1920, (420, 240)), (135, 240));
        assert_eq!(fit_size(200, 100, (420, 240)), (200, 100), "不放大");
        assert_eq!(fit_size(0, 0, (420, 240)).0, 1);
    }

    /// 已经关掉的窗口：不崩，只是没有预览
    #[test]
    fn closed_window_has_no_thumb() {
        assert!(source_thumb(ThumbSource::Window(0x7FFF_FFF0), (420, 240)).is_none());
        assert!(source_thumb(ThumbSource::Monitor(99), (420, 240)).is_none());
    }
}
