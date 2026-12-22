//! 个人资料（第 98-75～79 项）：头像、在线状态（含自动离开）、名字颜色、称号。
//! 都只经端到端加密发给成员，服务器看不到；对方是旧版本时看到的还是字母头像、没有状态点。

use super::*;
use crate::e2e::Look;
use crate::icons::Icon;
use crate::theme::{self as th, BoldText};
use eframe::egui::{RichText, Vec2};
use voc_i18n::{tn, tr};
use voc_proto::e2e::{STATUS_AWAY, STATUS_DND, STATUS_ONLINE};

/// 状态的名字（界面用）
/// 「离开」带上下文：表里另有「离开（频道）」= Leave，这里是状态 Away
pub(crate) const STATUS_NAMES: [&str; 3] = [tn!("在线"), tn!("离开@@状态"), tn!("勿扰")];
/// 自动离开可选的分钟数（0 = 不自动）
const AWAY_CHOICES: [u32; 6] = [0, 5, 10, 15, 30, 60];

/// 一个人显示用的资料（从端到端资料里取；旧版本的人全是 None）
#[derive(Default, Clone)]
pub(crate) struct Shown {
    pub status: Option<u8>,
    pub status_text: Option<String>,
    pub color: Option<u8>,
    pub title: Option<String>,
}

/// 这一帧要用的头像贴图和资料（画界面前一次性取好，画的时候不用再借 App）
#[derive(Default)]
pub(crate) struct Faces {
    map: HashMap<u32, (Option<egui::TextureHandle>, Shown, u8)>,
    by_name: HashMap<String, u32>,
}

pub(crate) use voc_core::avatar::AvaColors;

impl Faces {
    pub fn face(&self, id: u32) -> th::Face<'_> {
        match self.map.get(&id) {
            Some((t, sh, hue)) => th::Face { tex: t.as_ref(), status: sh.status, hue: Some(*hue) },
            None => th::Face::default(),
        }
    }
    pub fn shown(&self, id: u32) -> Shown {
        self.map.get(&id).map(|(_, s, _)| s.clone()).unwrap_or_default()
    }
    /// 按名字找头像（聊天、私聊名单用）；人不在线就按名字算颜色
    pub fn face_of(&self, name: &str) -> th::Face<'_> {
        self.id_of(name).map(|id| self.face(id)).unwrap_or_default()
    }
    /// 聊天里只有名字：按名字找人（同一服务器上昵称不重复）
    pub fn id_of(&self, name: &str) -> Option<u32> {
        self.by_name.get(name).copied()
    }
}

/// 三种状态各是什么意思（状态菜单里的小字）
const STATUS_DESC: [&str; 3] = [tn!("别人看到你在"), tn!("一段时间没动会自动切换"), tn!("不弹通知，未读照样记着")];

/// 点左下角自己的头像弹出的菜单：切换状态、改状态文字。返回是否改了（改了要 push_look）
pub(crate) fn status_menu(ui: &mut egui::Ui, cfg: &mut Persisted, auto_away: &mut bool) -> bool {
    let mut changed = false;
    ui.spacing_mut().item_spacing.y = 2.0;
    for (i, n) in STATUS_NAMES.iter().enumerate() {
        let i = i as u8;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 50.0), egui::Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rect, th::r_ctl(), th::RAISED());
        }
        let p = ui.painter();
        let c = egui::pos2(rect.left() + 24.0, rect.center().y);
        if i == STATUS_ONLINE {
            p.circle_filled(c, 10.0, th::GREEN());
        } else {
            th::paint_status_mark(p, c, 22.0, i, th::PANEL());
        }
        let g = p.layout_no_wrap(voc_i18n::trc(n).to_string(), if cfg.status == i { th::bold(th::BODY) } else { th::regular(th::BODY) }, th::TEXT());
        p.galley(egui::pos2(rect.left() + 46.0, rect.center().y - 1.0 - g.size().y), g, th::TEXT());
        let g = th::truncated(p, tr(STATUS_DESC[i as usize]), th::regular(th::SMALL), th::TEXT_DIM(), rect.width() - 82.0);
        p.galley(egui::pos2(rect.left() + 46.0, rect.center().y + 1.0), g, th::TEXT_DIM());
        if cfg.status == i {
            crate::icons::paint(p, egui::Rect::from_center_size(egui::pos2(rect.right() - 18.0, rect.center().y), Vec2::splat(18.0)), Icon::Check, th::ACCENT_TEXT());
        }
        if resp.clicked() {
            cfg.status = i;
            *auto_away = false;
            changed = true;
        }
    }
    ui.add_space(6.0);
    let r = ui.add(egui::TextEdit::singleline(&mut cfg.status_text).align(egui::Align2::LEFT_CENTER).hint_text(tr("状态文字（例如：在吃饭）")).char_limit(voc_proto::e2e::STATUS_TEXT_MAX).desired_width(f32::INFINITY));
    changed |= r.changed();
    changed
}

#[cfg(windows)]
fn last_input_tick() -> u32 {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if unsafe { GetLastInputInfo(&mut li) }.as_bool() {
        li.dwTime
    } else {
        0
    }
}

#[cfg(not(windows))]
fn last_input_tick() -> u32 {
    0
}

impl App {
    /// 现在对外的状态：手动选的；手动是「在线」时，自动离开会把它变成「离开」
    pub(crate) fn my_status(&self) -> u8 {
        if self.cfg.status == STATUS_ONLINE && self.auto_away {
            STATUS_AWAY
        } else {
            self.cfg.status.min(STATUS_DND)
        }
    }

    pub(crate) fn my_look(&self) -> Look {
        let opt = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_string());
        Look {
            avatar: (!self.cfg.avatar.is_empty()).then(|| voc_proto::e2e::unb64(&self.cfg.avatar)).flatten(),
            status: self.my_status(),
            status_text: opt(&self.cfg.status_text),
            color: self.cfg.name_color,
            title: opt(&self.cfg.title),
        }
    }

    /// 把现在的外观交给端到端加密（没变化时 set_look 什么都不发）
    pub(crate) fn push_look(&mut self) {
        let look = self.my_look();
        if let Screen::Main(s) = &self.screen {
            if let Some(e2e) = &s.e2e {
                e2e.lock().unwrap().set_look(&look);
            }
        }
    }

    /// 每秒一次：自动离开（键鼠没动、也没说话）
    pub(crate) fn look_tick(&mut self) {
        if self.look_checked.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.look_checked = std::time::Instant::now();
        let t = last_input_tick();
        if t != self.last_input_tick || self.settings.transmitting.load(Ordering::Relaxed) {
            self.last_input_tick = t;
            self.last_activity = std::time::Instant::now();
        }
        let min = self.cfg.auto_away_min;
        let away = min > 0 && self.last_activity.elapsed() >= Duration::from_secs(min as u64 * 60);
        if away != self.auto_away {
            self.auto_away = away;
            crate::applog::log(if away { "状态：自动离开" } else { "状态：回来了" });
        }
        self.push_look();
    }

    /// 某人的资料（自己的从设置取）
    fn shown(&self, s: &Session, id: u32) -> Shown {
        if id == s.user_id {
            let opt = |v: &str| (!v.trim().is_empty()).then(|| v.trim().to_string());
            return Shown { status: Some(self.my_status()), status_text: opt(&self.cfg.status_text), color: self.cfg.name_color, title: opt(&self.cfg.title) };
        }
        let Some(e2e) = &s.e2e else { return Shown::default() };
        let e = e2e.lock().unwrap();
        let known = e.member_has(id, voc_proto::e2e::FEATURE_AVATAR);
        match e.profiles.get(&id) {
            Some(p) if known => Shown { status: Some(p.status), status_text: p.status_text.clone(), color: p.color, title: p.title.clone() },
            _ => Shown::default(),
        }
    }

    /// 画主界面前：把每个人的头像贴图和资料取好
    pub(crate) fn faces_now(&mut self, s: &Session, ctx: &egui::Context) -> Faces {
        let ids: Vec<(u32, String)> = s.users.iter().map(|u| (u.id, u.name.clone())).collect();
        self.ava_colors.update(&s.users.iter().map(|u| (u.id, u.name.as_str(), u.channel_id)).collect::<Vec<_>>());
        let shown: Vec<Shown> = ids.iter().map(|(id, _)| self.shown(s, *id)).collect();
        let mut f = Faces::default();
        for ((id, name), sh) in ids.into_iter().zip(shown) {
            let (sh, tex) = match self.demo.looks.get(&id).cloned() {
                // 演示模式（截图用）：假资料
                Some((dsh, img)) if self.demo.active => {
                    let tex = img.and_then(|b| {
                        let key = format!("demo-{id}");
                        if let Some((k, t)) = self.faces.get(&id).filter(|(k, _)| *k == key) {
                            let _ = k;
                            return Some(t.clone());
                        }
                        let t = ctx.load_texture(key.clone(), crate::images::decode_avatar(&b)?, egui::TextureOptions::LINEAR);
                        self.faces.insert(id, (key, t.clone()));
                        Some(t)
                    });
                    (dsh, tex)
                }
                _ => (sh, self.face_tex(s, ctx, id)),
            };
            let hue = self.ava_colors.hue(id).unwrap_or_else(|| th::name_hue(&name));
            f.by_name.insert(name, id);
            f.map.insert(id, (tex, sh, hue));
        }
        // 走了的人的贴图不留
        let online: std::collections::HashSet<u32> = f.map.keys().copied().collect();
        self.faces.retain(|id, _| online.contains(id));
        f
    }

    /// 头像贴图：有图就解码一次缓存起来，指纹变了重解
    pub(crate) fn face_tex(&mut self, s: &Session, ctx: &egui::Context, id: u32) -> Option<egui::TextureHandle> {
        if id == s.user_id {
            return self.my_face_tex(ctx);
        }
        let (hash, bytes) = s.e2e.as_ref()?.lock().unwrap().avatars.get(&id).cloned()?;
        if let Some((h, t)) = self.faces.get(&id) {
            if *h == hash {
                return Some(t.clone());
            }
        }
        let img = crate::images::decode_avatar(&bytes)?;
        let tex = ctx.load_texture(format!("face-{id}-{hash}"), img, egui::TextureOptions::LINEAR);
        self.faces.insert(id, (hash, tex.clone()));
        Some(tex)
    }

    pub(crate) fn my_face_tex(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        if self.cfg.avatar.is_empty() {
            self.my_face = None;
            return None;
        }
        let key = self.cfg.avatar.len().to_string() + &self.cfg.avatar[..self.cfg.avatar.len().min(24)];
        if let Some((k, t)) = &self.my_face {
            if *k == key {
                return Some(t.clone());
            }
        }
        let bytes = voc_proto::e2e::unb64(&self.cfg.avatar)?;
        let img = crate::images::decode_avatar(&bytes)?;
        let tex = ctx.load_texture("face-me", img, egui::TextureOptions::LINEAR);
        self.my_face = Some((key, tex.clone()));
        Some(tex)
    }

    /// 名字的颜色：自己选了就用自己选的，否则沿用原来的颜色
    pub(crate) fn name_text(name: &str, shown: &Shown, fallback: egui::Color32) -> RichText {
        RichText::new(name).color(shown.color.map(th::chosen_name_color).unwrap_or(fallback))
    }

    /// 名字后面的称号小标签、悬停显示状态文字
    pub(crate) fn title_tag(ui: &mut egui::Ui, shown: &Shown) {
        if let Some(t) = &shown.title {
            th::pill(ui, t, th::ACCENT_TEXT(), th::ACCENT_SOFT());
        }
    }

    /// 悬停提示：状态 + 状态文字
    pub(crate) fn status_hover(shown: &Shown) -> Option<String> {
        let st = shown.status?;
        let name = voc_i18n::trc(STATUS_NAMES[st.min(2) as usize]);
        Some(match &shown.status_text {
            Some(t) => tr!("{name}，{t}", "name" => name, "t" => t),
            None => name.to_string(),
        })
    }

    /// 设置 → 个人资料
    pub(crate) fn ui_profile_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let tex = self.my_face_tex(&ctx);
        let hue = Some(self.ava_colors.hue(self.my_id()).unwrap_or_else(|| th::name_hue(&self.cfg.name)));
        th::group(ui, |ui| {
            // 上面一行就是预览：头像、名字颜色、称号，别人看到的就是这样
            th::row_free(ui, |ui| {
                ui.horizontal(|ui| {
                    let name = self.cfg.name.clone();
                    let face = th::Face { tex: tex.as_ref(), status: Some(self.my_status()), hue };
                    th::avatar(ui, &name, 72.0, false, &face, th::PANEL());
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        ui.add_space(8.0);
                        let shown = Shown { status: None, status_text: None, color: self.cfg.name_color, title: (!self.cfg.title.trim().is_empty()).then(|| self.cfg.title.trim().to_string()) };
                        ui.horizontal(|ui| {
                            ui.label(Self::name_text(&name, &shown, th::TEXT()).b().size(th::H2));
                            Self::title_tag(ui, &shown);
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if th::soft_button(ui, tr("选择头像…"), 0.0).clicked() {
                                let path = rfd::FileDialog::new().set_title(tr("选择头像图片")).add_filter(tr("图片"), &["png", "jpg", "jpeg", "gif", "webp", "bmp"]).pick_file();
                                if let Some(p) = path {
                                    match crate::images::prepare_avatar(&p) {
                                        Ok(bytes) => {
                                            self.cfg.avatar = voc_proto::e2e::b64(&bytes);
                                            self.avatar_error = None;
                                            self.push_look();
                                        }
                                        Err(e) => self.avatar_error = Some(e),
                                    }
                                }
                            }
                            if !self.cfg.avatar.is_empty() && th::link_button(ui, tr("去掉头像")).clicked() {
                                self.cfg.avatar.clear();
                                self.push_look();
                            }
                        });
                        if let Some(e) = &self.avatar_error {
                            ui.label(RichText::new(e).size(th::SMALL).color(th::RED()));
                        }
                    });
                });
                ui.add_space(6.0);
                th::hint(ui, tr("自动裁成正方形、缩小到 128×128。头像、状态、颜色和称号都只经端到端加密发给同服务器的成员，服务器看不到。"));
            });
            th::row_ex(ui, tr("名字颜色"), "", 330.0, |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                for i in (0..voc_proto::e2e::NAME_COLORS).rev() {
                    let sel = self.cfg.name_color == Some(i);
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::click());
                    ui.painter().circle_filled(rect.center(), 9.0, th::chosen_name_color(i));
                    if sel {
                        ui.painter().circle_stroke(rect.center(), 12.0, egui::Stroke::new(2.0, th::TEXT()));
                    }
                    if resp.clicked() {
                        self.cfg.name_color = Some(i);
                        self.push_look();
                    }
                }
                if ui.selectable_label(self.cfg.name_color.is_none(), tr("默认")).clicked() {
                    self.cfg.name_color = None;
                    self.push_look();
                }
            });
            th::row_ex(ui, tr("称号"), tr("显示在名字后面"), 180.0, |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.cfg.title).align(egui::Align2::LEFT_CENTER).hint_text(tr("例如：指挥")).char_limit(voc_proto::e2e::TITLE_MAX).desired_width(160.0));
                if r.changed() {
                    self.push_look();
                }
            });
        });

        th::group_title(ui, tr("在线状态"));
        th::group(ui, |ui| {
            th::row_free(ui, |ui| {
                if status_menu(ui, &mut self.cfg, &mut self.auto_away) {
                    self.push_look();
                }
            });
            th::row(ui, tr("自动显示「离开」"), tr("键盘鼠标这么久没动、也没说话就算离开，一动就恢复"), |ui| {
                let cur = self.cfg.auto_away_min;
                let label = |m: u32| if m == 0 { tr("从不").to_string() } else { tr!("{0} 分钟没动", "0" => m) };
                egui::ComboBox::from_id_salt("auto_away").selected_text(label(cur)).width(150.0).show_ui(ui, |ui| {
                    for m in AWAY_CHOICES {
                        if ui.selectable_label(cur == m, label(m)).clicked() {
                            self.cfg.auto_away_min = m;
                        }
                    }
                });
            });
        });

        th::group_title(ui, tr("这台设备"));
        th::group(ui, |ui| {
            th::row_ex(ui, tr("这台设备的名字"), tr("同一个授权码在两台设备上登录时，另一边会看到这个名字（服务器也看得到）。默认不含电脑名，下次登录生效"), 240.0, |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.cfg.device_name).align(egui::Align2::LEFT_CENTER).char_limit(40).desired_width(220.0));
            });
        });
    }

    /// 我在服务器上的编号（没登录时 0）
    pub(crate) fn my_id(&self) -> u32 {
        match &self.screen {
            Screen::Main(s) => s.user_id,
            _ => 0,
        }
    }
}
