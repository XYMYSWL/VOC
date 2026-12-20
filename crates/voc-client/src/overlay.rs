//! 共享者屏幕上的透明覆盖层（第 98-61 / 62 项）：显示观看者画的标注、远程控制时的红框和提示条。
//!
//! 一个点不到（鼠标穿透）、不抢焦点、总在最前面的分层窗口，盖在被共享的显示器 / 窗口上。
//! 设了「截屏时排除」（WDA_EXCLUDEFROMCAPTURE，Windows 10 2004 起），所以它不会被录进共享画面：
//! 观看者那边的标注由他们自己画在画面上，不会出现两份。系统不支持排除时就不显示（宁可共享者自己看不到，也不让画面里多一份）。

use crate::video::CursorArea;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 一笔（坐标按被共享区域的比例 0～1）
#[derive(Clone, Debug)]
pub struct OStroke {
    /// 0 画笔、1 箭头、2 激光笔（停笔后淡出）
    pub tool: u8,
    pub rgb: [u8; 3],
    pub pts: Vec<(f32, f32)>,
    pub last: Instant,
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub strokes: Vec<OStroke>,
    /// 远程控制时的红框（第 98-62 项）
    pub border: Option<[u8; 3]>,
    /// 顶上的提示条
    pub banner: Option<String>,
}

impl Scene {
    pub fn is_empty(&self) -> bool {
        self.strokes.is_empty() && self.border.is_none() && self.banner.is_none()
    }
}

/// 激光笔：停笔 1.5 秒后开始淡出，2.5 秒消失
pub fn laser_alpha(last: Instant, now: Instant) -> f32 {
    let age = now.saturating_duration_since(last).as_secs_f32();
    (1.0 - (age - 1.5).max(0.0)).clamp(0.0, 1.0)
}

pub struct Overlay {
    scene: Arc<Mutex<(Scene, bool)>>,
    stop: Arc<AtomicBool>,
    /// 系统不支持「截屏时排除」，没显示
    pub unsupported: Arc<AtomicBool>,
}

impl Overlay {
    pub fn start(area: CursorArea) -> Overlay {
        let scene = Arc::new(Mutex::new((Scene::default(), true)));
        let stop = Arc::new(AtomicBool::new(false));
        let unsupported = Arc::new(AtomicBool::new(false));
        let (sc, st, un) = (scene.clone(), stop.clone(), unsupported.clone());
        let _ = std::thread::Builder::new().name("overlay".into()).spawn(move || {
            #[cfg(windows)]
            if let Err(e) = win::run(area, sc, st, un.clone()) {
                crate::applog::log(format!("覆盖层：{e}"));
                un.store(true, Ordering::Relaxed);
            }
            #[cfg(not(windows))]
            {
                let _ = (area, sc, st);
                un.store(true, Ordering::Relaxed);
            }
        });
        Overlay { scene, stop, unsupported }
    }

    pub fn set(&self, s: Scene) {
        *self.scene.lock().unwrap() = (s, true);
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

// ------------------------------------------------------------ 画（BGRA 预乘，u32 小端：B 在最低字节）

fn premul(rgb: [u8; 3], a: f32) -> u32 {
    let a8 = (a.clamp(0.0, 1.0) * 255.0) as u32;
    let c = |v: u8| v as u32 * a8 / 255;
    c(rgb[2]) | (c(rgb[1]) << 8) | (c(rgb[0]) << 16) | (a8 << 24)
}

fn blend(dst: &mut u32, src: u32) {
    let sa = src >> 24;
    if sa == 255 {
        *dst = src;
        return;
    }
    let inv = 255 - sa;
    let ch = |s: u32, d: u32| (s + d * inv / 255).min(255);
    let d = *dst;
    *dst = ch(src & 0xFF, d & 0xFF) | (ch((src >> 8) & 0xFF, (d >> 8) & 0xFF) << 8) | (ch((src >> 16) & 0xFF, (d >> 16) & 0xFF) << 16) | (ch(sa, d >> 24) << 24);
}

/// 实心圆（每个像素只画一次：画线时圆一个挨一个，重叠处不会越叠越深，见 `line`）
fn disc(buf: &mut [u32], w: usize, h: usize, cx: f32, cy: f32, r: f32, col: u32, mark: &mut [u8], stamp: u8) {
    let (x0, x1) = ((cx - r).floor().max(0.0) as usize, ((cx + r).ceil() as usize).min(w.saturating_sub(1)));
    let (y0, y1) = ((cy - r).floor().max(0.0) as usize, ((cy + r).ceil() as usize).min(h.saturating_sub(1)));
    if cx + r < 0.0 || cy + r < 0.0 || x0 > x1 || y0 > y1 {
        return;
    }
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            if dx * dx + dy * dy <= r * r {
                let i = y * w + x;
                if mark[i] != stamp {
                    mark[i] = stamp;
                    blend(&mut buf[i], col);
                }
            }
        }
    }
}

fn line(buf: &mut [u32], w: usize, h: usize, a: (f32, f32), b: (f32, f32), r: f32, col: u32, mark: &mut [u8], stamp: u8) {
    let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let n = (len / (r * 0.5).max(0.5)).ceil().max(1.0) as usize;
    for k in 0..=n {
        let t = k as f32 / n as f32;
        disc(buf, w, h, a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, r, col, mark, stamp);
    }
}

/// 把场景画进 w×h 的缓冲（先清空）
pub fn render(scene: &Scene, w: usize, h: usize, buf: &mut [u32], mark: &mut [u8], now: Instant) {
    buf.iter_mut().for_each(|p| *p = 0);
    mark.iter_mut().for_each(|m| *m = 0);
    let scale = (w.min(h) as f32 / 1080.0).clamp(0.6, 2.5);
    let px = |p: (f32, f32)| (p.0 * w as f32, p.1 * h as f32);
    for (k, s) in scene.strokes.iter().enumerate() {
        let stamp = (k % 250) as u8 + 1;
        let alpha = if s.tool == 2 { laser_alpha(s.last, now) } else { 0.9 };
        if alpha <= 0.0 || s.pts.is_empty() {
            continue;
        }
        let r = if s.tool == 2 { 4.0 } else { 3.0 } * scale;
        let col = premul(s.rgb, alpha);
        match s.tool {
            1 => {
                // 箭头：起点到终点一条线 + 箭头
                let (a, b) = (px(s.pts[0]), px(*s.pts.last().unwrap()));
                line(buf, w, h, a, b, r, col, mark, stamp);
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let l = (dx * dx + dy * dy).sqrt();
                if l > 1.0 {
                    let (ux, uy) = (dx / l, dy / l);
                    let head = (18.0 * scale).min(l * 0.5);
                    for sgn in [1.0f32, -1.0] {
                        let (hx, hy) = (-ux * 0.866 - sgn * uy * 0.5, -uy * 0.866 + sgn * ux * 0.5);
                        line(buf, w, h, b, (b.0 + hx * head, b.1 + hy * head), r, col, mark, stamp);
                    }
                }
            }
            _ => {
                let mut prev = px(s.pts[0]);
                disc(buf, w, h, prev.0, prev.1, r, col, mark, stamp);
                for p in &s.pts[1..] {
                    let q = px(*p);
                    line(buf, w, h, prev, q, r, col, mark, stamp);
                    prev = q;
                }
                if s.tool == 2 {
                    // 激光笔头：亮一点的大圆点
                    disc(buf, w, h, prev.0, prev.1, r * 2.0, premul([255, 255, 255], alpha * 0.9), mark, 255);
                }
            }
        }
    }
    if let Some(rgb) = scene.border {
        let t = (6.0 * scale) as usize;
        let col = premul(rgb, 1.0);
        for y in 0..h {
            for x in 0..w {
                if x < t || y < t || x + t >= w || y + t >= h {
                    buf[y * w + x] = col;
                }
            }
        }
    }
}

/// 有没有还在淡出的激光笔（要继续刷新）
pub fn animating(scene: &Scene, now: Instant) -> bool {
    scene.strokes.iter().any(|s| s.tool == 2 && laser_alpha(s.last, now) > 0.0)
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;

    unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if m == WM_NCHITTEST {
            return LRESULT(-1); // HTTRANSPARENT：鼠标穿透
        }
        unsafe { DefWindowProcW(h, m, wp, lp) }
    }

    struct Dib {
        dc: HDC,
        bmp: HBITMAP,
        old: HGDIOBJ,
        bits: *mut u32,
        w: usize,
        h: usize,
    }

    impl Dib {
        fn new(w: usize, h: usize) -> Option<Dib> {
            unsafe {
                let screen = GetDC(None);
                let dc = CreateCompatibleDC(Some(screen));
                ReleaseDC(None, screen);
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w as i32,
                        biHeight: -(h as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits = std::ptr::null_mut();
                let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
                let old = SelectObject(dc, bmp.into());
                Some(Dib { dc, bmp, old, bits: bits as *mut u32, w, h })
            }
        }
        fn buf(&mut self) -> &mut [u32] {
            unsafe { std::slice::from_raw_parts_mut(self.bits, self.w * self.h) }
        }
    }

    impl Drop for Dib {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.dc, self.old);
                let _ = DeleteObject(self.bmp.into());
                let _ = DeleteDC(self.dc);
            }
        }
    }

    /// 提示条：深色底、白字，整条不透明
    fn banner(d: &mut Dib, text: &str) {
        let (bw, bh) = ((text.chars().count() as i32 * 22 + 48).min(d.w as i32 - 40), 44);
        let x0 = (d.w as i32 - bw) / 2;
        let rect = RECT { left: x0, top: 16, right: x0 + bw, bottom: 16 + bh };
        {
            let (w, buf) = (d.w, d.buf());
            for y in rect.top..rect.bottom {
                for x in rect.left.max(0)..rect.right {
                    buf[y as usize * w + x as usize] = 0xFF_20_1A_C8; // 红底（BGRA：C8 1A 20）
                }
            }
        }
        unsafe {
            let font = CreateFontW(-22, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Microsoft YaHei UI"));
            let old = SelectObject(d.dc, font.into());
            SetBkMode(d.dc, TRANSPARENT);
            SetTextColor(d.dc, COLORREF(0x00FF_FFFF));
            let mut wide: Vec<u16> = text.encode_utf16().collect();
            let mut r = rect;
            DrawTextW(d.dc, &mut wide, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            SelectObject(d.dc, old);
            let _ = DeleteObject(font.into());
        }
        // GDI 写字会把透明度清成 0：整条设回不透明
        let (w, buf) = (d.w, d.buf());
        for y in rect.top..rect.bottom {
            for x in rect.left.max(0)..rect.right {
                buf[y as usize * w + x as usize] |= 0xFF00_0000;
            }
        }
    }

    pub fn run(area: CursorArea, scene: Arc<Mutex<(Scene, bool)>>, stop: Arc<AtomicBool>, unsupported: Arc<AtomicBool>) -> Result<(), String> {
        let rect = crate::video::area_rect(&area).ok_or("找不到共享区域")?;
        unsafe {
            let hinst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let class = w!("VOC_ShareOverlay");
            let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
            RegisterClassW(&wc); // 已经注册过会失败，不要紧
            let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let hwnd = CreateWindowExW(ex, class, w!("VOC"), WS_POPUP, rect.0, rect.1, rect.2, rect.3, None, None, Some(hinst.into()), None).map_err(|e| e.to_string())?;
            if SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_err() {
                let _ = DestroyWindow(hwnd);
                unsupported.store(true, Ordering::Relaxed);
                return Err("这个版本的 Windows 不支持截屏时排除窗口（要 Windows 10 2004 以上），不显示标注层".into());
            }
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let mut cur = rect;
            let mut dib = Dib::new(cur.2 as usize, cur.3 as usize).ok_or("建不了画布")?;
            let mut mark = vec![0u8; dib.w * dib.h];
            let mut shown = false;
            let mut msg = MSG::default();
            while !stop.load(Ordering::Relaxed) {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(Duration::from_millis(33));
                // 共享的窗口挪了 / 改大小了：跟着走
                let r = crate::video::area_rect(&area);
                let mut force = false;
                if let Some(r) = r {
                    if r != cur {
                        cur = r;
                        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), r.0, r.1, r.2, r.3, SWP_NOACTIVATE);
                        if (r.2 as usize, r.3 as usize) != (dib.w, dib.h) {
                            if let Some(d) = Dib::new(r.2 as usize, r.3 as usize) {
                                dib = d;
                                mark = vec![0u8; dib.w * dib.h];
                            }
                        }
                        force = true;
                    }
                }
                let now = Instant::now();
                let (sc, dirty) = {
                    let mut g = scene.lock().unwrap();
                    let d = std::mem::take(&mut g.1);
                    (g.0.clone(), d)
                };
                if !(dirty || force || animating(&sc, now) || shown && sc.is_empty()) {
                    continue;
                }
                let (w, h) = (dib.w, dib.h);
                render(&sc, w, h, dib.buf(), &mut mark, now);
                if let Some(t) = &sc.banner {
                    banner(&mut dib, t);
                }
                shown = !sc.is_empty();
                let screen = GetDC(None);
                let pos = POINT { x: cur.0, y: cur.1 };
                let size = SIZE { cx: w as i32, cy: h as i32 };
                let src = POINT::default();
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                let _ = UpdateLayeredWindow(hwnd, Some(screen), Some(&pos), Some(&size), Some(dib.dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
                ReleaseDC(None, screen);
            }
            let _ = DestroyWindow(hwnd);
            let _ = PCWSTR::null();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strokes_render_and_laser_fades() {
        let (w, h) = (200, 100);
        let mut buf = vec![0u32; w * h];
        let mut mark = vec![0u8; w * h];
        let now = Instant::now();
        let pen = OStroke { tool: 0, rgb: [255, 0, 0], pts: vec![(0.1, 0.5), (0.9, 0.5)], last: now };
        render(&Scene { strokes: vec![pen.clone()], ..Default::default() }, w, h, &mut buf, &mut mark, now);
        let mid = buf[50 * w + 100];
        assert_eq!(mid >> 24, 229, "pen is ~90% opaque, drawn once despite overlapping stamps");
        assert_eq!((mid >> 16) & 0xFF, 229, "red channel premultiplied");
        assert_eq!(buf[10 * w + 100], 0, "nothing far from the line");
        // 箭头：终点附近有箭头
        let arrow = OStroke { tool: 1, pts: vec![(0.1, 0.5), (0.5, 0.5), (0.8, 0.5)], ..pen.clone() };
        render(&Scene { strokes: vec![arrow], ..Default::default() }, w, h, &mut buf, &mut mark, now);
        assert!(buf[46 * w + 154] >> 24 > 0 && buf[53 * w + 154] >> 24 > 0, "arrow head");
        // 激光笔：3 秒后完全消失
        let laser = OStroke { tool: 2, last: now - Duration::from_secs(3), ..pen };
        let sc = Scene { strokes: vec![laser], ..Default::default() };
        render(&sc, w, h, &mut buf, &mut mark, now);
        assert!(buf.iter().all(|p| *p == 0));
        assert!(!animating(&sc, now));
        assert!(laser_alpha(now, now) == 1.0 && laser_alpha(now - Duration::from_secs(2), now) < 0.6);
        // 红框
        render(&Scene { border: Some([255, 0, 0]), ..Default::default() }, w, h, &mut buf, &mut mark, now);
        assert_eq!(buf[0] >> 24, 255);
        assert_eq!(buf[50 * w + 100], 0);
    }
}
