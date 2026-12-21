//! 网络质量（第 98-93 / 94 / 95 项）：
//! - 每秒记一次：到服务器的往返和丢包、和每个直连队友的往返 / 丢包 / 抖动，只在内存里存 10 分钟，画成曲线；
//! - 每个人名字旁的信号格：按「收他的声音」丢了多少（补出来的帧）和抖动算；
//! - Windows 标成「按流量计费」的网络（手机热点通常会被标上）自动开低带宽模式，离开后恢复。

use super::*;
use crate::theme as th;
use eframe::egui::{RichText, Vec2};
use std::collections::VecDeque;
use voc_i18n::tr;

/// 存多少秒
const KEEP: usize = 600;

#[derive(Clone, Copy, Default)]
pub(crate) struct Sample {
    pub rtt: u32,
    /// 丢包（%）
    pub loss: f32,
    pub jitter: f32,
}

#[derive(Default)]
pub(crate) struct NetHist {
    last: Option<std::time::Instant>,
    pub server: VecDeque<Sample>,
    pub peers: HashMap<u32, VecDeque<Sample>>,
    /// 收某人声音：上一秒的 (总帧数, 补出来的帧数)、平滑后的丢包率（%）、最近一次收到声音的时刻
    rx_prev: HashMap<u32, (u32, u32)>,
    rx_loss: HashMap<u32, (f32, std::time::Instant)>,
    /// 计费网络（第 98-95 项）：上次检查、低带宽模式是不是我们自动开的
    metered_checked: Option<std::time::Instant>,
    pub metered: bool,
    pub auto_low: bool,
}

fn push(q: &mut VecDeque<Sample>, s: Sample) {
    q.push_back(s);
    while q.len() > KEEP {
        q.pop_front();
    }
}

/// 信号格（0～3 格）、颜色：丢包 > 15% 或抖动 > 80 ms 红；> 5% 或 > 40 ms 黄；否则绿
pub(crate) fn signal_level(loss: f32, jitter: f32) -> (u8, egui::Color32) {
    if loss > 15.0 || jitter > 80.0 {
        (1, th::RED())
    } else if loss > 5.0 || jitter > 40.0 {
        (2, th::YELLOW())
    } else {
        (3, th::GREEN())
    }
}

/// Windows 是否把当前联网标成按流量计费（或漫游、快到流量上限）
#[cfg(windows)]
fn metered_now() -> bool {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
    let Ok(p) = NetworkInformation::GetInternetConnectionProfile() else { return false };
    let Ok(c) = p.GetConnectionCost() else { return false };
    let kind = c.NetworkCostType().unwrap_or(NetworkCostType::Unknown);
    matches!(kind, NetworkCostType::Fixed | NetworkCostType::Variable)
        || c.Roaming().unwrap_or(false)
        || c.ApproachingDataLimit().unwrap_or(false)
        || c.OverDataLimit().unwrap_or(false)
}

#[cfg(not(windows))]
fn metered_now() -> bool {
    false
}

impl App {
    /// 每秒一次（在后台循环里调）：记曲线、算每个人的信号、查计费网络
    pub(crate) fn net_tick(&mut self) {
        let now = std::time::Instant::now();
        if self.net.last.is_some_and(|t| now.duration_since(t) < Duration::from_secs(1)) {
            return;
        }
        self.net.last = Some(now);
        self.metered_tick(now);
        // 演示模式（截图用）：假的曲线和信号
        if self.demo.active {
            if self.net.server.is_empty() {
                for i in 0..KEEP {
                    let t = i as f32;
                    let bad = (380..430).contains(&i);
                    push(&mut self.net.server, Sample { rtt: (48.0 + 6.0 * (t * 0.05).sin() + if bad { 90.0 } else { 0.0 }) as u32, loss: if bad { 8.0 + (t % 7.0) } else if i % 97 == 0 { 2.0 } else { 0.0 }, jitter: 0.0 });
                }
                for (id, l) in [(2u32, 0.5f32), (3, 7.0), (4, 1.0), (5, 18.0)] {
                    self.net.rx_loss.insert(id, (l, now));
                }
            }
            for v in self.net.rx_loss.values_mut() {
                v.1 = now;
            }
            return;
        }
        if !matches!(self.screen, Screen::Main(_)) {
            return;
        }
        let link = self.voice.current_link();
        let rtt = self.voice.ping_ms.load(Ordering::Relaxed);
        let loss = link.as_ref().map(|l| l.voice_path_loss()).unwrap_or(0).max(voice::LISTEN_LOSS.load(Ordering::Relaxed));
        push(&mut self.net.server, Sample { rtt, loss: loss as f32, jitter: 0.0 });
        if let Some(l) = &link {
            for (id, q) in l.direct_peers() {
                push(self.net.peers.entry(id).or_default(), Sample { rtt: q.rtt_ms, loss: q.loss_pct as f32, jitter: q.jitter_ms as f32 });
            }
        }
        // 收声音的丢包：这一秒补出来的帧 / 总帧
        let rx = self.voice.voice_rx.lock().unwrap().clone();
        for (id, (frames, concealed)) in rx {
            let (pf, pc) = self.net.rx_prev.insert(id, (frames, concealed)).unwrap_or((frames, concealed));
            let (df, dc) = (frames.wrapping_sub(pf), concealed.wrapping_sub(pc));
            if df > 0 && df < 10_000 {
                let l = dc as f32 * 100.0 / df as f32;
                let e = self.net.rx_loss.entry(id).or_insert((l, now));
                *e = (e.0 * 0.7 + l * 0.3, now);
            }
        }
        // 走了的人不留
        if let Screen::Main(s) = &self.screen {
            let ids: std::collections::HashSet<u32> = s.users.iter().map(|u| u.id).collect();
            self.net.peers.retain(|id, _| ids.contains(id));
            self.net.rx_loss.retain(|id, _| ids.contains(id));
            self.net.rx_prev.retain(|id, _| ids.contains(id));
        }
    }

    /// 计费网络（第 98-95 项）：每 15 秒看一次；进了计费网络自动开低带宽模式，离开时只撤销我们自己开的
    fn metered_tick(&mut self, now: std::time::Instant) {
        if self.net.metered_checked.is_some_and(|t| now.duration_since(t) < Duration::from_secs(15)) || self.demo.active || self.test_mode {
            return;
        }
        self.net.metered_checked = Some(now);
        let m = metered_now();
        if m == self.net.metered {
            return;
        }
        self.net.metered = m;
        crate::applog::log(format!("网络：{}", if m { "按流量计费" } else { "不计费" }));
        if !self.cfg.auto_low_metered {
            return;
        }
        if m && !self.cfg.low_bandwidth {
            self.cfg.low_bandwidth = true;
            self.net.auto_low = true;
            crate::audio::LOW_BANDWIDTH.store(true, Ordering::Relaxed);
            self.note_system(tr("检测到按流量计费的网络（例如手机热点），已自动打开低带宽模式；离开后自动关回。可以在 设置 → 网络 里关掉这个自动切换。").into());
        } else if !m && self.net.auto_low {
            self.cfg.low_bandwidth = false;
            self.net.auto_low = false;
            crate::audio::LOW_BANDWIDTH.store(false, Ordering::Relaxed);
            self.note_system(tr("已离开按流量计费的网络，低带宽模式自动关回。").into());
        }
    }

    /// 在频道聊天里加一行系统提示
    fn note_system(&mut self, text: String) {
        if let Screen::Main(s) = &mut self.screen {
            s.chat.push(ChatLine::System(text));
        }
    }

    /// 某人的信号：(丢包 %, 抖动 ms)；最近 10 秒没收到他的声音时 None
    pub(crate) fn signal_of(&self, id: u32) -> Option<(f32, f32)> {
        let (loss, at) = *self.net.rx_loss.get(&id)?;
        if at.elapsed() > Duration::from_secs(10) {
            return None;
        }
        let jitter = self.mixer.lock().unwrap().base_buffer_ms(id).map(|b| (b - 20.0).max(0.0)).unwrap_or(0.0);
        Some((loss, jitter))
    }

    /// 设置 → 网络：到服务器的曲线
    pub(crate) fn ui_net_graph(&mut self, ui: &mut egui::Ui) {
        th::section(ui, tr("网络质量（最近 10 分钟）"));
        if self.net.server.is_empty() {
            th::hint(ui, tr("登录服务器后开始记录"));
            return;
        }
        net_chart(ui, &self.net.server, false);
        th::hint(ui, tr("蓝线：到服务器的往返时间；红色：丢包。只记在内存里，关掉 VOC 就没了。右键某个人可以看你和他之间的曲线。"));
    }

    /// 右键某人 →「网络曲线」打开的小窗口
    pub(crate) fn ui_peer_graph(&mut self, ctx: &egui::Context) {
        let Some(id) = self.net_graph_for else { return };
        let Screen::Main(s) = &self.screen else {
            self.net_graph_for = None;
            return;
        };
        let name = s.name_of(id);
        let mut open = true;
        egui::Window::new(RichText::new(tr!("和 {0} 之间的网络", "0" => name)).strong())
            .id(egui::Id::unique("peer_graph"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(440.0);
                match self.net.peers.get(&id) {
                    Some(q) if !q.is_empty() => {
                        net_chart(ui, q, true);
                        th::hint(ui, tr("直连线路：蓝线往返时间、黄线抖动、红色丢包。"));
                    }
                    _ => th::hint(ui, tr("你们之间没有直连，声音经服务器（或队友）转发：看 设置 → 网络 里到服务器的曲线。")),
                }
                if let Some((loss, jitter)) = self.signal_of(id) {
                    ui.label(tr!("收他的声音：丢包约 {0}% · 抖动约 {1} ms", "0" => format!("{loss:.1}"), "1" => format!("{jitter:.0}")));
                }
            });
        if !open {
            self.net_graph_for = None;
        }
    }
}

/// 画曲线：往返时间（蓝，左边刻度）、抖动（黄，同一刻度）、丢包（红色竖条，0～30%）
fn net_chart(ui: &mut egui::Ui, q: &VecDeque<Sample>, with_jitter: bool) {
    let w = ui.available_width().min(520.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 120.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, egui::CornerRadius::same(8), th::BG_BASE());
    let max_rtt = q.iter().map(|s| s.rtt.max(s.jitter as u32)).max().unwrap_or(0).max(50) as f32 * 1.15;
    let n = KEEP as f32;
    let x_of = |i: usize| rect.right() - (q.len() - 1 - i) as f32 / n * rect.width();
    let y_of = |v: f32| rect.bottom() - 4.0 - (v / max_rtt).min(1.0) * (rect.height() - 8.0);
    for (i, s) in q.iter().enumerate() {
        if s.loss > 0.0 {
            let h = (s.loss / 30.0).min(1.0) * (rect.height() - 8.0);
            let x = x_of(i);
            p.line_segment([egui::pos2(x, rect.bottom() - 4.0), egui::pos2(x, rect.bottom() - 4.0 - h)], egui::Stroke::new(1.5, th::RED().gamma_multiply(0.7)));
        }
    }
    let line = |f: &dyn Fn(&Sample) -> f32, c: egui::Color32| {
        let pts: Vec<egui::Pos2> = q.iter().enumerate().map(|(i, s)| egui::pos2(x_of(i), y_of(f(s)))).collect();
        if pts.len() >= 2 {
            p.add(egui::Shape::line(pts, egui::Stroke::new(1.5, c)));
        }
    };
    line(&|s| s.rtt as f32, th::ACCENT_HOVER());
    if with_jitter {
        line(&|s| s.jitter, th::YELLOW());
    }
    p.text(rect.left_top() + Vec2::new(6.0, 4.0), egui::Align2::LEFT_TOP, format!("{:.0} ms", max_rtt), egui::FontId::proportional(11.0), th::TEXT_FAINT());
    p.text(rect.left_bottom() + Vec2::new(6.0, -4.0), egui::Align2::LEFT_BOTTOM, tr("10 分钟前"), egui::FontId::proportional(11.0), th::TEXT_FAINT());
    p.text(rect.right_bottom() + Vec2::new(-6.0, -4.0), egui::Align2::RIGHT_BOTTOM, tr("现在"), egui::FontId::proportional(11.0), th::TEXT_FAINT());
    // 悬停：那一秒的数字
    if let Some(pos) = resp.hover_pos() {
        let back = ((rect.right() - pos.x) / rect.width() * n).round() as usize;
        if back < q.len() {
            let s = q[q.len() - 1 - back];
            let text = if with_jitter {
                tr!("{0} 秒前：往返 {1} ms · 抖动 {2} ms · 丢包 {3}%", "0" => back, "1" => s.rtt, "2" => format!("{:.0}", s.jitter), "3" => format!("{:.0}", s.loss))
            } else {
                tr!("{0} 秒前：往返 {1} ms · 丢包 {2}%", "0" => back, "1" => s.rtt, "2" => format!("{:.0}", s.loss))
            };
            resp.on_hover_text(text);
        }
    }
}

/// 名字旁的三格信号（第 98-94 项）
pub(crate) fn signal_bars(ui: &mut egui::Ui, loss: f32, jitter: f32) -> egui::Response {
    let (lvl, c) = signal_level(loss, jitter);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(14.0, 12.0), egui::Sense::hover());
    let p = ui.painter();
    for k in 0..3u8 {
        let h = 4.0 + k as f32 * 4.0;
        let r = egui::Rect::from_min_max(egui::pos2(rect.left() + k as f32 * 5.0, rect.bottom() - h), egui::pos2(rect.left() + k as f32 * 5.0 + 3.0, rect.bottom()));
        p.rect_filled(r, egui::CornerRadius::same(1), if k < lvl { c } else { th::BORDER() });
    }
    resp.on_hover_text(tr!("收他的声音：丢包约 {0}% · 抖动约 {1} ms", "0" => format!("{loss:.1}"), "1" => format!("{jitter:.0}")))
}

/// 前台是不是全屏程序（第 98-22 项）：Windows 报告「全屏 Direct3D 程序 / 忙（全屏）」，或前台窗口盖满它所在的屏幕（无边框全屏）。
/// VOC 自己、桌面不算
#[cfg(windows)]
pub(crate) fn fullscreen_foreground() -> bool {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN};
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId};
    unsafe {
        if let Ok(st) = SHQueryUserNotificationState() {
            if st == QUNS_RUNNING_D3D_FULL_SCREEN || st == QUNS_BUSY {
                return true;
            }
        }
        let w = GetForegroundWindow();
        if w.is_invalid() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pid == std::process::id() {
            return false;
        }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(w, &mut cls) as usize;
        let cls = String::from_utf16_lossy(&cls[..n.min(cls.len())]);
        if matches!(cls.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(w, &mut r).is_err() {
            return false;
        }
        let mon = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return false;
        }
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

#[cfg(not(windows))]
pub(crate) fn fullscreen_foreground() -> bool {
    false
}

impl App {
    /// 降噪插件用到一半出错时马上告诉用户（第 108-12 项）：以前没降噪了也不知道
    fn check_denoise(&mut self) {
        if self.denoise_status.is_err() {
            return;
        }
        let err = self.denoise.try_lock().ok().and_then(|s| s.as_ref().and_then(|d| d.error()));
        if let Some(e) = err {
            self.notices.push(e.clone());
            self.denoise_status = Err(e);
        }
    }

    /// 每 2 秒看一次前台是不是全屏游戏（第 98-22 项）
    pub(crate) fn game_tick(&mut self) {
        if self.demo.active || self.game_checked.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.game_checked = std::time::Instant::now();
        self.check_denoise();
        let on = self.cfg.game_mode_auto && fullscreen_foreground();
        if on != self.game_mode {
            self.game_mode = on;
            crate::applog::log(if on { "游戏模式：开（前台是全屏程序）" } else { "游戏模式：关" });
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn signal_thresholds() {
        assert_eq!(super::signal_level(0.0, 10.0).0, 3);
        assert_eq!(super::signal_level(6.0, 10.0).0, 2);
        assert_eq!(super::signal_level(2.0, 50.0).0, 2);
        assert_eq!(super::signal_level(20.0, 10.0).0, 1);
        assert_eq!(super::signal_level(0.0, 90.0).0, 1);
    }
}
