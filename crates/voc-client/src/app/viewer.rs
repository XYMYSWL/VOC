//! 看别人的共享（第 110 项）：画面本身、画面上的按钮、画质和线路菜单、独立窗口、全屏。
//! 房间中间的大画面（room.rs）、独立窗口、全屏三处共用这里的零件；画面上的东西都用固定的深底白字，不跟主题走。

use super::*;
use crate::icons::{Icon, Slot, Tint};
use crate::theme::{self as th, BoldText};
use eframe::egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Rect, RichText, Sense, Stroke, UiBuilder, Vec2};
use voc_i18n::tr;

/// 画面上浮着的小块：半透明的深底
const CHROME: Color32 = Color32::from_rgba_premultiplied(10, 11, 14, 206);
const CHROME_DIM: Color32 = Color32::from_rgb(0xC9, 0xCD, 0xD3);
/// 鼠标停在画面上不动多久，按钮就藏起来
const HIDE_AFTER: Duration = Duration::from_millis(2500);

/// 取解码好的最新一帧；换上了新的一帧就记下时间（实际显示帧数，第 56-a 项）
pub(crate) fn refresh_viewer(ctx: &egui::Context, id: u32, v: &mut crate::app::Viewer) {
    let now = std::time::Instant::now();
    let fresh = {
        let f = v.view.frame.lock().unwrap();
        match f.as_ref() {
            Some(f) if f.seq != v.seq => {
                match &f.nv12 {
                    // 显卡上转颜色：只记下这一帧，画的时候交给着色器
                    Some(d) => v.gpu = Some(crate::nv12view::Nv12 { width: f.width as u32, height: f.height as u32, data: d.clone(), seq: f.seq }),
                    None => {
                        v.gpu = None;
                        let img = egui::ColorImage::from_rgba_unmultiplied([f.width, f.height], &f.rgba);
                        match &mut v.tex {
                            Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                            None => v.tex = Some(ctx.load_texture(format!("screen-{id}"), img, egui::TextureOptions::LINEAR)),
                        }
                    }
                }
                v.seq = f.seq;
                v.size = (f.width, f.height);
                Some(now.duration_since(f.at).as_secs_f32() * 1000.0)
            }
            _ => None,
        }
    };
    if let Some(wait) = fresh {
        v.shown.push_back(now);
        v.paint_ms = if v.paint_ms == 0.0 { wait } else { v.paint_ms * 0.9 + wait * 0.1 };
    }
    while v.shown.front().is_some_and(|t| now.duration_since(*t) > std::time::Duration::from_secs(1)) {
        v.shown.pop_front();
    }
}

/// 共享声音跟着画面的缓冲晚一点（第 78 项，音画同步）：画面比到达多等了 W ms，声音自己的抖动缓冲已经晚了 B ms，
/// 再额外加 W − B（不够就不加）。变化不到 5 ms 不改，免得来回抖
fn sync_share_audio(mixer: &Arc<std::sync::Mutex<crate::audio::Mixer>>, id: u32, view: &crate::video::View) {
    let sid = crate::audio::stream_mixer_id(voc_proto::udp::SHARE_AUDIO, id);
    let wait = view.av_wait_ms.load(Ordering::Relaxed) as f32;
    let mut m = mixer.lock().unwrap();
    let want = if wait > 0.0 { (wait - m.base_buffer_ms(sid).unwrap_or(70.0)).max(0.0) } else { 0.0 };
    let cur = m.extra_delay(sid);
    if (want - cur).abs() >= 5.0 || (want == 0.0 && cur > 0.0) {
        m.set_extra_delay(sid, want);
    }
}

/// 画面现在的情况：标题上的短句、悬停的详细数字
pub(crate) struct Stats {
    /// 「1080p，60 帧」这样的一句
    pub short: String,
    pub tip: String,
    /// 在掉帧 / 忽快忽慢 / 没收到画面
    pub warn: bool,
    pub route_txt: &'static str,
    pub route_tip: String,
}

fn stats(id: u32, v: &mut Viewer, voice: &Arc<crate::voice::VoiceState>) -> Stats {
    let info = v.info.clone();
    let desc = info.desc.clone();
    let (shown_fps, jitter) = v.shown_stats();
    // 每秒更新一次这一秒的收包情况（掉帧原因用）
    if let Some((now_st, _, _)) = voice.video.rx_stats(id) {
        match v.rx_prev {
            Some((prev, at)) if at.elapsed() >= std::time::Duration::from_secs(1) => {
                let lost = now_st.data_lost.saturating_sub(prev.data_lost) as f32;
                let total = now_st.data_total.saturating_sub(prev.data_total).max(1) as f32;
                v.rates = th::ViewRates {
                    rx_fps: v.view.rx_fps.load(Ordering::Relaxed),
                    // 实际换上屏幕的帧数（不是解码交出的帧数，第 56-a 项）
                    shown_fps,
                    loss_pct: lost * 100.0 / total,
                    gaps: now_st.gaps.saturating_sub(prev.gaps),
                    fec: now_st.fec_recovered.saturating_sub(prev.fec_recovered),
                    rtx: now_st.rtx_recovered.saturating_sub(prev.rtx_recovered),
                };
                v.rx_prev = Some((now_st, std::time::Instant::now()));
            }
            None => v.rx_prev = Some((now_st, std::time::Instant::now())),
            _ => {}
        }
    }
    let sinfo = v.view.sharer_info.lock().unwrap().filter(|(_, t)| t.elapsed() < std::time::Duration::from_secs(3)).map(|(i, _)| i);
    let why = th::drop_reason(sinfo.as_ref(), &v.rates);
    let mut tip = String::new();
    if let Some(i) = &sinfo {
        tip.push_str(&tr!("共享者：选了 {0} 帧 · 屏幕 / 游戏给了 {1} 帧 · 采集 {2} 帧 · 编码发出 {3} 帧\n  画面没变少发 {4} 帧 · 码率控制跳过 {5} 帧 · 每帧编码 {6} ms · 码率 {7} Mbps（设定值的 {8}%）{9}\n", "0" => i.target_fps, "1" => i.source_fps, "2" => i.capture_fps, "3" => i.sent_fps, "4" => i.static_skipped, "5" => i.rate_skipped, "6" => i.encode_ms, "7" => format!("{:.1}", i.kbps as f32 / 1000.0), "8" => i.rate_pct, "9" => if i.congested { " · 上行拥塞" } else { "" }));
    } else {
        tip.push_str(tr("共享者是旧版本，看不到他那边的采集 / 编码帧数\n"));
    }
    let r = v.rates;
    tip.push_str(&tr!("你这边：收到 {0} 帧 · 解码交出 {1} 帧 · 实际显示 {2} 帧 · 画面间隔抖动 {3} ms\n  原始丢包 {4}% · 冗余救回 {5} 片 · 补发收回 {6} 片 · 放弃 {7} 帧", "0" => r.rx_fps, "1" => v.view.fps.load(Ordering::Relaxed), "2" => shown_fps, "3" => format!("{:.0}", jitter), "4" => format!("{:.1}", r.loss_pct), "5" => r.fec, "6" => r.rtx, "7" => r.gaps));
    // 大概的延迟：共享者编码 + 单程网络（往返的一半）+ 本机解码 + 等着画上屏幕（第 36-6 / 56-a 项）
    let rtt = voice.video.rx_stats(id).map(|s| s.2).unwrap_or(0);
    let show = v.view.show_ms.load(Ordering::Relaxed);
    let paint = v.paint_ms.round() as u32;
    let buf_wait = v.view.av_wait_ms.load(Ordering::Relaxed);
    let lat = sinfo.map(|i| i.encode_ms as u32).unwrap_or(0) + rtt / 2 + show + paint + buf_wait;
    tip.push_str(&tr!("\n延迟大约 {lat} ms（共享者编码 + 网络单程约 {0} ms + 缓冲 {buf_wait} ms + 本机解码 {show} ms + 等着画上屏幕 {paint} ms；不含截屏和显示器本身）", "lat" => lat, "0" => rtt / 2, "buf_wait" => buf_wait, "show" => show, "paint" => paint));
    if let Some(w) = &why {
        tip = tr!("掉帧原因：{w}\n\n{tip}", "w" => w, "tip" => tip);
    }
    let dec = v.view.decoder.lock().unwrap().clone();
    let route_now = voice.video_direct(id);
    let route_txt = match route_now {
        Some(true) => tr("直连"),
        // 经别的观看者转来的（只走 P2P 时不会经服务器）
        Some(false) if info.p2p_only => tr("经队友转发"),
        Some(false) => tr("经服务器"),
        None => tr("没收到画面"),
    };
    let route_tip = th::video_route_explain(route_now, voice.current_link().and_then(|l| l.direct_peers().get(&id).copied()).as_ref(), v.route, info.p2p_only);
    let full_tip = tr!("{tip}\n\n分辨率 {0}×{1} · 解码 {2} · 端到端加密 · 画面线路：{route_txt}{3}", "tip" => tip, "0" => v.size.0, "1" => v.size.1, "2" => if dec.is_empty() { "-" } else { dec.as_str() }, "route_txt" => route_txt, "3" => if info.p2p_only { " · 共享者设置了只走 P2P" } else { "" });
    let warn = why.is_some() || jitter > 8.0 || route_now.is_none();
    let short = if v.size.0 == 0 { desc } else { tr!("{desc}，现在 {shown_fps} 帧，约 {lat} ms", "desc" => desc, "shown_fps" => shown_fps, "lat" => lat) };
    Stats { short, tip: full_tip, warn, route_txt, route_tip }
}

/// 看不了 / 看着不对时的说明，写在画面左上角
fn notes(id: u32, v: &Viewer, voice: &Arc<crate::voice::VoiceState>) -> Vec<String> {
    let info = &v.info;
    let sinfo = v.view.sharer_info.lock().unwrap().filter(|(_, t)| t.elapsed() < std::time::Duration::from_secs(3)).map(|(i, _)| i);
    let mut out: Vec<String> = Vec::new();
    // 共享者开了 120 帧、这台电脑的屏幕显示不了那么多（第 64 项）
    if let Some(t) = sinfo.map(|i| i.target_fps as u32).filter(|t| *t > 60) {
        let r = video::max_refresh();
        if r + 1 < t {
            out.push(tr!("对方在用 {t} 帧共享（试验），你的屏幕最多显示 {r} 帧", "t" => t, "r" => r));
        }
    }
    // 共享的是窗口：最小化 / 关掉了（第 60-1 项）
    match sinfo.map(|i| i.window_state) {
        Some(1) => {
            out.push(tr("共享的窗口被最小化了，对方把它恢复后画面就会回来").into());
        }
        Some(2) => {
            out.push(tr("共享的窗口已经关了").into());
        }
        _ => {}
    }
    // 选项冲突时以更保守的一方为准，并说明原因（第 46 / 44 项）
    if info.p2p_only && voice.video_direct(id).is_none() {
        let why = if v.route == 2 {
            tr("共享者设置了「只走 P2P」，而你选了画面「服务器」：两边都按更保守的来，这样看不了。改选「自动」或「P2P」试试。")
        } else {
            tr("共享者设置了「只走 P2P」（画面不经服务器），你和他之间还没打通直连，也没有别的观看者能转给你。打洞成功后会自动出画面。")
        };
        out.push(why.into());
    }
    out
}

/// ⚙ 里的内容：画质、线路、播放方式、缓冲
fn quality_menu(ui: &mut egui::Ui, v: &mut Viewer, st: &Stats) {
    let info = v.info.clone();
    let desc = info.desc.clone();
    ui.set_min_width(300.0);
    ui.label(RichText::new(tr!("画面线路：{route_txt}", "route_txt" => st.route_txt)).size(th::SMALL)).on_hover_text(st.route_tip.clone());
    if info.p2p_only {
        ui.label(RichText::new(tr("共享者设置了只走 P2P（画面不经服务器）")).size(th::SMALL).color(th::TEXT_FAINT()));
    }
    ui.separator();
    if info.simulcast {
        ui.label(RichText::new(tr("画质")).size(th::SMALL).color(th::TEXT_DIM()));
        let before = v.low;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut v.low, false, tr("原画")).on_hover_text(tr!("按共享者设置的 {desc} 观看", "desc" => desc));
            ui.selectable_value(&mut v.low, true, tr("流畅")).on_hover_text(tr("360P 低画质，省流量、网络差时更不容易卡"));
        });
        if v.low != before {
            v.out.relayer = true;
        }
        ui.separator();
    }
    ui.label(RichText::new(tr("画面线路")).size(th::SMALL).color(th::TEXT_DIM()));
    let before = v.route;
    ui.horizontal(|ui| {
        ui.selectable_value(&mut v.route, 0, tr("自动")).on_hover_text(tr("能直连就直连，否则经服务器（推荐）"));
        ui.selectable_value(&mut v.route, 1, "P2P").on_hover_text(
            tr("画面直接从共享者发给你，不受对方上行预算限制；和对方打不通时仍经服务器。\n双方都要 0.4.2 以上，服务器也要升级"),
        );
        ui.selectable_value(&mut v.route, 2, tr("服务器"))
            .on_hover_text(tr("画面经服务器转给你。直连卡顿、花屏或一直等待画面时试试\n双方都要 0.4.2 以上，服务器也要升级"));
    });
    if v.route != before {
        v.out.relayer = true;
    }
    // 播放方式：流畅优先（匀速，默认）/ 延迟优先（到了就显示）
    ui.separator();
    ui.label(RichText::new(tr("播放方式")).size(th::SMALL).color(th::TEXT_DIM()));
    let mut smooth = v.view.smooth.load(Ordering::Relaxed);
    let was = smooth;
    ui.horizontal(|ui| {
        ui.selectable_value(&mut smooth, true, tr("流畅优先"))
            .on_hover_text(tr("画面按共享者截屏时的节奏匀速显示，看着更顺；网络稳时只多一两帧的延迟"));
        ui.selectable_value(&mut smooth, false, tr("延迟优先")).on_hover_text(tr("画面一到就显示，延迟最低；网络抖时会一顿一顿的"));
    });
    if smooth != was {
        v.view.smooth.store(smooth, Ordering::Relaxed);
        v.out.smooth = Some(smooth);
    }
    // 观看缓冲（第 78 项）：先攒一点再放，网络停一下画面不停；共享声音跟着一起晚，音画对齐
    ui.separator();
    ui.label(RichText::new(tr("缓冲（防卡顿）")).size(th::SMALL).color(th::TEXT_DIM()));
    let mut mode = video::BUFFER_MODE.load(Ordering::Relaxed);
    let mut max_ms = video::BUFFER_MAX_MS.load(Ordering::Relaxed);
    let (m0, x0) = (mode, max_ms);
    ui.horizontal(|ui| {
        ui.selectable_value(&mut mode, 0, tr("关")).on_hover_text(tr("不加缓冲，延迟最低（默认）"));
        ui.selectable_value(&mut mode, 1, tr("自动"))
            .on_hover_text(tr("按你这边的网络自己调：卡过就加一点，稳了慢慢减；不超过下面设的上限"));
        ui.selectable_value(&mut mode, 2, tr("固定")).on_hover_text(tr("一直缓冲下面设的这么多"));
    });
    let label = if mode == 2 { tr("缓冲") } else { tr("最多缓冲") };
    if mode != 0 {
        ui.label(RichText::new(label).size(th::SMALL).color(th::TEXT_DIM()));
        th::slider(ui, &mut max_ms, video::BUFFER_RANGE_MS.0..=video::BUFFER_RANGE_MS.1, 10.0, " ms", 180.0);
        let now_ms = v.view.buffer_ms.load(Ordering::Relaxed);
        ui.label(
            RichText::new(tr!("现在缓冲 {now_ms} ms：网络停顿不超过这么久，画面照常走；画面会晚这么多，共享声音跟着一起晚（音画同步）", "now_ms" => now_ms))
                .size(th::SMALL)
                .color(th::TEXT_FAINT()),
        );
        ui.label(RichText::new(tr("开了缓冲时不用上面的「播放方式」")).size(th::SMALL).color(th::TEXT_FAINT()));
    }
    if (mode, max_ms) != (m0, x0) {
        video::BUFFER_MODE.store(mode, Ordering::Relaxed);
        video::BUFFER_MAX_MS.store(max_ms, Ordering::Relaxed);
        v.out.buffer = Some((mode, max_ms));
    }
}

/// 喇叭里的内容：共享声音的音量（只影响自己听到的）
fn audio_menu(ui: &mut egui::Ui, id: u32, v: &Viewer, mixer: &Arc<std::sync::Mutex<crate::audio::Mixer>>) {
    let sid = crate::audio::stream_mixer_id(voc_proto::udp::SHARE_AUDIO, id);
    ui.set_min_width(260.0);
    let mut m = mixer.lock().unwrap();

    // 共享声音的播放情况（第 54-d 项）：分清杂音是网络丢包、播放缓冲见底，还是共享者那边录音丢数据
    let a = m.stream_stats(sid).unwrap_or_default();
    let glitch = v.view.sharer_info.lock().unwrap().map(|(i, _)| i.audio_glitches).unwrap_or(0);
    let audio_tip = tr!("只调你听到的共享声音大小（游戏、视频的声音），不影响他说话的音量；右键他的名字也能调\n\n\
    共享声音：缓冲 {0} ms（目标 {1}）· 丢包补音 {2} 帧 · 播空 {3} 次 · 积压丢弃 {4} 次 · 播放速度 {5}%\n\
    音量太大、峰值被压低：{6} 次\n\
    共享者那边录音没跟上：最近一秒 {glitch} 次\n\
    有「咔哒」声时：补音、播空多 = 网络问题；录音没跟上 = 共享者电脑太忙", "0" => a.buffered_ms, "1" => a.target_ms, "2" => a.concealed, "3" => a.underruns, "4" => a.drops, "5" => format!("{:+.1}", a.rate_permille as f32 / 10.0), "6" => a.limited, "glitch" => glitch);
    ui.label(RichText::new(tr("共享声音（游戏、视频的声音）")).size(th::SMALL).color(th::TEXT_DIM()));
    let mut g = m.volume(sid);
    if th::volume(ui, &mut g, 180.0, true, false).on_hover_text(audio_tip).changed() {
        m.set_volume(sid, g);
    }
    // 第 57 项：真的在压峰值时提示（不压就不显示）
    if a.limited_recently && g > 1.0 {
        ui.label(RichText::new(tr("音量过大：响的地方正在被压低，调到 100% 左右更自然")).size(th::SMALL).color(th::YELLOW()));
    }
    let muted = g < 0.005;
    if ui.button(if muted { tr("恢复共享声音") } else { tr("共享声音静音") }).clicked() {
        m.set_volume(sid, if muted { 1.0 } else { 0.0 });
    }
}

// ---------------------------------------------------------------- 画面上的按钮

/// 按钮画在哪里：房间中间、独立窗口、全屏
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Place {
    Stage,
    Window,
    Full,
}

/// 深底上的一个图标按钮；on = 正开着（反白）
fn tool(ui: &mut egui::Ui, icon: Icon, tip: &str, on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(36.0, 34.0), Sense::click());
    let p = ui.painter();
    if on {
        p.rect_filled(r, th::r_ctl(), Color32::WHITE);
    } else if resp.hovered() {
        p.rect_filled(r, th::r_ctl(), Color32::from_white_alpha(46));
    }
    let fg = if on { Color32::from_rgb(12, 14, 17) } else { Color32::WHITE };
    crate::icons::paint_with(p, Rect::from_center_size(r.center(), Vec2::splat(19.0)), icon, Tint::Fixed(fg), Slot::Inline);
    if resp.has_focus() {
        p.rect_stroke(r, th::r_ctl(), Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Inside);
    }
    resp.on_hover_text(tip)
}

/// 画面按钮弹出的菜单（往上弹；点外面才收起，方便连着改几项）
fn tool_menu(resp: &egui::Response, stay: bool, add: impl FnOnce(&mut egui::Ui)) {
    egui::Popup::menu(resp)
        .align(egui::RectAlign::TOP_END)
        .gap(8.0)
        .close_behavior(if stay { egui::PopupCloseBehavior::CloseOnClickOutside } else { egui::PopupCloseBehavior::CloseOnClick })
        .show(add);
}

fn chrome_text(ui: &mut egui::Ui, text: impl Into<String>, color: Color32) -> egui::Response {
    ui.label(RichText::new(text).size(th::SMALL).color(color))
}

/// 远程控制（第 98-62 项）：请求、等对方同意、正在控制、结束
fn rc_tool(ui: &mut egui::Ui, v: &mut Viewer) {
    use voc_proto::e2e::Rc;
    if v.rc.state == 3 && v.rc.at.is_some_and(|t| t.elapsed() > Duration::from_secs(4)) {
        v.rc = remote::RcView::default();
    }
    match v.rc.state {
        1 => {
            chrome_text(ui, tr("等对方同意…"), Color32::WHITE);
            if tool(ui, Icon::Close, tr("取消"), false).clicked() {
                v.out.rc.push(Rc::Stop);
                v.rc = remote::RcView::default();
            }
        }
        2 => {
            chrome_text(ui, if v.rc.keyboard { tr("正在控制（鼠标和键盘）") } else { tr("正在控制（鼠标）") }, Color32::WHITE)
                .on_hover_text(tr("在画面上点、拖、滚动就是在对方电脑上操作；要打字先点一下画面。对方一动鼠标就会暂停，对方随时能收回。"));
            let b = egui::Button::new(RichText::new(tr("结束控制")).b().color(Color32::WHITE)).fill(th::BAD_FILL()).corner_radius(th::r_ctl()).min_size(vec2(0.0, 30.0));
            if ui.add(b).clicked() {
                v.out.rc.push(Rc::Stop);
                v.rc = remote::RcView::default();
            }
        }
        3 => {
            chrome_text(ui, tr("对方拒绝了（或没开远程控制）"), CHROME_DIM);
        }
        _ => {
            let r = tool(ui, Icon::Remote, tr("远程控制"), false);
            tool_menu(&r, false, |ui| {
                ui.set_min_width(220.0);
                ui.label(RichText::new(tr("请求控制对方的电脑（对方同意才行）")).size(th::SMALL).color(th::TEXT_DIM()));
                for (kb, label) in [(false, tr("请求控制鼠标")), (true, tr("请求控制鼠标和键盘"))] {
                    if ui.button(label).clicked() {
                        v.out.rc.push(Rc::Request { keyboard: kb });
                        v.rc = remote::RcView::asked(kb);
                        ui.close();
                    }
                }
            });
        }
    }
}

/// 画标注（第 98-61 项）：画笔、箭头、激光笔
fn annot_tool(ui: &mut egui::Ui, v: &mut Viewer, owner: u32) {
    let on = v.annot_tool.is_some();
    let r = tool(ui, Icon::Pen, tr("画标注：画笔、箭头、激光笔"), on);
    tool_menu(&r, false, |ui| {
        ui.set_min_width(200.0);
        ui.label(RichText::new(tr("在画面上画标注（大家都看得到）")).size(th::SMALL).color(th::TEXT_DIM()));
        if ui.selectable_label(!on, tr("不画")).clicked() {
            v.annot_tool = None;
            ui.close();
        }
        for (i, n) in sharex::TOOL_NAMES.iter().enumerate() {
            if ui.selectable_label(v.annot_tool == Some(i as u8), tr(n)).clicked() {
                v.annot_tool = Some(i as u8);
                ui.close();
            }
        }
        ui.separator();
        if ui.button(tr("清除我画的")).clicked() {
            let a = voc_proto::e2e::Annot { share: owner, clear: true, ..Default::default() };
            v.annot.apply(sharex::ANNOT_ME, &a, owner);
            v.out.annots.push(a);
            ui.close();
        }
    });
}

/// 画面上的一排按钮：共享声音、标注、远程控制、画质和线路、独立窗口、全屏
fn tools(ui: &mut egui::Ui, id: u32, v: &mut Viewer, mixer: &Arc<std::sync::Mutex<crate::audio::Mixer>>, st: &Stats, place: Place) {
    ui.spacing_mut().item_spacing.x = 2.0;
    let sid = crate::audio::stream_mixer_id(voc_proto::udp::SHARE_AUDIO, id);
    if v.info.share_audio {
        let vol = mixer.lock().unwrap().volume(sid);
        if place == Place::Full {
            // 全屏时滑块直接摆出来
            ui.add_space(6.0);
            crate::icons::show(ui, if vol < 0.005 { Icon::VolumeOff } else { Icon::Speaker }, 18.0, Color32::WHITE);
            let mut g = vol;
            let changed = th::volume(ui, &mut g, 100.0, true, true).on_hover_text(tr("共享声音音量")).changed();
            if changed {
                mixer.lock().unwrap().set_volume(sid, g);
            }
        } else {
            let r = tool(ui, if vol < 0.005 { Icon::VolumeOff } else { Icon::Speaker }, tr("共享声音音量"), false);
            tool_menu(&r, true, |ui| audio_menu(ui, id, v, mixer));
        }
    } else if place != Place::Full {
        ui.scope(|ui| {
            ui.set_opacity(0.45);
            tool(ui, Icon::VolumeOff, tr("对方没有勾选「同时共享电脑声音」"), false);
        });
    }
    if v.info.annot && v.rc.state != 2 {
        annot_tool(ui, v, id);
    }
    if v.info.rc || v.rc.state != 0 {
        rc_tool(ui, v);
    }
    let r = tool(ui, Icon::Settings, tr("画质、线路、播放方式、缓冲"), false);
    tool_menu(&r, true, |ui| quality_menu(ui, v, st));
    if place != Place::Full {
        let popped = place == Place::Window;
        if popped {
            let r = tool(ui, Icon::Pin, tr("置顶：这个窗口总在最前面（打游戏时也看得到）"), v.on_top);
            if r.clicked() {
                v.on_top = !v.on_top;
                let level = if v.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
            }
        }
        let tip = if popped { tr("收回到 VOC 主窗口里") } else { tr("弹出成独立窗口：可以拖到另一个显示器、置顶，主窗口照常聊天") };
        if tool(ui, if popped { Icon::Back } else { Icon::PopOut }, tip, false).clicked() {
            v.out.toggle_pop = true;
        }
        if tool(ui, Icon::Fullscreen, tr("全屏观看（双击画面也可以；Esc 退出）"), false).clicked() {
            v.out.go_full = true;
        }
    }
}

// ---------------------------------------------------------------- 画面

/// 把画面画进 area（保持比例、居中），连同对方的鼠标、标注、远程控制。返回是不是双击了画面
fn picture(ui: &mut egui::Ui, area: Rect, id: u32, v: &mut Viewer) -> bool {
    let resp = ui.interact(area, ui.scope_id().with(("picture", id)), Sense::click());
    if v.gpu.is_none() && v.tex.is_none() {
        let text = if v.info.paused {
            tr!("和 {name} 的加密通信已暂停（加密身份变了），核对安全码并信任后才能看到画面", "name" => v.info.name)
        } else {
            tr("正在等待画面…").to_string()
        };
        let g = ui.painter().layout(text, th::regular(th::BODY), CHROME_DIM, (area.width() - 60.0).max(80.0));
        ui.painter().galley(area.center() - g.size() / 2.0, g, CHROME_DIM);
        return false;
    }
    let (w, h) = (v.size.0.max(1) as f32, v.size.1.max(1) as f32);
    let scale = (area.width() / w).min(area.height() / h).max(0.02);
    let img = Rect::from_center_size(area.center(), vec2(w * scale, h * scale));
    match (&v.gpu, &v.tex) {
        (Some(g), _) => crate::nv12view::paint(ui.painter(), img, id, g.clone()),
        (None, Some(t)) => {
            ui.painter().image(t.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        _ => {}
    }
    draw_remote_cursor(ui.painter(), img, &v.view);
    if v.info.annot || !v.annot.strokes.is_empty() {
        sharex::annot_layer(ui, img, v, id);
    }
    remote::rc_layer(ui, img, v, id);
    resp.double_clicked() && v.annot_tool.is_none() && v.rc.state != 2
}

/// 鼠标在画面上动过没多久、菜单开着、或正在请求 / 控制：按钮显示出来。截图时一直显示
fn chrome_shown(ui: &egui::Ui, area: Rect, v: &mut Viewer) -> bool {
    static SHOT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *SHOT.get_or_init(|| std::env::var_os("VOC_SHOT").is_some()) {
        return true;
    }
    let (moved, inside) = ui.input(|i| (i.pointer.delta() != Vec2::ZERO || i.pointer.any_pressed(), i.pointer.hover_pos().is_some_and(|p| area.contains(p))));
    if moved && inside {
        v.hover_at = std::time::Instant::now();
    }
    let left = HIDE_AFTER.saturating_sub(v.hover_at.elapsed());
    if !left.is_zero() {
        ui.ctx().request_repaint_after(left);
    }
    !left.is_zero() || egui::Popup::is_any_open(ui.ctx()) || v.rc.state != 0
}

/// 画面 + 左上角的标题、右下角的按钮（房间中间和独立窗口共用）。点了什么写进 v.out，ui_viewers 处理
pub(crate) fn view(ui: &mut egui::Ui, area: Rect, id: u32, v: &mut Viewer, voice: &Arc<crate::voice::VoiceState>, mixer: &Arc<std::sync::Mutex<crate::audio::Mixer>>, place: Place) {
    // 弹出的窗口单独刷新：这里也跟一下共享声音的额外缓冲（第 78 项）
    sync_share_audio(mixer, id, &v.view);
    ui.painter().rect_filled(area, if place == Place::Stage { th::r_card() } else { CornerRadius::ZERO }, Color32::BLACK);
    let st = stats(id, v, voice);
    if picture(ui, area, id, v) {
        v.out.go_full = true;
    }
    let show = chrome_shown(ui, area, v);
    let mut y = area.top() + 12.0;
    if show {
        // ---- 左上角：谁的画面、清晰度
        let cam = video::is_camera(&v.info.desc);
        let title = match (v.info.name.is_empty(), cam) {
            (true, _) => tr("屏幕共享").to_string(),
            (false, true) => tr!("{0} 的摄像头", "0" => v.info.name),
            (false, false) => tr!("{0} 的屏幕", "0" => v.info.name),
        };
        let room = area.width() - 24.0 - 48.0;
        let p = ui.painter();
        let tg = th::truncated(p, &title, th::bold(th::SMALL), Color32::WHITE, room * 0.6);
        let col = if st.warn { Color32::from_rgb(0xFF, 0xC9, 0x5C) } else { CHROME_DIM };
        let sg = th::truncated(p, &st.short, th::num(th::SMALL), col, room - tg.size().x - 10.0);
        let show_short = sg.size().x > 40.0;
        let w = 12.0 + 18.0 + 8.0 + tg.size().x + if show_short { 10.0 + sg.size().x } else { 0.0 } + 12.0;
        let r = Rect::from_min_size(pos2(area.left() + 12.0, y), vec2(w, 32.0));
        p.rect_filled(r, th::r_ctl(), CHROME);
        crate::icons::paint_with(p, Rect::from_center_size(pos2(r.left() + 21.0, r.center().y), Vec2::splat(17.0)), if cam { Icon::Camera } else { Icon::Screen }, Tint::Fixed(Color32::WHITE), Slot::Inline);
        let x = r.left() + 38.0;
        let tw = tg.size().x;
        p.galley(pos2(x, r.center().y - tg.size().y / 2.0), tg, Color32::WHITE);
        if show_short {
            p.galley(pos2(x + tw + 10.0, r.center().y - sg.size().y / 2.0), sg, col);
        }
        ui.interact(r, ui.scope_id().with(("cap", id)), Sense::hover()).on_hover_text(&st.tip);
        y += 40.0;
    }
    // ---- 看不了的原因一直显示
    for t in notes(id, v, voice) {
        let p = ui.painter();
        let g = p.layout(t, th::regular(th::SMALL), Color32::WHITE, (area.width() - 80.0).clamp(80.0, 520.0));
        let r = Rect::from_min_size(pos2(area.left() + 12.0, y), g.size() + vec2(50.0, 16.0));
        p.rect_filled(r, th::r_ctl(), CHROME);
        crate::icons::paint_with(p, Rect::from_center_size(pos2(r.left() + 21.0, r.top() + 17.0), Vec2::splat(17.0)), Icon::Warn, Tint::Fixed(Color32::from_rgb(0xFF, 0xC9, 0x5C)), Slot::Inline);
        p.galley(r.min + vec2(38.0, 8.0), g, Color32::WHITE);
        y = r.bottom() + 8.0;
    }
    if show {
        toolbar(ui, area.right_bottom() - vec2(12.0, 12.0), Align2::RIGHT_BOTTOM, ("tools", id), |ui| tools(ui, id, v, mixer, &st, place));
    }
}

/// 画面上浮着的一条：先量宽度（上一帧的），再按 align 贴着 at 摆
fn toolbar(ui: &mut egui::Ui, at: egui::Pos2, align: Align2, id: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut egui::Ui)) {
    let key = ui.scope_id().with(id);
    let w: f32 = ui.ctx().data(|d| d.get_temp(key)).unwrap_or(236.0);
    let r = align.anchor_size(at, vec2(w + 8.0, 42.0));
    ui.painter().rect_filled(r, CornerRadius::same(th::shape().r_ctl.saturating_add(3).min(21)), CHROME);
    let mut c = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(r.min + vec2(4.0, 4.0), vec2(4000.0, 34.0))).id_salt(key).layout(Layout::left_to_right(Align::Center)));
    add(&mut c);
    let used = c.min_rect().width();
    if (used - w).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(key, used));
        ui.ctx().request_repaint();
    }
}

impl App {
    /// 独立窗口、全屏；还有三处画面上点了什么（v.out）都在这里处理
    pub(crate) fn ui_viewers(&mut self, ctx: &egui::Context) {
        let mut s = match std::mem::replace(&mut self.screen, Screen::Login { error: None }) {
            Screen::Main(s) => s,
            other => {
                self.screen = other;
                return;
            }
        };
        let mut close = Vec::new();
        // 观看中改了画质或线路：重新告诉服务器
        let mut relayer: Vec<(u32, bool, u8)> = Vec::new();
        // 改了播放方式：记住，下次看别人也用这个
        let mut smooth_change: Option<bool> = None;
        let mut buffer_change: Option<(u8, u32)> = None;
        // 共享声音跟着画面的缓冲（第 78 项）：不看了的人清掉额外缓冲
        {
            let alive: std::collections::HashSet<u32> = self.views.keys().copied().collect();
            for id in self.share_av_ids.difference(&alive) {
                self.mixer.lock().unwrap().set_extra_delay(crate::audio::stream_mixer_id(voc_proto::udp::SHARE_AUDIO, *id), 0.0);
            }
            for (id, va) in self.views.iter() {
                let v = va.lock().unwrap();
                sync_share_audio(&self.mixer, *id, &v.view);
            }
            self.share_av_ids = alive;
        }
        let voice = self.voice.clone();
        let mixer = self.mixer.clone();
        let mut go_full: Option<u32> = None;
        let mut exit_full = false;
        let mut toggled = false;
        let mut annots_out: Vec<voc_proto::e2e::Annot> = Vec::new();
        let mut rc_out: Vec<(u32, voc_proto::e2e::Rc)> = Vec::new();
        if ctx.input(|i| i.pointer.delta() != Vec2::ZERO) {
            self.fs_mouse_at = std::time::Instant::now();
        }
        let views: Vec<(u32, ViewerRef)> = self.views.iter().map(|(id, v)| (*id, v.clone())).collect();
        for (id, va) in &views {
            let mut v = va.lock().unwrap();
            {
                let user = s.users.iter().find(|u| u.id == *id);
                v.info = crate::app::ViewInfo {
                    name: user.map(|u| u.name.clone()).unwrap_or_default(),
                    desc: video::localize_desc(&user.and_then(|u| u.sharing.clone()).unwrap_or_default()),
                    simulcast: user.is_some_and(|u| u.simulcast),
                    share_audio: user.is_some_and(|u| u.share_audio),
                    p2p_only: user.is_some_and(|u| u.share_p2p_only),
                    annot: self.demo.active || s.e2e.as_ref().is_some_and(|e| {
                        let e = e.lock().unwrap();
                        e.member_has(*id, voc_proto::e2e::FEATURE_ANNOT) && e.profiles.get(id).is_some_and(|p| p.share_annot)
                    }),
                    my_color: self.cfg.name_color.unwrap_or((s.user_id % 12) as u8),
                    rc: self.demo.active || s.e2e.as_ref().is_some_and(|e| {
                        let e = e.lock().unwrap();
                        e.member_has(*id, voc_proto::e2e::FEATURE_RC) && e.profiles.get(id).is_some_and(|p| p.share_rc)
                    }),
                    paused: s.e2e.as_ref().is_some_and(|e| e.lock().unwrap().members.get(id).is_some_and(|m| m.trust == Trust::Changed)),
                };
            }
            if self.fullscreen == Some(*id) {
                *v.view.repaint_target.lock().unwrap() = None;
                refresh_viewer(ctx, *id, &mut v);
                let (exit, t) = self.full_view(ctx, *id, &mut v, &mut s);
                exit_full |= exit || ctx.input(|i| i.key_pressed(egui::Key::Escape));
                toggled |= t;
            } else if v.popped {
                // 独立窗口（第 53-4 项），自己刷新（第 56-b 项）：新帧到了解码线程直接唤醒这个窗口，不跟着主窗口一起排队画
                let vid = egui::ViewportId::from_hash_of(("viewer-window", *id));
                {
                    let mut rt = v.view.repaint_target.lock().unwrap();
                    if rt.is_none() {
                        let c = ctx.clone();
                        *rt = Some(std::sync::Arc::new(move || c.request_repaint_of(vid)));
                    }
                }
                let title = tr!("{name} 的屏幕 - VOC", "name" => v.info.name);
                drop(v);
                let (va2, voice2, mixer2, id2) = (va.clone(), voice.clone(), mixer.clone(), *id);
                ctx.show_viewport_deferred(
                    vid,
                    egui::ViewportBuilder::default().with_title(title).with_inner_size([1100.0, 640.0]).with_min_inner_size([480.0, 300.0]),
                    move |vctx, _class| {
                        let mut v = va2.lock().unwrap();
                        refresh_viewer(vctx, id2, &mut v);
                        egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::BLACK)).show(vctx, |ui| {
                            let area = ui.max_rect();
                            view(ui, area, id2, &mut v, &voice2, &mixer2, Place::Window);
                        });
                        if vctx.input(|i| i.viewport().close_requested()) {
                            v.out.close = true;
                        }
                        // 点了什么：让主窗口尽快处理
                        if v.out.any() {
                            vctx.request_repaint_of(egui::ViewportId::ROOT);
                        }
                    },
                );
                v = va.lock().unwrap();
            }
            // 其余的画在房间中间（room.rs）；正开着设置、或窄窗口里在看聊天时先不画
            let out = std::mem::take(&mut v.out);
            annots_out.extend(out.annots.iter().cloned());
            rc_out.extend(out.rc.iter().map(|rc| (*id, rc.clone())));
            if out.relayer {
                relayer.push((*id, v.low, v.route));
            }
            smooth_change = out.smooth.or(smooth_change);
            buffer_change = out.buffer.or(buffer_change);
            if out.go_full {
                go_full = Some(*id);
            }
            if out.toggle_pop {
                v.popped = !v.popped;
                self.stage = (!v.popped).then_some(*id);
            }
            if out.close {
                close.push(*id);
            }
        }
        if let Some(sm) = smooth_change {
            self.cfg.smooth_playback = sm;
            video::SMOOTH_PLAYBACK.store(sm, Ordering::Relaxed);
        }
        if let Some((m, ms)) = buffer_change {
            self.cfg.view_buffer_mode = m;
            self.cfg.view_buffer_max_ms = ms;
        }
        for (id, low, route) in relayer {
            s.send(ClientMsg::Watch { target: id, on: true, low, route, cursor: true });
        }
        // 远程控制（第 98-62 项）：只发给那个共享者。输入同时直连发一份（第 104 项，对方认识时）：快；经服务器那份保证不丢
        if let Some(e2e) = &s.e2e {
            let mut e = e2e.lock().unwrap();
            let link = self.voice.current_link();
            for (to, rc) in &rc_out {
                let json = serde_json::to_vec(rc).unwrap_or_default();
                if matches!(rc, voc_proto::e2e::Rc::Input { .. }) && e.member_has(*to, voc_proto::e2e::FEATURE_RC_P2P) {
                    if let Some(l) = &link {
                        l.send_rc_direct(*to, &json);
                    }
                }
                e.send_blob(&[*to], voc_proto::e2e::BLOB_RC, voc_proto::e2e::FEATURE_RC, &json);
            }
        }
        // 画好的标注（第 98-61 项）：发给共享者和同频道其他人（他们在看就画出来）
        if !annots_out.is_empty() {
            let my_ch = s.me().and_then(|u| u.channel_id);
            let to: Vec<u32> = s.users.iter().filter(|u| u.id != s.user_id && my_ch.is_some() && u.channel_id == my_ch).map(|u| u.id).collect();
            if let Some(e2e) = &s.e2e {
                let mut e = e2e.lock().unwrap();
                for a in &annots_out {
                    e.send_blob(&to, voc_proto::e2e::BLOB_ANNOT, voc_proto::e2e::FEATURE_ANNOT, &serde_json::to_vec(a).unwrap_or_default());
                }
            }
        }
        for id in close {
            // 正在控制 / 请求中就关了画面：告诉共享者结束（第 98-62 项）
            if self.views.get(&id).is_some_and(|v| matches!(v.lock().unwrap().rc.state, 1 | 2)) {
                if let Some(e2e) = &s.e2e {
                    e2e.lock().unwrap().send_blob(&[id], voc_proto::e2e::BLOB_RC, voc_proto::e2e::FEATURE_RC, &serde_json::to_vec(&voc_proto::e2e::Rc::Stop).unwrap_or_default());
                }
            }
            self.views.remove(&id);
            self.voice.video.watch(id, false);
            s.send(ClientMsg::Watch { target: id, on: false, low: false, route: 0, cursor: false });
        }
        crate::nv12view::keep_only(&ctx.layer_painter(egui::LayerId::background()), |id| self.views.contains_key(&id));
        if let Some(id) = go_full {
            self.fullscreen = Some(id);
            self.fs_mouse_at = std::time::Instant::now();
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
        }
        // 对方停止共享（观看窗口没了）也要退出全屏
        if exit_full || self.fullscreen.is_some_and(|id| !self.views.contains_key(&id)) {
            if self.fullscreen.take().is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
        }
        self.screen = Screen::Main(s);
        if toggled {
            self.sync_voice_state();
        }
    }

    /// 全屏（第 110-C-11 条）：整个窗口只有画面。右上角是谁在说话，左上角是刚来的消息，下面一条按钮；
    /// 鼠标 2.5 秒不动，下面那条藏起来。返回（退出全屏，闭麦变了）
    fn full_view(&mut self, ctx: &egui::Context, id: u32, v: &mut Viewer, s: &mut Session) -> (bool, bool) {
        let screen = ctx.content_rect();
        let shot = std::env::var_os("VOC_SHOT").is_some();
        let show_bar = shot || self.fs_mouse_at.elapsed() < HIDE_AFTER || egui::Popup::is_any_open(ctx) || v.rc.state == 1;
        let faces = self.faces_now(s, ctx);
        let my_ch = s.me().and_then(|u| u.channel_id);
        let who: Vec<(u32, String)> = s
            .users
            .iter()
            .filter(|u| u.id != s.user_id && u.channel_id == my_ch && (self.demo.speaking.contains(&u.id) || self.voice.is_speaking(u.id)))
            .map(|u| (u.id, u.name.clone()))
            .collect();
        let msg = s.last_msg.clone().filter(|m| m.at.elapsed() < Duration::from_secs(6) || self.demo.active);
        let voice = self.voice.clone();
        let mixer = self.mixer.clone();
        let (mut exit, mut toggled) = (false, false);
        let muted = self.settings.muted.load(Ordering::Relaxed);
        let settings = self.settings.clone();
        let mk = self.cfg.mute_key.label();
        egui::Area::new(egui::Id::unique(("fullscreen", id))).fixed_pos(screen.min).order(egui::Order::Middle).show(ctx, |ui| {
            ui.painter().rect_filled(screen, 0.0, Color32::BLACK);
            ui.allocate_exact_size(screen.size(), Sense::hover());
            exit |= picture(ui, screen, id, v);
            let st = stats(id, v, &voice);
            // 右上角：谁在说话
            let mut y = screen.top() + 18.0;
            for (uid, name) in who.iter().take(4) {
                let p = ui.painter();
                let g = th::truncated(p, name, th::bold(th::BODY), Color32::WHITE, 180.0);
                let w = 8.0 + 30.0 + 9.0 + g.size().x + 14.0;
                let r = Rect::from_min_size(pos2(screen.right() - 18.0 - w, y), vec2(w, 44.0));
                p.rect_filled(r, CornerRadius::same(14), CHROME);
                let a = Rect::from_center_size(pos2(r.left() + 23.0, r.center().y), Vec2::splat(28.0));
                th::paint_avatar(p, a, name, &faces.face(*uid), false);
                th::paint_ring(p, a, 2.0, 2.0, th::theme().dark.speak);
                p.galley(pos2(a.right() + 10.0, r.center().y - g.size().y / 2.0), g, Color32::WHITE);
                y += 52.0;
            }
            if !who.is_empty() {
                ui.ctx().request_repaint_after(Duration::from_millis(300));
            }
            // 左上角：刚来的一条消息，6 秒后自己消失
            if let Some(m) = &msg {
                let p = ui.painter();
                let ng = th::truncated(p, &m.who, th::bold(th::BODY), Color32::WHITE, 140.0);
                let tg = th::truncated(p, &m.text, th::regular(th::BODY), Color32::WHITE, (screen.width() * 0.4).min(420.0));
                let w = 9.0 + 30.0 + 10.0 + ng.size().x + 10.0 + tg.size().x + 16.0;
                let r = Rect::from_min_size(pos2(screen.left() + 18.0, screen.top() + 18.0), vec2(w, 46.0));
                p.rect_filled(r, CornerRadius::same(14), CHROME);
                let a = Rect::from_center_size(pos2(r.left() + 24.0, r.center().y), Vec2::splat(30.0));
                th::paint_avatar(p, a, &m.who, &faces.face_of(&m.who), false);
                let x = a.right() + 10.0;
                let nw = ng.size().x;
                p.galley(pos2(x, r.center().y - ng.size().y / 2.0), ng, Color32::WHITE);
                p.galley(pos2(x + nw + 10.0, r.center().y - tg.size().y / 2.0), tg, Color32::WHITE);
                ui.ctx().request_repaint_after(Duration::from_millis(1000));
            }
            if show_bar {
                toolbar(ui, pos2(screen.center().x, screen.bottom() - 18.0), Align2::CENTER_BOTTOM, "full_bar", |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let r = tool(ui, if muted { Icon::MicOff } else { Icon::Mic }, &if muted { tr!("打开麦克风（{mk}）", "mk" => mk) } else { tr!("闭麦（{mk}）", "mk" => mk) }, muted);
                    if r.clicked() {
                        settings.muted.store(!muted, Ordering::Relaxed);
                        toggled = true;
                    }
                    let sep = |ui: &mut egui::Ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(13.0, 24.0), Sense::hover());
                        ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1.0, Color32::from_white_alpha(60)));
                    };
                    sep(ui);
                    let title = if video::is_camera(&v.info.desc) { tr!("{0} 的摄像头", "0" => v.info.name) } else { tr!("{0} 的屏幕", "0" => v.info.name) };
                    ui.label(RichText::new(title).b().color(Color32::WHITE)).on_hover_text(&st.tip);
                    if screen.width() > 900.0 {
                        ui.add_space(4.0);
                        chrome_text(ui, st.short.clone(), if st.warn { Color32::from_rgb(0xFF, 0xC9, 0x5C) } else { CHROME_DIM }).on_hover_text(&st.tip);
                    }
                    sep(ui);
                    tools(ui, id, v, &mixer, &st, Place::Full);
                    let b = egui::Button::new((crate::icons::image_white(ui.ctx(), Icon::Close, 16.0), RichText::new(tr("退出")).b().color(Color32::WHITE))).fill(Color32::TRANSPARENT).stroke(Stroke::NONE).min_size(vec2(0.0, 34.0));
                    if ui.add(b).on_hover_text(tr("退出全屏（Esc）")).clicked() {
                        exit = true;
                    }
                });
                ui.ctx().request_repaint_after(HIDE_AFTER);
            } else {
                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            }
        });
        (exit, toggled)
    }
}

/// 在观看画面上画共享者单独发来的鼠标（0.6 秒没收到就不画：共享者那边把鼠标画进画面了）
fn draw_remote_cursor(p: &egui::Painter, img: egui::Rect, view: &crate::video::View) {
    use voc_proto::udp::*;
    let Some((x, y, shape, visible, at)) = *view.cursor.lock().unwrap() else { return };
    if !visible || at.elapsed() > std::time::Duration::from_millis(600) {
        return;
    }
    let pos = img.min + Vec2::new(x * img.width(), y * img.height());
    let k = (img.height() / 1080.0).clamp(0.6, 1.6); // 按画面大小缩放
    let black = Stroke::new(1.2 * k, Color32::BLACK);
    let white = Stroke::new(2.4 * k, Color32::WHITE);
    let line = |a: egui::Pos2, b: egui::Pos2| {
        p.line_segment([a, b], white);
        p.line_segment([a, b], black);
    };
    match shape {
        CURSOR_IBEAM => {
            let h = 9.0 * k;
            line(pos + Vec2::new(0.0, -h), pos + Vec2::new(0.0, h));
            line(pos + Vec2::new(-3.0 * k, -h), pos + Vec2::new(3.0 * k, -h));
            line(pos + Vec2::new(-3.0 * k, h), pos + Vec2::new(3.0 * k, h));
        }
        CURSOR_CROSS | CURSOR_SIZE_ALL => {
            let h = 8.0 * k;
            line(pos + Vec2::new(-h, 0.0), pos + Vec2::new(h, 0.0));
            line(pos + Vec2::new(0.0, -h), pos + Vec2::new(0.0, h));
        }
        CURSOR_SIZE_WE => line(pos + Vec2::new(-9.0 * k, 0.0), pos + Vec2::new(9.0 * k, 0.0)),
        CURSOR_SIZE_NS => line(pos + Vec2::new(0.0, -9.0 * k), pos + Vec2::new(0.0, 9.0 * k)),
        CURSOR_WAIT => {
            p.circle_stroke(pos, 7.0 * k, white);
            p.circle_stroke(pos, 7.0 * k, black);
        }
        _ => {
            // 箭头（手型也画箭头，再加个小圆点）
            let pts = [(0.0, 0.0), (0.0, 17.0), (4.5, 13.0), (8.0, 20.0), (10.5, 19.0), (7.0, 12.0), (12.5, 12.0)];
            let poly: Vec<egui::Pos2> = pts.iter().map(|(a, b)| pos + Vec2::new(*a * k, *b * k)).collect();
            p.add(egui::Shape::convex_polygon(poly.clone(), Color32::WHITE, Stroke::NONE));
            p.add(egui::Shape::closed_line(poly, Stroke::new(1.2 * k, Color32::BLACK)));
            if shape == CURSOR_HAND {
                p.circle_filled(pos + Vec2::new(14.0 * k, 4.0 * k), 3.0 * k, Color32::from_rgb(80, 160, 255));
            }
        }
    }
}
