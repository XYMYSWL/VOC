//! 电脑版设置的读写（第 108-2 / 3 / 4 / 12 项）。
//!
//! 主文件是 `settings.json`（和 eframe 的 `app.ron` 在同一个文件夹），写法见 `voc_core::safefile`。
//! `app.ron` 里照旧也写一份：装回旧版本时还读得到。eframe 自己写 app.ron 是直接覆盖、出错只打日志，所以不再靠它。

use super::*;
use std::path::PathBuf;
use voc_core::safefile;

/// 解不开的机密最多留几份
const KEEP_SEALED: usize = 4;

pub(crate) struct Store {
    /// None = 测试 / 演示 / 截图模式，不读也不写
    path: Option<PathBuf>,
    /// 上次写成功的内容（哈希；一样就不重复写盘）
    last: Option<[u8; 32]>,
    /// 上次存的机密（哈希）：变了就连备份一起换掉，删掉的授权码不留在备份里
    secrets: Option<[u8; 32]>,
    /// 上次没保存成功的原因（界面上一直提示，直到保存成功）
    pub error: Option<String>,
    /// 这次运行不保存（原文件读不出来，怕把好文件盖掉）
    refuse: Option<String>,
}

fn fix(v: &mut f32, lo: f32, hi: f32, def: f32) {
    *v = if v.is_finite() { v.clamp(lo, hi) } else { def };
}

/// 解开一项机密。解不开的原文放进 kept 留着；kept 里有这台电脑解得开的就用回来。返回 true = 这次丢了
fn unseal(v: &mut String, kept: &mut Vec<String>, prefer_kept: bool) -> bool {
    let opened = crate::secret::open(v);
    if opened.is_none() && !kept.contains(v) {
        kept.insert(0, std::mem::take(v));
        kept.truncate(KEEP_SEALED);
    }
    let have = opened.as_ref().is_some_and(|o| !o.is_empty());
    let back = kept.iter().position(|k| crate::secret::open(k).is_some_and(|o| !o.is_empty()));
    let old = back.and_then(|i| crate::secret::open(&kept.remove(i)));
    match (old, opened) {
        (Some(o), _) if prefer_kept || !have => {
            *v = o;
            false
        }
        (_, Some(o)) => {
            *v = o;
            false
        }
        (_, None) => {
            v.clear();
            true
        }
    }
}

impl Persisted {
    /// 所有数值的范围都在这里管：不在范围内的收回来，NaN / 无穷大用默认值（第 108-12 项）。读出来之后、写盘之前都过一遍
    pub(super) fn sanitize(&mut self) {
        let d = Persisted::default();
        fix(&mut self.vad_threshold_db, -80.0, -10.0, d.vad_threshold_db);
        fix(&mut self.input_gain, 0.0, 2.0, d.input_gain);
        fix(&mut self.output_volume, 0.0, 2.0, d.output_volume);
        fix(&mut self.music_gain, 0.0, 2.0, d.music_gain);
        fix(&mut self.sfx_volume, 0.0, 1.0, d.sfx_volume);
        fix(&mut self.commander_duck_db, 0.0, 30.0, d.commander_duck_db);
        for v in self.user_volumes.values_mut().flatten() {
            fix(v, 0.0, 4.0, 1.0);
        }
        self.ptt_tail_ms = self.ptt_tail_ms.min(1000);
        self.voice_kbps = self.voice_kbps.clamp(16, 128);
        self.p2p_budget_mbps = self.p2p_budget_mbps.clamp(1, 1000);
        self.chat_font_pct = self.chat_font_pct.clamp(80, 160);
        self.auto_away_min = self.auto_away_min.min(24 * 60);
        self.view_buffer_mode = self.view_buffer_mode.min(2);
        self.view_buffer_max_ms = self.view_buffer_max_ms.clamp(video::BUFFER_RANGE_MS.0, video::BUFFER_RANGE_MS.1);
        self.share_audio_route = self.share_audio_route.min(2);
        if self.ui_scale != 0 {
            self.ui_scale = self.ui_scale.clamp(50, 200);
        }
        let pick = |v: &mut u8, n: usize, def: u8| {
            if *v as usize >= n {
                *v = def;
            }
        };
        pick(&mut self.dfn_level, denoise::DFN_LEVELS.len(), d.dfn_level);
        pick(&mut self.palette, 4, d.palette);
        self.skin = self.skin.filter(|s| (*s as usize) < crate::theme::THEMES.len());
        // 分隔线拖到的宽度（第 110-D-27 项）
        for (v, r) in [(&mut self.side_w, super::shell::SIDE_RANGE), (&mut self.chat_w, super::shell::CHAT_RANGE)] {
            *v = v.filter(|w| w.is_finite()).map(|w| w.clamp(r.0, r.1));
        }
        pick(&mut self.theme, 3, d.theme);
        pick(&mut self.lang, 4, d.lang);
        pick(&mut self.icon_style, crate::icons::FOLLOW as usize + 1, d.icon_style);
        pick(&mut self.icon_pal, 6, d.icon_pal);
        pick(&mut self.status, 3, d.status);
        self.name_color = self.name_color.filter(|c| *c < voc_proto::e2e::NAME_COLORS);
        self.share.height = self.share.height.clamp(240, 4320);
        self.share.fps = self.share.fps.clamp(5, 240);
        self.share.quality = self.share.quality.min(2);
    }

    /// 读配置后：解开用 Windows 凭据保护加密的身份种子、授权码（第 41-6 项）。返回要告诉用户的话（换了电脑 / Windows 用户，解不开）。
    /// 解不开的原文留在 *_kept 里，不丢：回到原来的电脑 / 用户时自动用回来（第 108-4 项）
    pub(super) fn unseal_secrets(&mut self) -> Vec<&'static str> {
        let mut lost = Vec::new();
        // 身份：留着的原来那个优先（朋友们信任的是它）
        if unseal(&mut self.identity_seed, &mut self.identity_kept, true) {
            lost.push(tr("加密身份是在别的电脑或别的 Windows 用户下保存的，这里解不开，已换成新的。朋友那边会提示你的身份变了，核对安全码后点「信任」就行。原来的还留着，回到原来的电脑或用户时会自动恢复"));
        }
        // 授权码：后来重新输入过的优先
        let mut code = unseal(&mut self.code, &mut self.code_kept, false);
        for s in &mut self.servers {
            code |= unseal(&mut s.code, &mut s.code_kept, false);
        }
        if code {
            lost.push(tr("记住的授权码是在别的电脑或别的 Windows 用户下保存的，这里解不开，请重新输入。原来的还留着，回到原来的电脑或用户时会自动恢复"));
        }
        lost
    }

    /// 写配置前：把机密加密，返回原文（写完用 restore_secrets 放回，内存里一直是明文）
    fn seal_secrets(&mut self) -> Vec<String> {
        let mut plain = vec![self.identity_seed.clone(), self.code.clone()];
        plain.extend(self.servers.iter().map(|s| s.code.clone()));
        self.identity_seed = crate::secret::seal(&self.identity_seed);
        self.code = crate::secret::seal(&self.code);
        for s in &mut self.servers {
            s.code = crate::secret::seal(&s.code);
        }
        plain
    }

    fn restore_secrets(&mut self, plain: Vec<String>) {
        let mut it = plain.into_iter();
        self.identity_seed = it.next().unwrap_or_default();
        self.code = it.next().unwrap_or_default();
        for s in &mut self.servers {
            s.code = it.next().unwrap_or_default();
        }
    }
}

/// 设置放在哪个文件夹：测试指定的 / 开发版自己的，否则和 app.ron 一起（%APPDATA%\voc\data）
fn dir() -> Option<PathBuf> {
    voc_core::data_override().or_else(|| eframe::storage_dir("voc"))
}

/// eframe 的 app.ron 放哪（main.rs 用）：测试 / 开发版不碰真实的那个
pub(crate) fn eframe_path() -> Option<PathBuf> {
    if voc_core::test_env() {
        return Some(std::env::temp_dir().join("voc-test-data"));
    }
    voc_core::data_override().map(|d| d.join("app.ron"))
}

impl Store {
    /// 读设置。返回 (存储, 设置, 要告诉用户的话)
    pub(super) fn open(storage: Option<&dyn eframe::Storage>) -> (Self, Persisted, Vec<String>) {
        let legacy = storage.and_then(|s| eframe::get_value::<Persisted>(s, eframe::APP_KEY));
        if voc_core::test_env() {
            return (Self { path: None, last: None, secrets: None, error: None, refuse: None }, legacy.unwrap_or_default(), Vec::new());
        }
        let has_text = storage.and_then(|s| s.get_string(eframe::APP_KEY)).is_some();
        match dir() {
            Some(d) => Self::open_in(&d, legacy, has_text),
            None => {
                let e = tr("找不到放设置的文件夹").to_string();
                (Self { path: None, last: None, secrets: None, error: Some(e), refuse: None }, legacy.unwrap_or_default(), Vec::new())
            }
        }
    }

    /// legacy = 从 app.ron 读出来的设置；legacy_text = app.ron 里有设置那一项（读不懂也算）
    fn open_in(d: &std::path::Path, legacy: Option<Persisted>, legacy_text: bool) -> (Self, Persisted, Vec<String>) {
        let (path, ron) = (d.join("settings.json"), d.join("app.ron"));
        let mtime = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let l = safefile::load_json::<Persisted>(&path);
        let mut notes = Vec::new();
        let kept = |p: &Option<PathBuf>| p.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        if !l.dropped.is_empty() {
            notes.push(tr!("有 {n} 项设置读不出来，已恢复默认，其他设置照旧。原来的文件存在：{path}", "n" => l.dropped.len(), "path" => kept(&l.broken)));
        } else if l.from_backup {
            notes.push(tr!("设置文件损坏，已用上次启动时的备份恢复，最近改的设置可能要重新设一下。损坏的文件存在：{path}", "path" => kept(&l.broken)));
        }
        let mut refuse = l.refuse_save;
        let cfg = match (l.value, legacy) {
            // 装回过旧版本：旧版本只写 app.ron（没有 saved_at），而且比 settings.json 新
            (Some(_), Some(o)) if o.saved_at == 0 && mtime(&ron) > mtime(&path) => {
                crate::applog::log("设置：app.ron 是旧版本后来写的，用它的");
                notes.clear();
                o
            }
            (Some(n), _) => n,
            (None, Some(o)) => {
                if l.broken.is_some() {
                    notes.push(tr!("设置文件损坏，已用另一份副本恢复。损坏的文件存在：{path}", "path" => kept(&l.broken)));
                }
                refuse = None;
                o
            }
            (None, None) => {
                // app.ron 在、但读不懂：以前这里会悄悄变成默认设置，然后把它盖掉
                let bad_ron = std::fs::metadata(&ron).is_ok_and(|m| m.len() > 0) && (legacy_text || std::fs::read(&ron).is_ok_and(|b| ron_is_broken(&b)));
                let broken = l.broken.or_else(|| bad_ron.then(|| safefile::keep_broken(&ron)).flatten());
                if broken.is_some() {
                    notes.push(tr!("设置文件损坏，也没有备份，已恢复成默认设置。损坏的文件存在：{path}", "path" => kept(&broken)));
                }
                Persisted::default()
            }
        };
        for n in &notes {
            crate::applog::log(format!("设置：{n}"));
        }
        let mut s = Self { path: Some(path), last: None, secrets: None, error: None, refuse };
        if let Some(e) = s.refuse.clone() {
            s.set_error(e);
        }
        (s, cfg, notes)
    }

    fn set_error(&mut self, e: String) {
        if self.error.as_ref() != Some(&e) {
            crate::applog::log(format!("设置没保存成功：{e}"));
        }
        self.error = Some(e);
    }

    /// 保存。内容没变就不写；写失败记在 error 里，下次再试
    pub(super) fn save(&mut self, cfg: &mut Persisted, storage: Option<&mut dyn eframe::Storage>) {
        let Some(path) = self.path.clone() else { return };
        if self.refuse.is_some() {
            return;
        }
        cfg.sanitize();
        cfg.saved_at = 0;
        let hash = {
            use sha2::Digest;
            // 先转成 Value：键排好序，内容一样哈希就一样
            let mut plain = serde_json::to_value(&*cfg).and_then(|v| serde_json::to_vec(&v)).unwrap_or_default();
            let h: [u8; 32] = sha2::Sha256::digest(&plain).into();
            crate::images::wipe(&mut plain);
            h
        };
        if self.last == Some(hash) && self.error.is_none() {
            return;
        }
        cfg.saved_at = voc_proto::now_millis();
        // 身份种子、授权码用 Windows 凭据保护加密后再写盘（第 41-6 项）
        let plain = cfg.seal_secrets();
        let secrets: [u8; 32] = {
            use sha2::Digest;
            sha2::Sha256::digest(plain.join("\n").as_bytes()).into()
        };
        let r = serde_json::to_vec_pretty(&*cfg).map_err(|e| e.to_string()).and_then(|b| safefile::write_atomic(&path, &b).map_err(|e| e.to_string()));
        if let Some(st) = storage {
            eframe::set_value(st, eframe::APP_KEY, &*cfg);
        }
        cfg.restore_secrets(plain);
        match r {
            Ok(()) => {
                self.last = Some(hash);
                if self.secrets != Some(secrets) && safefile::refresh_backup(&path).is_ok() {
                    self.secrets = Some(secrets);
                }
                if self.error.take().is_some() {
                    crate::applog::log("设置：这次保存成功了");
                }
            }
            Err(e) => self.set_error(e),
        }
    }

    /// 设置所在的文件夹
    pub fn folder(&self) -> Option<PathBuf> {
        self.path.as_ref().and_then(|p| p.parent()).map(PathBuf::from)
    }
}

/// app.ron 是不是坏了：好的文件是一个「键: 值」的表，以 } 结尾
fn ron_is_broken(b: &[u8]) -> bool {
    let t = String::from_utf8_lossy(b);
    let t = t.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    !(t.starts_with('{') && t.ends_with('}'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("voc-cfgstore-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn sample() -> Persisted {
        Persisted { name: "甲".into(), code: "KH-TEST".into(), identity_seed: "种子".into(), voice_kbps: 64, ..Default::default() }
    }

    #[test]
    fn round_trip_backup_and_no_needless_writes() {
        let d = dir("round");
        let (mut st, _, notes) = Store::open_in(&d, None, false);
        assert!(notes.is_empty(), "first run is not a problem to report");
        let mut c = sample();
        st.save(&mut c, None);
        assert!(st.error.is_none());
        assert_eq!((c.code.as_str(), c.identity_seed.as_str()), ("KH-TEST", "种子"), "still plain in memory");
        let text = std::fs::read_to_string(d.join("settings.json")).unwrap();
        assert!(!text.contains("KH-TEST") && !text.contains("种子"), "secrets are sealed on disk");
        // 内容没变：不写盘
        std::fs::write(d.join("settings.json"), "看有没有动过").unwrap();
        st.save(&mut c, None);
        assert_eq!(std::fs::read_to_string(d.join("settings.json")).unwrap(), "看有没有动过");
        std::fs::write(d.join("settings.json"), &text).unwrap();

        let (_, mut c, notes) = Store::open_in(&d, None, false);
        assert!(notes.is_empty() && c.unseal_secrets().is_empty());
        assert_eq!((c.name.as_str(), c.code.as_str(), c.identity_seed.as_str(), c.voice_kbps), ("甲", "KH-TEST", "种子", 64));

        // 坏了：用备份，告诉用户，坏文件留着
        std::fs::write(d.join("settings.json"), &text.as_bytes()[..text.len() / 2]).unwrap();
        let (_, mut c, notes) = Store::open_in(&d, None, false);
        c.unseal_secrets();
        assert_eq!((c.name.as_str(), c.identity_seed.as_str(), notes.len()), ("甲", "种子", 1));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn broken_app_ron_is_reported_not_silently_reset() {
        let d = dir("ron");
        std::fs::write(d.join("app.ron"), "{\n    \"app\": \"(name:").unwrap();
        let (_, c, notes) = Store::open_in(&d, None, false);
        assert_eq!((c.name.as_str(), notes.len()), ("", 1));
        assert!(std::fs::read_dir(&d).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("app.ron.broken-")));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 升级：从 app.ron 接过来；装回旧版本改过设置再升级：用旧版本后来写的
    #[test]
    fn upgrade_and_downgrade_keep_settings() {
        let d = dir("up");
        std::fs::write(d.join("app.ron"), "{}").unwrap();
        let (mut st, mut c, notes) = Store::open_in(&d, Some(sample()), true);
        assert!(notes.is_empty() && c.name == "甲");
        st.save(&mut c, None);
        let old = || Some(Persisted { name: "旧版改的".into(), ..Default::default() });
        // app.ron 比 settings.json 旧（升级后崩溃过，app.ron 没来得及写）：用新的
        assert_eq!(Store::open_in(&d, old(), true).1.name, "甲");
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(d.join("app.ron"), "{ }").unwrap();
        assert_eq!(Store::open_in(&d, old(), true).1.name, "旧版改的");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn failed_save_is_reported_and_retried() {
        let d = dir("fail");
        std::fs::create_dir(d.join("settings.json")).unwrap(); // 同名文件夹挡着：写不进去
        let mut st = Store { path: Some(d.join("settings.json")), last: None, secrets: None, error: None, refuse: None };
        let mut c = sample();
        st.save(&mut c, None);
        assert!(st.error.is_some());
        std::fs::remove_dir(d.join("settings.json")).unwrap();
        st.save(&mut c, None);
        assert!(st.error.is_none() && d.join("settings.json").is_file(), "same content, but the last try failed: written now");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn out_of_range_and_nan_are_fixed() {
        let mut c = Persisted { vad_threshold_db: f32::NAN, input_gain: f32::INFINITY, output_volume: 99.0, voice_kbps: 0, palette: 200, name_color: Some(99), ui_scale: 1, ..Default::default() };
        c.user_volumes.insert("a".into(), [f32::NAN, -1.0, 1.5]);
        c.sanitize();
        let d = Persisted::default();
        assert_eq!((c.vad_threshold_db, c.input_gain, c.output_volume), (d.vad_threshold_db, d.input_gain, 2.0));
        assert_eq!((c.voice_kbps, c.palette, c.name_color, c.ui_scale), (16, d.palette, None, 50));
        assert_eq!(c.user_volumes["a"], [1.0, 0.0, 1.5]);
        // 默认值本身不该被改
        let mut e = Persisted::default();
        e.sanitize();
        assert_eq!(serde_json::to_value(&e).unwrap(), serde_json::to_value(&d).unwrap());
    }

    /// 第 108-4 项：别的电脑 / 用户加密的解不开：原文留着，换回去自动恢复
    #[cfg(windows)]
    #[test]
    fn sealed_elsewhere_is_kept_and_comes_back() {
        const FOREIGN: &str = "dpapi:AAAABBBB";
        let mut c = Persisted { identity_seed: FOREIGN.into(), code: FOREIGN.into(), ..Default::default() };
        assert_eq!(c.unseal_secrets().len(), 2);
        assert!(c.identity_seed.is_empty() && c.code.is_empty());
        assert_eq!((c.identity_kept.clone(), c.code_kept.clone()), (vec![FOREIGN.to_string()], vec![FOREIGN.to_string()]));
        // 这台电脑上用了新身份、重新输入了授权码；再启动不重复报
        c.identity_seed = crate::secret::seal("新身份");
        c.code = crate::secret::seal("KH-NEW");
        assert!(c.unseal_secrets().is_empty());
        assert_eq!((c.identity_seed.as_str(), c.code.as_str(), c.identity_kept.len()), ("新身份", "KH-NEW", 1));
        // 回到原来的电脑（留着的那份这里解得开，现在这份解不开）：原来的身份回来，另一份换过去留着
        let mut back = Persisted { identity_seed: FOREIGN.into(), identity_kept: vec![crate::secret::seal("原身份")], ..Default::default() };
        assert!(back.unseal_secrets().is_empty());
        assert_eq!((back.identity_seed.as_str(), back.identity_kept.as_slice()), ("原身份", &[FOREIGN.to_string()][..]));
    }
}
