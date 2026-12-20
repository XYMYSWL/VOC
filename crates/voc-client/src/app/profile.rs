//! 个人资料（第 98-75～79 项）：头像、在线状态（含自动离开）、名字颜色、称号。
//! 都只经端到端加密发给成员，服务器看不到；对方是旧版本时看到的还是字母头像、没有状态点。

use super::*;
use crate::e2e::Look;
use crate::theme as th;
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
    map: HashMap<u32, (Option<egui::TextureHandle>, Shown)>,
    by_name: HashMap<String, u32>,
}

impl Faces {
    pub fn face(&self, id: u32) -> th::Face<'_> {
        match self.map.get(&id) {
            Some((t, sh)) => th::Face { tex: t.as_ref(), status: sh.status },
            None => th::Face::default(),
        }
    }
    pub fn tex(&self, id: u32) -> Option<&egui::TextureHandle> {
        self.map.get(&id).and_then(|(t, _)| t.as_ref())
    }
    pub fn shown(&self, id: u32) -> Shown {
        self.map.get(&id).map(|(_, s)| s.clone()).unwrap_or_default()
    }
    /// 聊天里只有名字：按名字找人（同一服务器上昵称不重复）
    pub fn id_of(&self, name: &str) -> Option<u32> {
        self.by_name.get(name).copied()
    }
}

/// 左下角点自己的头像弹出的菜单：切换状态、改状态文字。返回是否改了（改了要 push_look）
pub(crate) fn status_menu(ui: &mut egui::Ui, cfg: &mut Persisted, auto_away: &mut bool) -> bool {
    let mut changed = false;
    for (i, n) in STATUS_NAMES.iter().enumerate() {
        let i = i as u8;
        if ui.selectable_label(cfg.status == i, RichText::new(format!("● {}", voc_i18n::trc(n))).color(th::status_color(i))).clicked() {
            cfg.status = i;
            *auto_away = false;
            changed = true;
        }
    }
    ui.separator();
    let r = ui.add(egui::TextEdit::singleline(&mut cfg.status_text).hint_text(tr("状态文字（例如：在吃饭）")).char_limit(voc_proto::e2e::STATUS_TEXT_MAX).desired_width(200.0));
    changed |= r.changed();
    if cfg.status == STATUS_DND {
        ui.label(RichText::new(tr("勿扰：不弹通知，未读照样记着")).size(11.5).color(th::TEXT_FAINT()));
    }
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
    pub(crate) fn faces_now(&mut self, ctx: &egui::Context) -> Faces {
        let Screen::Main(s) = &self.screen else { return Faces::default() };
        let ids: Vec<(u32, String)> = s.users.iter().map(|u| (u.id, u.name.clone())).collect();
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
                _ => (sh, self.face_tex(ctx, id)),
            };
            f.by_name.insert(name, id);
            f.map.insert(id, (tex, sh));
        }
        // 走了的人的贴图不留
        let online: std::collections::HashSet<u32> = f.map.keys().copied().collect();
        self.faces.retain(|id, _| online.contains(id));
        f
    }

    /// 头像贴图：有图就解码一次缓存起来，指纹变了重解
    pub(crate) fn face_tex(&mut self, ctx: &egui::Context, id: u32) -> Option<egui::TextureHandle> {
        let Screen::Main(s) = &self.screen else { return None };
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
            th::pill(ui, t, th::ACCENT_HOVER(), th::ACCENT_SOFT());
        }
    }

    /// 悬停提示：状态 + 状态文字
    pub(crate) fn status_hover(shown: &Shown) -> Option<String> {
        let st = shown.status?;
        let name = voc_i18n::trc(STATUS_NAMES[st.min(2) as usize]);
        Some(match &shown.status_text {
            Some(t) => format!("{name} · {t}"),
            None => name.to_string(),
        })
    }

    /// 设置 → 个人资料
    pub(crate) fn ui_profile_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        th::section(ui, tr("头像"));
        ui.horizontal(|ui| {
            let tex = self.my_face_tex(&ctx);
            let name = self.cfg.name.clone();
            th::avatar_face(ui, &name, 72.0, false, &th::Face { tex: tex.as_ref(), status: Some(self.my_status()) });
            ui.add_space(12.0);
            ui.vertical(|ui| {
                if ui.button(tr("选择图片…")).clicked() {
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
                if !self.cfg.avatar.is_empty() && ui.button(tr("去掉头像")).clicked() {
                    self.cfg.avatar.clear();
                    self.push_look();
                }
                if let Some(e) = &self.avatar_error {
                    ui.label(RichText::new(e).size(12.0).color(th::RED()));
                }
            });
        });
        th::hint(ui, tr("自动裁成正方形、缩小到 128×128。只经端到端加密发给同服务器的成员，服务器看不到；对方是旧版本时看到的还是字母头像。"));

        th::section(ui, tr("状态"));
        ui.horizontal(|ui| {
            for (i, n) in STATUS_NAMES.iter().enumerate() {
                let i = i as u8;
                if ui.selectable_label(self.cfg.status == i, RichText::new(format!("● {}", voc_i18n::trc(n))).color(th::status_color(i))).clicked() {
                    self.cfg.status = i;
                    self.auto_away = false;
                    self.push_look();
                }
            }
        });
        let r = ui.add(egui::TextEdit::singleline(&mut self.cfg.status_text).hint_text(tr("状态文字（例如：在吃饭）")).char_limit(voc_proto::e2e::STATUS_TEXT_MAX).desired_width(260.0));
        if r.changed() {
            self.push_look();
        }
        ui.horizontal(|ui| {
            ui.label(tr("自动离开"));
            let cur = self.cfg.auto_away_min;
            let label = |m: u32| if m == 0 { tr("从不").to_string() } else { tr!("{0} 分钟没动", "0" => m) };
            egui::ComboBox::from_id_salt("auto_away").selected_text(label(cur)).show_ui(ui, |ui| {
                for m in AWAY_CHOICES {
                    if ui.selectable_label(cur == m, label(m)).clicked() {
                        self.cfg.auto_away_min = m;
                    }
                }
            });
        });
        th::hint(ui, tr("键盘鼠标这么久没动、也没说话，就自动显示「离开」，一动就恢复。勿扰：不弹 Windows 通知，未读照样记着。"));

        th::section(ui, tr("名字颜色和称号"));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            if ui.selectable_label(self.cfg.name_color.is_none(), tr("默认")).clicked() {
                self.cfg.name_color = None;
                self.push_look();
            }
            for i in 0..voc_proto::e2e::NAME_COLORS {
                let sel = self.cfg.name_color == Some(i);
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click());
                ui.painter().circle_filled(rect.center(), 9.0, th::chosen_name_color(i));
                if sel {
                    ui.painter().circle_stroke(rect.center(), 11.0, egui::Stroke::new(2.0, th::TEXT()));
                }
                if resp.clicked() {
                    self.cfg.name_color = Some(i);
                    self.push_look();
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr("称号"));
            let r = ui.add(egui::TextEdit::singleline(&mut self.cfg.title).hint_text(tr("例如：指挥")).char_limit(voc_proto::e2e::TITLE_MAX).desired_width(140.0));
            if r.changed() {
                self.push_look();
            }
        });
        // 预览
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let shown = Shown { status: Some(self.my_status()), status_text: None, color: self.cfg.name_color, title: (!self.cfg.title.trim().is_empty()).then(|| self.cfg.title.trim().to_string()) };
            ui.label(RichText::new(tr("预览：")).color(th::TEXT_FAINT()));
            ui.label(Self::name_text(&self.cfg.name, &shown, th::TEXT()).strong());
            Self::title_tag(ui, &shown);
        });
        th::hint(ui, tr("颜色和称号是你自己设的，大家都能看到；同样只经端到端加密发送。"));

        th::section(ui, tr("这台设备的名字"));
        ui.add(egui::TextEdit::singleline(&mut self.cfg.device_name).char_limit(40).desired_width(220.0));
        th::hint(ui, tr("用同一个授权码在两台电脑上登录时，另一边会看到这个名字（服务器也看得到），用来认出是不是你自己。默认不含电脑名。下次登录生效。"));
    }
}
