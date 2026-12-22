//! 「共享什么」窗口（第 110-C-8 条）：先看缩略图选画面，再选「打游戏 / 看网页 / 省流量」之一，
//! 其余的收进「更多选项」。共享开始以后再打开，看到的是这次共享的详细情况。

use super::*;
use crate::icons::Icon;
use crate::theme::{self as th, BoldText};
use crate::video::ThumbSource;
use eframe::egui::{pos2, vec2, Align, Align2, Color32, Layout, Rect, RichText, Sense, Stroke, Vec2};
use std::collections::HashSet;
use voc_i18n::{tn, tr, trc};

/// 三种画质：名字、高度、帧率
const PRESETS: [(&str, u32, u32); 3] = [(tn!("打游戏"), 1080, 60), (tn!("看网页、文档"), 1080, 30), (tn!("省流量@@画质"), 720, 30)];
/// 预览图的大小（按屏幕像素，清楚一点）
const THUMB_MAX: (i32, i32) = (420, 236);

/// 来源的预览图：打开窗口、点「刷新」时在后台截一遍，关掉窗口就丢掉
#[derive(Default)]
pub(crate) struct Sources {
    opened: bool,
    more: bool,
    tex: HashMap<ThumbSource, egui::TextureHandle>,
    failed: HashSet<ThumbSource>,
    rx: Option<Receiver<(ThumbSource, Option<egui::ColorImage>)>>,
}

impl Sources {
    fn load(&mut self, ctx: &egui::Context, list: Vec<ThumbSource>) {
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx); // 上一轮没截完的不要了
        self.failed.clear();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new().name("share-previews".into()).spawn(move || {
            for src in list {
                let img = video::source_thumb(src, THUMB_MAX).map(|t| egui::ColorImage::from_rgba_unmultiplied([t.width, t.height], &t.rgba));
                if tx.send((src, img)).is_err() {
                    return; // 窗口关了 / 又刷新了
                }
                ctx.request_repaint();
            }
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else { return };
        while let Ok((src, img)) = rx.try_recv() {
            match img {
                Some(i) => {
                    self.tex.insert(src, ctx.load_texture(format!("src-{src:?}"), i, egui::TextureOptions::LINEAR));
                }
                None => {
                    self.failed.insert(src);
                }
            }
        }
    }
}

/// 共享来源选「摄像头」：列出摄像头，选上次用的（没有就第一个）
pub(crate) fn pick_camera_source(pick_cam: &mut bool, pick_win: &mut bool, cameras: &mut Vec<crate::camera::CamDevice>, share: &mut ShareConfig) {
    *pick_cam = true;
    *pick_win = false;
    *cameras = crate::camera::list();
    let last = share.camera_id.clone();
    share.camera = cameras.iter().find(|c| c.id == last).or(cameras.first()).cloned();
    if let Some(c) = &share.camera {
        share.camera_id = c.id.clone();
    }
}

/// 和我在同一个语音频道、解不了 AV1 的人（第 61 项；旧版本不报解码能力的也算解不了）
pub(crate) fn cannot_av1(s: &Session) -> Vec<String> {
    let my_ch = s.my_ch();
    s.users
        .iter()
        .filter(|u| u.id != s.user_id && my_ch.is_some() && u.channel_id == my_ch && !u.decoders.iter().any(|d| d == "av1"))
        .map(|u| u.name.clone())
        .collect()
}

/// 一张来源卡片：上面预览、下面名字
fn source_card(ui: &mut egui::Ui, w: f32, tex: Option<&egui::TextureHandle>, icon: Icon, empty: &str, label: &str, on: bool) -> egui::Response {
    const PIC: f32 = 98.0;
    let (r, resp) = ui.allocate_exact_size(vec2(w, PIC + 38.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(r, th::r_btn(), if resp.hovered() && !on { th::HOVER() } else { th::RAISED() });
    let pic = Rect::from_min_size(r.min + vec2(6.0, 6.0), vec2(w - 12.0, PIC));
    p.rect_filled(pic, th::r_ctl(), th::BORDER());
    match tex {
        Some(t) => {
            let s = t.size_vec2();
            let k = s.x / s.y.max(1.0);
            if (1.2..2.8).contains(&k) {
                super::room::cover(p, t, pic, th::r_ctl());
            } else {
                let z = (pic.width() / s.x.max(1.0)).min(pic.height() / s.y.max(1.0));
                p.image(t.id(), Rect::from_center_size(pic.center(), s * z), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
        None => {
            crate::icons::paint(p, Rect::from_center_size(pic.center() - vec2(0.0, if empty.is_empty() { 0.0 } else { 10.0 }), Vec2::splat(26.0)), icon, th::TEXT_FAINT());
            if !empty.is_empty() {
                let g = th::truncated(p, empty, th::regular(th::SMALL), th::TEXT_FAINT(), pic.width() - 12.0);
                p.galley(pos2(pic.center().x - g.size().x / 2.0, pic.center().y + 10.0), g, th::TEXT_FAINT());
            }
        }
    }
    let g = th::truncated(p, label, if on { th::bold(th::BODY) } else { th::regular(th::BODY) }, th::TEXT(), w - 20.0);
    p.galley(pos2(r.left() + 10.0, pic.bottom() + 6.0), g, th::TEXT());
    if on {
        p.rect_stroke(r, th::r_btn(), Stroke::new(2.5, th::ACCENT()), egui::StrokeKind::Inside);
    } else {
        th::focus_ring(ui, &resp, r, th::r_btn());
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 画质卡片：名字 + 一行小字
fn quality_card(ui: &mut egui::Ui, w: f32, title: &str, sub: &str, on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 58.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(r, th::r_btn(), if resp.hovered() && !on { th::HOVER() } else { th::RAISED() });
    let g = th::truncated(p, title, th::bold(th::BODY), th::TEXT(), w - 24.0);
    p.galley(pos2(r.left() + 12.0, r.top() + 10.0), g, th::TEXT());
    let g = th::truncated(p, sub, th::regular(th::SMALL), th::TEXT_DIM(), w - 24.0);
    p.galley(pos2(r.left() + 12.0, r.top() + 31.0), g, th::TEXT_DIM());
    if on {
        p.rect_stroke(r, th::r_btn(), Stroke::new(2.5, th::ACCENT()), egui::StrokeKind::Inside);
    } else {
        th::focus_ring(ui, &resp, r, th::r_btn());
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 共享声音走哪条线路（第 54 项；共享者统一选，和画面的线路分开）
fn share_audio_route_row(ui: &mut egui::Ui, route: &mut u8, p2p_only: bool) {
    th::row(ui, tr("共享声音的线路"), if p2p_only { tr("你选了「只通过 P2P 直连发送」：共享声音也只走直连") } else { "" }, |ui| {
        if p2p_only {
            ui.disable();
        }
        let opts = [(voice::SHARE_AUDIO_AUTO, tr("自动")), (voice::SHARE_AUDIO_SERVER, tr("服务器")), (voice::SHARE_AUDIO_DIRECT, tr("直连"))];
        let r = ui.scope(|ui| th::segmented(ui, route, &opts)).response;
        r.on_hover_text(tr("自动：跟你和他的语音走同一条线路，直连有一点丢包时两条路同时发（推荐）\n服务器：一律经服务器转发，多一点延迟，但不受直连丢包影响；占服务器带宽，每个观看者约 70 kbps\n直连：能打通直连的人一律直连发；打不通的人还是经服务器"));
    });
    if !voice::SERVER_SHARE_AUDIO_ROUTE.load(Ordering::Relaxed) && *route != voice::SHARE_AUDIO_AUTO && !p2p_only {
        th::warn_text(ui, tr("服务器版本较旧：要升级到 0.6.2 这个选项才生效，现在共享声音跟着画面的线路走"), th::YELLOW());
    }
}

impl App {
    pub(crate) fn ui_share(&mut self, ctx: &egui::Context) {
        if !self.show_share {
            if self.sources.opened {
                self.sources = Sources { more: self.sources.more, ..Default::default() };
            }
            return;
        }
        let Screen::Main(s) = &self.screen else { return };
        let av1_bad = cannot_av1(s);
        if self.sharer.is_none() && !self.sources.opened {
            self.sources.opened = true;
            self.reload_sources(ctx);
        }
        self.sources.poll(ctx);
        // 主界面压暗一点，注意力放在窗口上
        let full = ctx.content_rect();
        if self.glass_backdrop.is_none() {
            ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("share-dim"))).rect_filled(full, egui::CornerRadius::ZERO, Color32::from_black_alpha(if th::is_light() { 70 } else { 130 }));
        }
        let mut open = true;
        let mut start = false;
        let w = (full.width() - 32.0).min(660.0);
        egui::Window::new("share")
            .id(egui::Id::unique("share"))
            .title_bar(false)
            .resizable(false)
            .frame(th::pop_frame().inner_margin(egui::Margin::symmetric(if w < 500.0 { 14 } else { 22 }, 18)))
            // 一直在正中：以前只记第一次打开时的位置，窗口放大后再开就跑到左上角去了
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .constrain(true)
            .show(ctx, |ui| {
                ui.set_width(w - if w < 500.0 { 28.0 } else { 44.0 });
                let running = self.sharer.is_some();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(if running { tr("你正在共享") } else { tr("共享什么") }).b().size(th::H3));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        open &= !th::icon_button_sized(ui, Icon::Close, tr("关闭"), th::Tone::Normal, 32.0, 16.0).clicked();
                    });
                });
                ui.add_space(4.0);
                if running {
                    self.share_running(ui, &av1_bad, full.height(), &mut open);
                } else {
                    start = self.share_setup(ui, &av1_bad, full.height(), &mut open);
                }
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !egui::Popup::is_any_open(ctx) {
            open = false;
        }
        if start && self.start_share().is_ok() {
            open = false;
        }
        self.show_share = open;
    }

    /// 重新列出显示器、窗口，后台截预览图
    fn reload_sources(&mut self, ctx: &egui::Context) {
        if self.demo.active {
            // 截图用：不看真正的桌面
            self.monitors = vec!["显示器 1  2560×1440".into(), "显示器 2  1920×1080".into()];
            self.share_windows = ["三角洲行动", "浏览器", "记事本"].iter().enumerate().map(|(i, t)| video::ShareWindow { hwnd: i as isize + 1, title: t.to_string(), pid: 1, exe: "demo.exe".into() }).collect();
            if let Some(t) = sharex::demo_thumb(ctx, &mut self.sharex) {
                for k in [ThumbSource::Monitor(0), ThumbSource::Window(1)] {
                    self.sources.tex.insert(k, t.clone());
                }
            }
            self.sources.failed.extend([ThumbSource::Monitor(1), ThumbSource::Window(2), ThumbSource::Window(3)]);
            return;
        }
        self.monitors = video::monitor_names();
        self.share_windows = video::window_list();
        let screens = (0..self.monitors.len()).map(ThumbSource::Monitor);
        let wins = self.share_windows.iter().map(|w| ThumbSource::Window(w.hwnd));
        // 正在看的那一类先截
        let list = if self.share_pick_window { wins.chain(screens).collect() } else { screens.chain(wins).collect() };
        self.sources.load(ctx, list);
    }

    /// 还没开始：选画面、画质。返回 true = 点了「开始共享」
    fn share_setup(&mut self, ui: &mut egui::Ui, av1_bad: &[String], full_h: f32, open: &mut bool) -> bool {
        let mut start = false;
        // 共享什么（第 60-1 项）：整个显示器、一个窗口（切出去的微信、浏览器不会被看到）、摄像头
        let mut src: u8 = if self.share_pick_camera { 2 } else { self.share_pick_window as u8 };
        ui.horizontal(|ui| {
            let was = src;
            th::segmented(ui, &mut src, &[(0u8, tr("屏幕")), (1, tr("窗口")), (2, tr("摄像头"))]);
            if src != was {
                (self.share_pick_window, self.share_pick_camera) = (src == 1, src == 2);
                if src == 2 && !self.demo.active {
                    pick_camera_source(&mut self.share_pick_camera, &mut self.share_pick_window, &mut self.cameras, &mut self.cfg.share);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if th::icon_button(ui, Icon::Refresh, tr("重新列出来，换一批预览图"), th::Tone::Normal).clicked() {
                    match src {
                        2 => self.cameras = crate::camera::list(),
                        _ => {
                            let ctx = ui.ctx().clone();
                            self.reload_sources(&ctx);
                        }
                    }
                }
            });
        });
        ui.add_space(8.0);
        if src != 2 {
            self.cfg.share.camera = None;
        }
        if src != 1 {
            self.cfg.share.window = None;
        }
        // ---------------- 来源卡片
        let w = ui.available_width();
        let cols = if w < 460.0 { 2 } else { 3 };
        let cw = ((w - 10.0 * (cols as f32 - 1.0)) / cols as f32).floor();
        let grid_h = (full_h - 420.0).clamp(140.0, 296.0);
        egui::ScrollArea::vertical().id_salt(("share_src", src)).max_height(grid_h).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            let tex = |k: ThumbSource| self.sources.tex.get(&k);
            // 截不到的说明原因；还在截的先不写字
            let empty = |k: ThumbSource, why: &'static str| if self.sources.failed.contains(&k) { why } else { "" };
            match src {
                0 => {
                    for row in (0..self.monitors.len()).collect::<Vec<_>>().chunks(cols) {
                        ui.horizontal(|ui| {
                            for &i in row {
                                let k = ThumbSource::Monitor(i);
                                if source_card(ui, cw, tex(k), Icon::Screen, empty(k, tr("看不到预览")), &self.monitors[i], self.cfg.share.monitor == i).on_hover_text(&self.monitors[i]).clicked() {
                                    self.cfg.share.monitor = i;
                                }
                            }
                        });
                    }
                }
                1 => {
                    if self.share_windows.is_empty() {
                        ui.label(RichText::new(tr("没找到能共享的窗口。打开要共享的程序，再点右上角的刷新。")).color(th::TEXT_DIM()));
                    }
                    for row in self.share_windows.chunks(cols) {
                        ui.horizontal(|ui| {
                            for win in row {
                                let k = ThumbSource::Window(win.hwnd);
                                let on = self.cfg.share.window.as_ref().is_some_and(|c| c.hwnd == win.hwnd);
                                if source_card(ui, cw, tex(k), Icon::Screen, empty(k, tr("最小化了，看不到预览")), &win.title, on).on_hover_text(format!("{} — {}", win.title, win.exe)).clicked() {
                                    self.cfg.share.window = Some(win.clone());
                                }
                            }
                        });
                    }
                }
                _ => {
                    if self.cameras.is_empty() {
                        ui.label(RichText::new(tr("没找到摄像头。插上后点右上角的刷新。")).color(th::YELLOW()));
                    }
                    for row in self.cameras.chunks(cols) {
                        ui.horizontal(|ui| {
                            for c in row {
                                let on = self.cfg.share.camera.as_ref().is_some_and(|x| x.id == c.id);
                                if source_card(ui, cw, None, Icon::Camera, tr("开始后才会打开"), &c.name, on).on_hover_text(&c.name).clicked() {
                                    self.cfg.share.camera = Some(c.clone());
                                    self.cfg.share.camera_id = c.id.clone();
                                }
                            }
                        });
                    }
                }
            }
        });
        if src == 1 {
            ui.add_space(4.0);
            th::hint(ui, tr("只共享这个窗口：被别的窗口挡住也照样看得到它；最小化时观看者那边会提示。"));
        }
        // ---------------- 画质三选一
        ui.add_space(10.0);
        ui.label(RichText::new(tr("画质")).b().color(th::TEXT_DIM()));
        ui.add_space(4.0);
        let cur = (self.cfg.share.height, self.cfg.share.fps);
        let qw = ((w - 20.0) / 3.0).floor();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (name, h, fps) in PRESETS {
                if quality_card(ui, qw, trc(name), &tr!("{h}p，{fps} 帧", "h" => h, "fps" => fps), cur == (h, fps)).clicked() {
                    (self.cfg.share.height, self.cfg.share.fps) = (h, fps);
                }
            }
        });
        if !PRESETS.iter().any(|x| (x.1, x.2) == cur) {
            ui.add_space(2.0);
            th::hint(ui, &tr!("现在用的是你在「更多选项」里选的 {h}p，{fps} 帧", "h" => cur.0, "fps" => cur.1));
        }
        // ---------------- 两个常用开关
        ui.add_space(12.0);
        let can_audio = crate::loopback::supported();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.scope(|ui| {
                if !can_audio {
                    ui.disable();
                }
                ui.label(tr("共享声音"));
                th::switch(ui, &mut self.cfg.share_audio);
            })
            .response
            .on_hover_text(if can_audio { tr("游戏、视频的声音会一起发给正在看的人；队友的说话声、提示音不会被录进去。") } else { tr("共享电脑声音需要 Windows 11") });
            ui.add_space(16.0);
            ui.scope(|ui| {
                ui.label(tr("允许远程控制"));
                th::switch(ui, &mut self.cfg.share.allow_rc);
            })
            .response
            .on_hover_text(tr("打开后，观看的人可以请求控制你的鼠标（和键盘）。每次请求都会弹窗问你，默认拒绝；控制中随时按 Ctrl+Alt+Esc 收回。"));
        });
        // ---------------- 更多选项
        if self.sources.more {
            ui.add_space(8.0);
            let h = (full_h - 470.0).clamp(150.0, 420.0);
            egui::ScrollArea::vertical().id_salt("share_more").max_height(h).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_max_width(w - 12.0);
                self.share_more(ui, av1_bad, can_audio);
            });
        }
        // ---------------- 要提醒的
        // 系统不支持的截屏设置（第 79 项）：照样能共享，告诉共享者有什么不一样
        let limits = video::capture_limits();
        if !limits.is_empty() && src != 2 {
            ui.add_space(6.0);
            th::hint(ui, &tr!("你的 Windows 版本较旧，有几项截屏设置用不了（照样能共享）：{0}", "0" => limits.join(tr("；"))));
        }
        let eff = self.cfg.share.effective(self.cfg.low_bandwidth);
        if eff != self.cfg.share {
            th::warn_text(ui, &tr!("低带宽模式：实际按 {0} 共享", "0" => video::localize_desc(&eff.desc())), th::YELLOW());
        }
        if let Some(e) = self.share_error.clone() {
            ui.add_space(6.0);
            th::warn_text(ui, &e, th::RED());
        }
        // ---------------- 底部
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if th::link_button(ui, if self.sources.more { tr("收起更多选项") } else { tr("更多选项") }).clicked() {
                self.sources.more = !self.sources.more;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ok = match src {
                    0 => true,
                    1 => self.cfg.share.window.is_some(),
                    _ => self.cfg.share.camera.is_some(),
                };
                start = th::primary_button(ui, if src == 2 { tr("打开摄像头") } else { tr("开始共享") }, 104.0, ok)
                    .on_disabled_hover_text(if src == 1 { tr("先选一个窗口") } else { tr("先选一个摄像头") })
                    .clicked();
                if ui.add(egui::Button::new(tr("取消")).fill(th::RAISED()).corner_radius(th::r_btn()).min_size(vec2(72.0, 38.0))).clicked() {
                    *open = false;
                }
            });
        });
        start
    }

    /// 「更多选项」：分辨率、帧率、编码器、画中画、声音、线路
    fn share_more(&mut self, ui: &mut egui::Ui, av1_bad: &[String], can_audio: bool) {
        let c = &mut self.cfg.share;
        th::group_title(ui, tr("画面"));
        // 120 帧（试验，第 64 项）：只能 AV1；要有 AV1 硬件编码器、共享的屏幕刷新率要到 120 Hz
        let refresh = if self.demo.active {
            60
        } else {
            match &c.window {
                Some(w) => video::window_refresh(w.hwnd),
                None => video::monitor_refresh(c.monitor),
            }
        };
        let av1 = !self.demo.active && video::can_encode_av1();
        let can120 = av1 && refresh >= 119;
        th::group(ui, |ui| {
            th::row(ui, tr("分辨率"), "", |ui| th::segmented(ui, &mut c.height, &[(480, "480p"), (720, "720p"), (1080, "1080p")]));
            let why = if can120 {
                if c.fps > 60 { tr("120 帧是试验功能：只用 AV1（解不了 AV1 的人看不了），码率约为 60 帧的 1.6 倍；观看的人屏幕也要 120 Hz 才看得出差别。").to_string() } else { String::new() }
            } else if !av1 {
                tr("120 帧（试验）用不了：显卡没有 AV1 硬件编码").to_string()
            } else {
                tr!("120 帧（试验）用不了：共享的屏幕刷新率只有 {refresh} Hz（要 120 Hz 以上）", "refresh" => refresh)
            };
            let opts: Vec<(u32, &str)> = if can120 { vec![(30, "30"), (60, "60"), (120, "120")] } else { vec![(30, "30"), (60, "60")] };
            th::row(ui, tr("每秒帧数"), &why, |ui| th::segmented(ui, &mut c.fps, &opts));
            if !can120 && c.fps > 60 {
                c.fps = 60;
            }
            let eff = c.effective(self.cfg.low_bandwidth);
            let need = tr!("每位观看者约 {0} Mbps（H.264；AV1 约 {1}）", "0" => format!("{:.1}", eff.bitrate() as f32 / 1e6), "1" => format!("{:.1}", eff.bitrate_for(crate::mf::enc::Codec::Av1) as f32 / 1e6));
            let q: Vec<(u8, &str)> = video::QUALITIES.iter().enumerate().map(|(i, q)| (i as u8, tr(q.0))).collect();
            th::row(ui, tr("清晰度"), &need, |ui| th::segmented(ui, &mut c.quality, &q));
            let choices = if self.demo.active { vec![(String::new(), tr("自动").to_string())] } else { video::encoder_choices() };
            let cur = choices.iter().find(|x| x.0 == c.encoder).or(choices.first()).map(|x| x.1.clone()).unwrap_or_default();
            th::row(ui, tr("编码器"), "", |ui| {
                egui::ComboBox::from_id_salt("share-encoder").width(260.0).selected_text(cur).show_ui(ui, |ui| {
                    for (k, label) in &choices {
                        ui.selectable_value(&mut c.encoder, k.clone(), label);
                    }
                });
            });
            // 强制 AV1（第 61 项）：本机没有 AV1 硬件编码器就变灰
            if c.fps > 60 {
                c.force_av1 = true;
            }
            if !av1 {
                c.force_av1 = false;
            }
            let desc = if !av1 {
                tr("这台电脑的显卡没有 AV1 硬件编码（要 NVIDIA RTX 40 系、AMD RX 7000、Intel Arc 及以后），用不了").to_string()
            } else if c.force_av1 && !av1_bad.is_empty() {
                tr!("{0} 解不了 AV1，开着这项他们看不了你的共享", "0" => av1_bad.join(tr("、")))
            } else {
                tr("同样码率更清楚；解不了 AV1 的人看不了，他那边会写原因").to_string()
            };
            ui.scope(|ui| {
                if !av1 || c.fps > 60 {
                    ui.disable();
                }
                th::row_switch(ui, tr("强制用 AV1 编码"), &desc, &mut c.force_av1);
            });
        });
        // 画中画（第 104 项）：共享屏幕 / 窗口时把摄像头叠在画面角上，还是一路视频
        if !self.share_pick_camera {
            th::group_title(ui, tr("画中画"));
            th::group(ui, |ui| {
                let on = !c.pip_camera_id.is_empty();
                let cur = if on {
                    self.cameras.iter().find(|x| x.id == c.pip_camera_id).map(|x| x.name.clone()).unwrap_or_else(|| tr("摄像头").into())
                } else {
                    tr("不叠加").to_string()
                };
                let mut refresh = false;
                th::row(ui, tr("叠上摄像头"), tr("摄像头的小画面叠在共享画面的一角，大家看到的是同一个画面"), |ui| {
                    if th::icon_button(ui, Icon::Refresh, tr("重新找摄像头"), th::Tone::Normal).clicked() {
                        refresh = true;
                    }
                    let r = egui::ComboBox::from_id_salt("pip").width(210.0).selected_text(cur).show_ui(ui, |ui| {
                        if ui.selectable_label(!on, tr("不叠加")).clicked() {
                            c.pip_camera_id.clear();
                        }
                        for x in &self.cameras {
                            if ui.selectable_label(c.pip_camera_id == x.id, &x.name).clicked() {
                                c.pip_camera_id = x.id.clone();
                            }
                        }
                    });
                    refresh |= r.response.clicked() && self.cameras.is_empty();
                });
                if refresh {
                    self.cameras = crate::camera::list();
                }
                if !c.pip_camera_id.is_empty() {
                    th::row_ex(ui, tr("放在哪"), "", 340.0, |ui| th::segmented(ui, &mut c.pip_corner, &[(0u8, tr("左上")), (1, tr("右上")), (2, tr("左下")), (3, tr("右下"))]));
                    th::row(ui, tr("多大"), "", |ui| th::segmented(ui, &mut c.pip_size, &[(18u8, tr("小")), (25, tr("中")), (33, tr("大"))]));
                }
            });
        }
        if self.cfg.share_audio && can_audio {
            th::group_title(ui, tr("声音"));
            th::group(ui, |ui| {
                if self.share_pick_window && !self.share_pick_camera {
                    th::row_switch(ui, tr("只录这个窗口的声音"), tr("你自己放的音乐、其他软件的提示音不会被录进去。关掉 = 录除了 VOC 以外的全部声音"), &mut c.audio_app_only);
                }
                th::row_switch(ui, tr("立体声"), tr("左右声道分开发，游戏里听方位更准；伴奏也一样。128 kbps，关掉是 96 kbps"), &mut self.cfg.stream_stereo);
                share_audio_route_row(ui, &mut self.cfg.share_audio_route, c.p2p_only);
            });
        }
        th::group_title(ui, tr("流量和线路"));
        th::group(ui, |ui| {
            th::row_switch(ui, tr("画面变化小时少发"), tr("看网页、文档时省不少流量，代价是鼠标移动看起来没那么顺；游戏、视频照常满帧。要较新的 Windows 11"), &mut c.skip_static);
            th::row_switch(ui, tr("网络差时自动降低分辨率"), tr("比硬压码率清楚，网络好了自动升回来；看「原画」的人也会跟着变"), &mut c.auto_res);
            th::row_switch(ui, tr("快要堵的时候就先降码率"), tr("线路开始排队、还没丢包时就先降，减少卡顿；「原画」的码率也会跟着调"), &mut c.delay_bwe);
            th::row_switch(ui, tr("只通过 P2P 直连发送"), tr("什么都不经过服务器。和你打不通的人看不了；看的人多时可能占满你的上行"), &mut c.p2p_only);
        });
        th::group_title(ui, tr("给观看的人"));
        th::group(ui, |ui| {
            th::row_switch(ui, tr("允许在画面上画标注"), tr("他们可以画圈、画箭头、用激光笔指；画的东西显示在你的屏幕上，不会被录进共享画面"), &mut c.annot);
            th::row_switch(ui, tr("给没在看的人发缩略图"), tr("每 3 秒一张小图，约 10 KB，端到端加密；他们在房间里就能看到你在共享什么"), &mut c.thumbs);
        });
    }

    /// 正在共享：详细情况
    fn share_running(&mut self, ui: &mut egui::Ui, av1_bad: &[String], full_h: f32, open: &mut bool) {
        let mut clear = false;
        let mut stop = false;
        egui::ScrollArea::vertical().id_salt("share_run").max_height((full_h - 210.0).max(180.0)).auto_shrink([false, true]).show(ui, |ui| {
            ui.set_max_width(ui.available_width() - 6.0);
            let Some(sh) = &self.sharer else { return };
            let st = &sh.stats;
            let get = |a: &std::sync::atomic::AtomicU32| a.load(Ordering::Relaxed);
            let watchers = self.voice.current_link().map(|l| l.watcher_count()).unwrap_or(0);
            let val = |ui: &mut egui::Ui, label: &str, v: String, warn: bool, tip: &str| {
                th::row(ui, label, "", |ui| {
                    let r = ui.label(RichText::new(v).color(if warn { th::YELLOW() } else { th::TEXT() }));
                    if !tip.is_empty() {
                        r.on_hover_text(tip);
                    }
                });
            };
            th::group(ui, |ui| {
                val(ui, tr("共享的是"), video::localize_desc(&sh.cfg.desc()), false, "");
                if watchers == 0 {
                    val(ui, tr("观看"), tr("还没有人在看（没人看时不编码，不占流量）").into(), false, "");
                    return;
                }
                val(ui, tr("观看"), tr!("{watchers} 人", "watchers" => watchers), false, "");
                val(ui, tr("分辨率"), format!("{} × {}", get(&st.width), get(&st.height)), false, "");
                val(ui, tr("帧率"), tr!("{0} fps（采集 {1}）", "0" => get(&st.fps), "1" => get(&st.capture_fps)), false, &tr!("系统这一秒给了 {0} 帧画面。系统只在屏幕内容变化时给帧：比所选帧率低，说明屏幕 / 游戏本身就没那么多帧，不是 VOC 丢的", "0" => get(&st.source_fps)));
                let mbps = format!("{:.1}", get(&st.kbps) as f32 / 1000.0);
                let fec = match get(&st.fec_pct) {
                    0 => String::new(),
                    p => tr!(" · 有丢包，已加 {p}% 冗余", "p" => p),
                };
                let (auto_h, pct) = (get(&st.auto_height), get(&st.rate_pct));
                if auto_h > 0 {
                    val(ui, tr("码率"), tr!("{mbps} Mbps · 网络拥堵，已自动降到 {auto_h}P{fec}", "mbps" => mbps, "auto_h" => auto_h, "fec" => fec), true, "");
                } else if pct < 100 && get(&st.low_watchers) > 0 {
                    val(ui, tr("码率"), tr!("{mbps} Mbps · 流畅层已自动降到 {pct}%{fec}", "mbps" => mbps, "pct" => pct, "fec" => fec), true, "");
                } else {
                    val(ui, tr("码率"), format!("{mbps} Mbps{fec}"), !fec.is_empty(), "");
                }
                let skipped = get(&st.static_skipped);
                if skipped > 0 {
                    val(ui, tr("省流量"), tr!("画面变化小，每秒少发 {skipped} 帧", "skipped" => skipped), false, "");
                }
                val(ui, tr("编码"), tr!("{0} · {1} ms/帧", "0" => st.encoder.lock().unwrap(), "1" => get(&st.encode_ms)), false, "");
                let pipe = st.pipeline.lock().unwrap().clone();
                let tip = if pipe == tr("显卡直通") {
                    tr("画面全程在显卡上缩放、转换、编码，不拷回内存，打游戏时也不抢 CPU")
                } else {
                    tr("画面拷回内存用 CPU 转换（编码器和显示器不在同一块显卡上、或用软件编码时）")
                };
                val(ui, tr("画面处理"), pipe, false, tip);
            });
            if let Some(w) = &self.share_bw_warn {
                th::warn_text(ui, w, th::YELLOW());
            }
            if sh.cfg.force_av1 && !av1_bad.is_empty() {
                th::warn_text(ui, &tr!("强制 AV1：{0} 解不了，看不了你的共享", "0" => av1_bad.join(tr("、"))), th::YELLOW());
            }
            if let Some(e) = st.error.lock().unwrap().as_ref() {
                th::warn_text(ui, e, th::RED());
            }
            let (p2p_only, annot) = (sh.cfg.p2p_only, sh.cfg.annot);
            if self.cfg.share_audio && crate::loopback::supported() {
                th::group_title(ui, tr("声音"));
                th::group(ui, |ui| {
                    th::row_switch(ui, tr("立体声"), tr("左右声道分开发，游戏里听方位更准；伴奏也一样。128 kbps，关掉是 96 kbps"), &mut self.cfg.stream_stereo);
                    share_audio_route_row(ui, &mut self.cfg.share_audio_route, p2p_only);
                });
            }
            // 画笔标注（第 98-61 项）：屏幕上有人画的东西时可以一键清掉
            if annot {
                let n = self.sharex.my_board.strokes.len();
                th::group(ui, |ui| {
                    th::row(ui, tr("大家画的标注"), tr("显示在你的屏幕上，不会录进共享画面"), |ui| {
                        if n > 0 && th::soft_button(ui, tr("全部清除"), 0.0).clicked() {
                            clear = true;
                        }
                        ui.label(RichText::new(tr!("{0} 笔", "0" => n)).color(th::TEXT_DIM()));
                    });
                });
                if self.sharex.overlay.as_ref().is_some_and(|o| o.unsupported.load(Ordering::Relaxed)) {
                    th::warn_text(ui, tr("这个版本的 Windows 不能把标注层排除在截屏之外（要 Windows 10 2004 以上），所以你的屏幕上不显示标注；观看者那边照常能看到。"), th::YELLOW());
                }
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                stop = th::danger_button(ui, tr("停止共享"), 104.0).clicked();
                if th::soft_button(ui, tr("关闭"), 72.0).clicked() {
                    *open = false;
                }
            });
        });
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        if clear {
            self.clear_my_annots();
        }
        if stop {
            self.stop_share();
            *open = false;
        }
    }
}
