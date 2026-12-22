//! 每一帧怎么画：哪一页、弹出来的窗口、界面缩放、标题栏颜色。各个页面在 shell / room / talk / settings / login 等文件里，
//! 逻辑在 `app.rs`，颜色和组件在 `theme.rs`。

use super::*;
use crate::theme as th;
use eframe::egui::{Align2, Color32, CornerRadius, Margin, RichText, Vec2};
use voc_i18n::tr;

/// 界面 100% 时的窗口大小
pub(crate) const BASE_W: f32 = 1180.0;
pub(crate) const BASE_H: f32 = 760.0;
/// 自动缩放最小到多少（再小字就看不清了，第 93-1 项）
const AUTO_MIN_ZOOM: f32 = 0.85;
/// 宽、高都不到默认窗口的一半：换迷你小窗
const MINI_BELOW: f32 = 0.5;

/// 「自动」界面大小：窗口小了缩到 85% 为止；大了只跟一小半，最多 125%
fn auto_scale(size: Vec2) -> f32 {
    let raw = (size.x / BASE_W).min(size.y / BASE_H);
    if raw <= 1.0 {
        raw.max(AUTO_MIN_ZOOM)
    } else {
        (1.0 + (raw - 1.0) * 0.35).min(1.25)
    }
}

impl App {
    /// 按窗口大小缩放界面（在 Windows 显示缩放之上再乘）：默认窗口（1180 × 760）= 100%。
    /// 窗口小了最多缩到 85%，再小就靠收起左栏、聊天栏（见 shell::geo）；窗口大了只慢慢放大，多出来的地方给画面和聊天（第 110-D-26 条）。
    /// 变化不到 5% 不改（拖窗口边时字不会一直抖）。又窄又矮就换迷你小窗（字保持正常大小）。设置里选了固定大小就不跟窗口变
    fn auto_zoom(&mut self, ctx: &egui::Context) {
        let cur = ctx.zoom_factor();
        // 窗口本身有多大（按 100% 算的点数）
        let size = ctx.content_rect().size() * cur;
        if size.x < 10.0 || size.y < 10.0 {
            return;
        }
        // 第 93-5 项：又窄又矮（或者实在太小）才换迷你小窗；只是窄（竖着放在游戏旁边）用单栏排版
        let tiny = (size.x / BASE_W < MINI_BELOW && size.y / BASE_H < MINI_BELOW) || size.x < 420.0 || size.y < 300.0;
        let mini = tiny && matches!(self.screen, Screen::Main(_));
        let want = if mini {
            // 迷你小窗按它自己的大小（约 260 × 240）缩，最多 100%
            (size.x / 260.0).min(size.y / 240.0).clamp(0.6, 1.0)
        } else if self.cfg.ui_scale == 0 {
            auto_scale(size)
        } else {
            self.cfg.ui_scale.clamp(50, 200) as f32 / 100.0
        };
        if mini != self.mini {
            self.mini = mini;
            if !mini && std::mem::take(&mut self.mini_top) {
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
            }
            ctx.set_zoom_factor(want);
            return;
        }
        if ((want - cur) / cur).abs() > 0.05 || (self.cfg.ui_scale != 0 && (want - cur).abs() > 0.001) {
            ctx.set_zoom_factor(want);
        }
    }

    /// 标题栏换成和界面一样的颜色（第 110-C-20 条）。Windows 11 才能指定颜色；Windows 10 只分深浅
    fn sync_caption(&mut self, frame: &eframe::Frame) {
        let c = th::p();
        let (bg, ink) = if th::shape().float { (c.page, c.text) } else { (c.side, c.side_text) };
        if self.caption == Some((bg, ink)) || std::env::var_os("VOC_SHOT").is_some() {
            return;
        }
        self.caption = Some((bg, ink));
        if let Some(h) = crate::glass::hwnd_of(frame) {
            crate::glass::set_caption(h, bg, ink);
        }
    }

    /// 看大图（不提供保存：关闭 VOC 后图片就没了）
    fn ui_image_view(&mut self, ctx: &egui::Context) {
        let Some(tex) = self.image_view.clone() else { return };
        let [w, h] = tex.size();
        let full = ctx.content_rect();
        let k = ((full.width() - 90.0) / w.max(1) as f32).min((full.height() - 150.0) / h.max(1) as f32).clamp(0.02, 1.0);
        let size = Vec2::new(w as f32 * k, h as f32 * k);
        let (_, close) = th::dialog(ctx, "image_view", tr("图片"), size.x.max(360.0), th::Shut::Outside, |ui| {
            ui.vertical_centered(|ui| ui.add(egui::Image::new(&tex).fit_to_exact_size(size).corner_radius(th::r_ctl())));
            ui.add_space(4.0);
            th::hint(ui, &tr!("{w} × {h}，阅后即焚：关闭 VOC 后图片会被清除，无法保存", "w" => w, "h" => h));
        });
        if close {
            self.image_view = None;
        }
    }

    /// 点了聊天里的链接：先确认再用浏览器打开（第 93-9 项，防止误点钓鱼链接）
    fn ui_link_confirm(&mut self, ctx: &egui::Context) {
        let Some(url) = self.link_confirm.clone() else { return };
        let mut done = false;
        let (_, close) = th::dialog(ctx, "link_confirm", tr("打开链接？"), 420.0, th::Shut::Outside, |ui| {
            ui.label(tr("要用浏览器打开这个链接吗？看清楚地址再打开："));
            ui.add_space(4.0);
            egui::Frame::new().fill(th::RAISED()).corner_radius(th::r_ctl()).inner_margin(Margin::same(10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(&url).monospace().color(th::ACCENT_TEXT())).wrap());
            });
            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                if th::primary_button(ui, tr("用浏览器打开"), 0.0, true).clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(&url));
                    done = true;
                }
                if th::soft_button(ui, tr("复制链接"), 0.0).clicked() {
                    ctx.copy_text(url.clone());
                    done = true;
                }
                done |= th::soft_button(ui, tr("取消"), 0.0).clicked();
            });
        });
        if done || close {
            self.link_confirm = None;
        }
    }

    /// 有没有弹窗开着（毛玻璃要在它们出现前截一帧）
    fn any_dialog(&self) -> bool {
        self.show_share
            || self.show_violent
            || self.image_view.is_some()
            || self.link_confirm.is_some()
            || !self.notices.is_empty()
            || self.key_edit.is_some()
            || self.verify_id.is_some()
            || self.poll_draft.is_some()
            || self.net_graph_for.is_some()
            || self.takeover_ask.is_some()
            || self.rename_channel.is_some()
            || self.delete_channel.is_some()
            || self.rc.asking()
    }
}

/// 选麦克风 / 扬声器的下拉框。返回换没换
pub(crate) fn device_combo_w(ui: &mut egui::Ui, id: &str, sel: &mut Option<String>, list: &[String], width: f32) -> bool {
    let before = sel.clone();
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .selected_text(sel.clone().unwrap_or_else(|| tr("系统默认").into()))
        .show_ui(ui, |ui| {
            ui.selectable_value(sel, None, tr("系统默认"));
            for d in list {
                ui.selectable_value(sel, Some(d.clone()), d);
            }
        });
    *sel != before
}

impl eframe::App for App {
    /// 窗口隐藏（缩到托盘）时 eframe 不调用 ui()，只调用 logic()：网络和托盘都放这里
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        // 截图用的假鼠标、键盘（VOC_ACT）：等窗口改好大小再开始
        if self.demo.active && self.demo.frames > 12 {
            raw.events.extend(self.demo.acts.pop_front().unwrap_or_default());
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.background(ctx);
    }

    fn clear_color(&self, v: &egui::Visuals) -> [f32; 4] {
        if self.glass_window {
            [0.0; 4] // 云母窗口：透明底，透出系统背景
        } else {
            v.panel_fill.to_normalized_gamma_f32()
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        th::sync(ui.ctx(), self.cfg.theme, self.cfg.skin(), self.glass_window);
        self.sync_caption(frame);
        // 图标样式、配色、控制台、说话提示（第 99-2 项）
        crate::icons::configure(self.cfg.icon_style, self.cfg.icon_pal, self.cfg.icon_custom);
        th::set_console_icons_only(self.cfg.console_icons_only);
        th::set_compact(self.cfg.compact_ui);
        if self.glass_window {
            // 窗口移动、改大小、换深浅色后重新设一次云母（第 76 项）
            let vp = ui.ctx().input(|i| i.viewport().outer_rect);
            let key = (vp.map(|r| [r.min.x as i32, r.min.y as i32, r.max.x as i32, r.max.y as i32]), !th::is_light());
            if self.mica_key != Some(key) {
                let first = self.mica_key.is_none();
                self.mica_key = Some(key);
                let ok = crate::glass::hwnd_of(frame).is_some_and(|h| crate::glass::apply_mica(h, key.1));
                if first {
                    crate::applog::log(format!("毛玻璃：云母背景{}", if ok { "已打开" } else { "打不开" }));
                }
            }
        }
        // 闭麦 / 静音快捷键由后台线程全局检测（hotkey.rs），窗口在不在前台都一样
        self.handle_hotkeys();
        self.sync_user_volumes();
        self.auto_zoom(ui.ctx());
        if !crate::applog::FIRST_FRAME.swap(true, Ordering::Relaxed) {
            crate::applog::step("窗口已显示");
        }
        // 测试：VOC_TEST_CRASH=秒 → 开了这么久后界面线程故意崩一次（测崩溃后自动重开，第 88 项）
        if let Some(s) = std::env::var("VOC_TEST_CRASH").ok().and_then(|v| v.parse::<f64>().ok()) {
            if ui.ctx().input(|i| i.time) > s {
                panic!("测试：故意崩溃");
            }
            ui.ctx().request_repaint();
        }
        // 第 87 项保险：窗口是全屏、但没在全屏看共享时，Esc / F11 退出全屏
        if self.fullscreen.is_none()
            && ui.ctx().input(|i| i.viewport().fullscreen == Some(true) && (i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::F11)))
        {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }

        let ctx = ui.ctx().clone();
        // 毛玻璃（第 59 项）：弹框出现前先截一帧（这一帧不画弹框），模糊后垫在弹框下面
        let modal = self.any_dialog();
        let mut hide_modals = false;
        // 游戏模式（第 98-22 项）：不做毛玻璃
        if !self.cfg.glass || !modal || self.game_mode {
            self.glass_backdrop = None;
            self.glass_pending = None;
        } else if self.glass_backdrop.is_none() {
            let shot = self.glass_shot.lock().unwrap().take();
            match (shot, self.glass_pending) {
                (Some(img), _) => {
                    let tex = ctx.load_texture("glass-backdrop", img, egui::TextureOptions::LINEAR);
                    self.glass_backdrop = Some(crate::glass::Backdrop { tex });
                    self.glass_pending = None;
                }
                (None, None) => {
                    let (slot, c) = (self.glass_shot.clone(), ctx.clone());
                    ctx.request_screenshot(move |img| {
                        *slot.lock().unwrap() = Some(crate::glass::blur(&img));
                        c.request_repaint();
                    });
                    self.glass_pending = Some(std::time::Instant::now());
                    hide_modals = true;
                }
                // 等截图回来（最多 0.3 秒，等不到就不垫了，照常画弹框）
                (None, Some(t)) => hide_modals = t.elapsed() < std::time::Duration::from_millis(300),
            }
            if hide_modals {
                ctx.request_repaint();
            }
        }
        th::set_behind_dialogs(if hide_modals { 2 } else { self.glass_backdrop.is_some() as u8 });

        match &self.screen {
            Screen::Login { error } => {
                let e = error.clone();
                self.ui_login(ui, e, false);
            }
            Screen::Connecting(_) => self.ui_login(ui, None, true),
            Screen::Main(_) if self.mini => self.ui_mini(ui),
            // 断线重连时主界面留着、变淡（第 110-C-15 条）
            Screen::Main(_) | Screen::Reconnecting(_) => self.ui_main(ui),
        }
        // 离开设置页：停掉「听自己的声音」等
        if self.settings_was && !self.show_settings {
            self.settings_closed();
        }
        self.settings_was = self.show_settings;
        if let Some(b) = &self.glass_backdrop {
            // 背景层里另起一层：画在左右栏、聊天区上面，弹框（中间层）下面
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("glass-backdrop")));
            let r = ctx.content_rect();
            p.image(b.tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            let tint = th::p().page;
            p.rect_filled(r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(tint.r(), tint.g(), tint.b(), if th::is_light() { 70 } else { 90 }));
        }
        if !hide_modals {
            self.ui_share(&ctx);
        }
        self.ui_viewers(&ctx);
        self.ui_image_view(&ctx);
        self.ui_key_edit(&ctx);
        self.ui_link_confirm(&ctx);
        self.ui_notices(&ctx);
        self.ui_poll_draft(&ctx);
        self.ui_peer_graph(&ctx);
        self.ui_channel_dialogs(&ctx);
        self.ui_takeover(&ctx);
        self.ui_rc_host(&ctx);
        self.demo_screenshot(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.save_settings(Some(storage));
    }
}

impl App {
    /// 把设置写盘（eframe 每 30 秒、退出时叫一次；没保存成功时点「再试一次」也走这里）
    pub(super) fn save_settings(&mut self, storage: Option<&mut dyn eframe::Storage>) {
        if self.demo.active || self.test_mode {
            return; // 演示 / 测试模式不覆盖真实配置
        }
        if self.cfg.remember_code {
            self.cfg.code = self.code_input.trim().to_string();
        } else {
            self.cfg.code.clear();
            self.cfg.code_kept.clear();
            for s in &mut self.cfg.servers {
                s.code.clear();
                s.code_kept.clear();
            }
        }
        self.store.save(&mut self.cfg, storage);
    }

    /// 设置坏了 / 换了电脑 / 没保存成功：明着告诉用户（第 108-2 / 3 / 4 项）
    fn ui_notices(&mut self, ctx: &egui::Context) {
        if !self.notices.is_empty() {
            let (mut close, mut open) = (false, false);
            th::dialog(ctx, "cfg_notices", tr("设置有点问题"), 440.0, th::Shut::Never, |ui| {
                for n in &self.notices {
                    ui.add(egui::Label::new(n).wrap());
                    ui.add_space(6.0);
                }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    close = th::primary_button(ui, tr("知道了"), 0.0, true).clicked();
                    open = self.store.folder().is_some() && th::soft_button(ui, tr("打开设置所在的文件夹"), 0.0).clicked();
                });
            });
            if let (true, Some(d)) = (open, self.store.folder()) {
                let _ = std::process::Command::new("explorer").arg(d).spawn();
            }
            if close {
                self.notices.clear();
            }
        }
        let Some(e) = self.store.error.clone().filter(|e| self.save_error_hidden.as_ref() != Some(e)) else { return };
        let (mut again, mut hide) = (false, false);
        egui::Window::new("save_error")
            .title_bar(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 58.0]) // 不挡底部的闭麦、离开按钮
            .show(ctx, |ui| {
                ui.set_max_width((ctx.content_rect().width() - 40.0).clamp(160.0, 460.0));
                ui.add(egui::Label::new(RichText::new(tr!("设置没有保存成功，关掉 VOC 后会丢：{e}", "e" => e)).color(th::RED())).wrap());
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    again = th::primary_button(ui, tr("再试一次"), 0.0, true).clicked();
                    hide = th::soft_button(ui, tr("先收起"), 0.0).clicked();
                });
            });
        if again {
            self.save_settings(None);
        }
        if hide {
            self.save_error_hidden = Some(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_windows_grow_slowly() {
        let z = |w: f32, h: f32| auto_scale(Vec2::new(w, h));
        assert_eq!(z(BASE_W, BASE_H), 1.0);
        assert_eq!(z(600.0, 900.0), AUTO_MIN_ZOOM, "窄窗口不再继续缩小，靠收起两边");
        assert!((1.1..1.2).contains(&z(1920.0, 1040.0)));
        assert_eq!(z(3840.0, 2100.0), 1.25);
        assert!(z(1300.0, 760.0) == 1.0, "只变宽不放大，多出来的地方给内容");
    }
}
