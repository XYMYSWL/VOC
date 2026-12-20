//! 远程控制的输入注入（第 98-62 项，只在共享者这边）。
//!
//! 一个线程收控制者发来的输入，用 SendInput 模拟出来；同时看着：
//! - 共享者自己动了鼠标：暂停 1.5 秒（他想拿回来）；
//! - 按了 Ctrl+Alt+Esc：立刻结束控制；
//! - 共享的是窗口时，只在那个窗口在最前面时才模拟（坐标也限在共享区域里）；
//! - Win 键（单独或组合）不转。
//! Windows 不允许普通程序操作管理员权限的窗口、UAC 弹窗和锁屏：那些地方模拟的输入会被系统忽略。

use crate::video::CursorArea;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use voc_proto::e2e::RcEv;

/// 共享者自己动了鼠标：暂停多久
const PAUSE: Duration = Duration::from_millis(1500);

pub struct Injector {
    tx: Sender<Vec<RcEv>>,
    pub stop: Arc<AtomicBool>,
    /// 按了 Ctrl+Alt+Esc（App 看到就结束控制）
    pub revoked: Arc<AtomicBool>,
    /// 暂停到什么时候（Unix 毫秒，0 = 没暂停）
    pub paused_until: Arc<AtomicU64>,
}

impl Injector {
    pub fn start(area: CursorArea, keyboard: bool) -> Injector {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let revoked = Arc::new(AtomicBool::new(false));
        let paused_until = Arc::new(AtomicU64::new(0));
        let (s, r, p) = (stop.clone(), revoked.clone(), paused_until.clone());
        let _ = std::thread::Builder::new().name("rc-inject".into()).spawn(move || run(rx, area, keyboard, s, r, p));
        Injector { tx, stop, revoked, paused_until }
    }

    pub fn send(&self, ev: Vec<RcEv>) {
        let _ = self.tx.send(ev);
    }

    pub fn paused(&self) -> bool {
        self.paused_until.load(Ordering::Relaxed) > voc_proto::now_millis()
    }
}

impl Drop for Injector {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// 比例坐标 → 屏幕像素（限在共享区域里）
pub fn to_pixel(rect: (i32, i32, i32, i32), x: u16, y: u16) -> (i32, i32) {
    let px = rect.0 + (x as i64 * (rect.2.max(1) - 1) as i64 / 65535) as i32;
    let py = rect.1 + (y as i64 * (rect.3.max(1) - 1) as i64 / 65535) as i32;
    (px, py)
}

/// 不转的键：Win 键、Apps 菜单键（Ctrl+Alt+Del 系统本来就不让模拟）
pub fn blocked_key(vk: u16) -> bool {
    matches!(vk, 0x5B | 0x5C | 0x5D)
}

#[cfg(windows)]
fn run(rx: Receiver<Vec<RcEv>>, area: CursorArea, keyboard: bool, stop: Arc<AtomicBool>, revoked: Arc<AtomicBool>, paused_until: Arc<AtomicU64>) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};

    let mut rect = crate::video::area_rect(&area);
    let mut rect_at = Instant::now();
    // 最后一次模拟的鼠标位置、时刻；按下了还没松开的键（结束时补松开，免得卡住）
    let mut last_pos: Option<(i32, i32)> = None;
    let mut last_inject = Instant::now();
    let mut held_keys: Vec<u16> = Vec::new();
    let mut held_buttons: Vec<u8> = Vec::new();
    let send = |inputs: &[INPUT]| unsafe {
        SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
    };
    let mouse = |dx: i32, dy: i32, flags: MOUSE_EVENT_FLAGS, data: i32| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    };
    let key = |vk: u16, down: bool| {
        // 方向键、Insert / Delete / Home / End / PageUp / PageDown、右 Ctrl / Alt 等是扩展键
        let ext = matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0xA3 | 0xA5 | 0x6F);
        let mut f = KEYBD_EVENT_FLAGS(0);
        if !down {
            f |= KEYEVENTF_KEYUP;
        }
        if ext {
            f |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: 0, dwFlags: f, time: 0, dwExtraInfo: 0 } } }
    };
    let button_flag = |b: u8, down: bool| match (b, down) {
        (1, true) => MOUSEEVENTF_RIGHTDOWN,
        (1, false) => MOUSEEVENTF_RIGHTUP,
        (2, true) => MOUSEEVENTF_MIDDLEDOWN,
        (2, false) => MOUSEEVENTF_MIDDLEUP,
        (_, true) => MOUSEEVENTF_LEFTDOWN,
        (_, false) => MOUSEEVENTF_LEFTUP,
    };
    let down = |vk: i32| unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 };
    while !stop.load(Ordering::Relaxed) {
        // Ctrl+Alt+Esc：立刻收回
        if down(0x11) && down(0x12) && down(0x1B) {
            revoked.store(true, Ordering::Relaxed);
            break;
        }
        if rect_at.elapsed() > Duration::from_millis(500) {
            rect = crate::video::area_rect(&area);
            rect_at = Instant::now();
        }
        // 共享者自己动了鼠标：暂停
        let mut cur = POINT::default();
        if unsafe { GetCursorPos(&mut cur) }.is_ok() {
            if let Some((lx, ly)) = last_pos {
                if last_inject.elapsed() > Duration::from_millis(80) && ((cur.x - lx).abs() > 4 || (cur.y - ly).abs() > 4) {
                    paused_until.store(voc_proto::now_millis() + PAUSE.as_millis() as u64, Ordering::Relaxed);
                    last_pos = Some((cur.x, cur.y));
                }
            }
        }
        let evs = match rx.recv_timeout(Duration::from_millis(30)) {
            Ok(e) => e,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if paused_until.load(Ordering::Relaxed) > voc_proto::now_millis() {
            continue;
        }
        let Some(r) = rect else { continue };
        // 共享的是窗口：它不在最前面就不模拟（免得点到别的程序上）
        if let CursorArea::Window(h) = &area {
            if unsafe { GetForegroundWindow() }.0 as isize != *h {
                continue;
            }
        }
        let (vx, vy, vw, vh) = unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) };
        let mut inputs = Vec::with_capacity(evs.len());
        for e in evs {
            match e {
                RcEv::Move { x, y } => {
                    let (px, py) = to_pixel(r, x, y);
                    let dx = ((px - vx) as i64 * 65535 / (vw.max(2) - 1) as i64) as i32;
                    let dy = ((py - vy) as i64 * 65535 / (vh.max(2) - 1) as i64) as i32;
                    inputs.push(mouse(dx, dy, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, 0));
                    last_pos = Some((px, py));
                }
                RcEv::Button { b, down } => {
                    inputs.push(mouse(0, 0, button_flag(b, down), 0));
                    if down {
                        held_buttons.push(b);
                    } else {
                        held_buttons.retain(|x| *x != b);
                    }
                }
                RcEv::Wheel { dx, dy } => {
                    if dy != 0 {
                        inputs.push(mouse(0, 0, MOUSEEVENTF_WHEEL, dy.clamp(-1200, 1200) as i32));
                    }
                    if dx != 0 {
                        inputs.push(mouse(0, 0, MOUSEEVENTF_HWHEEL, dx.clamp(-1200, 1200) as i32));
                    }
                }
                RcEv::Key { vk, down } if keyboard && !blocked_key(vk) => {
                    inputs.push(key(vk, down));
                    if down {
                        if !held_keys.contains(&vk) {
                            held_keys.push(vk);
                        }
                    } else {
                        held_keys.retain(|k| *k != vk);
                    }
                }
                RcEv::Key { .. } => {}
            }
        }
        if !inputs.is_empty() {
            send(&inputs);
            last_inject = Instant::now();
        }
    }
    // 结束时把还按着的键和鼠标键都松开
    let mut up: Vec<INPUT> = held_keys.iter().map(|k| key(*k, false)).collect();
    up.extend(held_buttons.iter().map(|b| mouse(0, 0, button_flag(*b, false), 0)));
    if !up.is_empty() {
        send(&up);
    }
}

#[cfg(not(windows))]
fn run(_rx: Receiver<Vec<RcEv>>, _area: CursorArea, _keyboard: bool, _stop: Arc<AtomicBool>, _revoked: Arc<AtomicBool>, _paused: Arc<AtomicU64>) {}

/// egui 的键 → Windows 虚拟键码（控制者这边用）
pub fn vk_of(k: eframe::egui::Key) -> Option<u16> {
    use eframe::egui::Key::*;
    Some(match k {
        A => 0x41, B => 0x42, C => 0x43, D => 0x44, E => 0x45, F => 0x46, G => 0x47, H => 0x48, I => 0x49, J => 0x4A, K => 0x4B, L => 0x4C, M => 0x4D,
        N => 0x4E, O => 0x4F, P => 0x50, Q => 0x51, R => 0x52, S => 0x53, T => 0x54, U => 0x55, V => 0x56, W => 0x57, X => 0x58, Y => 0x59, Z => 0x5A,
        Num0 => 0x30, Num1 => 0x31, Num2 => 0x32, Num3 => 0x33, Num4 => 0x34, Num5 => 0x35, Num6 => 0x36, Num7 => 0x37, Num8 => 0x38, Num9 => 0x39,
        F1 => 0x70, F2 => 0x71, F3 => 0x72, F4 => 0x73, F5 => 0x74, F6 => 0x75, F7 => 0x76, F8 => 0x77, F9 => 0x78, F10 => 0x79, F11 => 0x7A, F12 => 0x7B,
        ArrowLeft => 0x25, ArrowUp => 0x26, ArrowRight => 0x27, ArrowDown => 0x28,
        Escape => 0x1B, Tab => 0x09, Backspace => 0x08, Enter => 0x0D, Space => 0x20,
        Insert => 0x2D, Delete => 0x2E, Home => 0x24, End => 0x23, PageUp => 0x21, PageDown => 0x22,
        Minus => 0xBD, Plus | Equals => 0xBB, Comma => 0xBC, Period => 0xBE, Slash => 0xBF, Semicolon => 0xBA, Quote => 0xDE,
        OpenBracket => 0xDB, CloseBracket => 0xDD, Backslash => 0xDC, Backtick => 0xC0,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn mapping() {
        let r = (100, 50, 1921, 1081);
        assert_eq!(super::to_pixel(r, 0, 0), (100, 50));
        assert_eq!(super::to_pixel(r, 65535, 65535), (100 + 1920, 50 + 1080));
        assert!(super::blocked_key(0x5B) && !super::blocked_key(0x41));
        assert_eq!(super::vk_of(eframe::egui::Key::A), Some(0x41));
        assert_eq!(super::vk_of(eframe::egui::Key::F12), Some(0x7B));
    }
}
