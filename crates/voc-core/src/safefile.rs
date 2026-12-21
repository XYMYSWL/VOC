//! 配置文件的安全读写（第 108-2 / 3 项），电脑版和手机版共用。
//!
//! - 写：先写临时文件、落盘，再整个替换；写到一半断电、崩溃也不会留下半个文件。出错一定告诉调用的人
//! - 读：读不懂时不当成「没有配置」。先把坏文件另存一份（`<文件名>.broken-<时间>`），再用上次的好备份（`<文件名>.bak`）；
//!   只是个别项不对（例如降级、手改出错）时，只有那几项恢复默认，其他照旧
//! - 文件在、但读不出来（被占用、没权限），又没有备份：这次运行不保存，免得把好文件盖掉

use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// 坏文件最多留几份
const KEEP_BROKEN: usize = 3;

fn with_suffix(p: &Path, s: &str) -> PathBuf {
    let mut n = p.as_os_str().to_owned();
    n.push(s);
    PathBuf::from(n)
}

pub fn backup_path(p: &Path) -> PathBuf {
    with_suffix(p, ".bak")
}

/// 写整个文件：要么是新内容，要么还是旧内容
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = with_suffix(path, &format!(".tmp{}", std::process::id()));
    let r = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        // 杀毒软件、同步盘可能正好打开着旧文件：等一下再试
        retry(|| std::fs::rename(&tmp, path))
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// 刚存好的就当备份：授权码、身份被删掉或换掉时用，免得旧的还留在备份里
pub fn refresh_backup(path: &Path) -> io::Result<()> {
    write_atomic(&backup_path(path), &std::fs::read(path)?)
}

/// 被别的程序短暂占用（Windows 报「拒绝访问」/「正在使用」）时多试几次
fn retry<T>(mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut n = 0;
    loop {
        match f() {
            Err(e) if n < 5 && (e.kind() == ErrorKind::PermissionDenied || matches!(e.raw_os_error(), Some(32 | 33)) && cfg!(windows)) => {
                n += 1;
                std::thread::sleep(Duration::from_millis(20 * n));
            }
            r => return r,
        }
    }
}

/// 坏文件另存一份，返回存到哪了
pub fn keep_broken(path: &Path) -> Option<PathBuf> {
    let to = with_suffix(path, &format!(".broken-{}", voc_proto::now_millis()));
    std::fs::copy(path, &to).ok()?;
    let prefix = format!("{}.broken-", path.file_name()?.to_string_lossy());
    let mut old: Vec<PathBuf> = std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&prefix)))
        .collect();
    old.sort();
    for p in old.iter().take(old.len().saturating_sub(KEEP_BROKEN)) {
        let _ = std::fs::remove_file(p);
    }
    Some(to)
}

#[derive(Debug)]
pub struct Loaded<T> {
    /// None = 从来没有过配置，或坏了又没有备份
    pub value: Option<T>,
    /// 用的是备份
    pub from_backup: bool,
    /// 坏文件另存到了哪里
    pub broken: Option<PathBuf>,
    /// 看不懂、恢复成默认的项
    pub dropped: Vec<String>,
    /// 文件在但读不出来、也没有备份：这次不要保存
    pub refuse_save: Option<String>,
}

/// 解析 JSON 配置。整体不行时一项一项试，看不懂的项用默认值。返回 (配置, 恢复默认的项)；完全不是配置返回 None
fn parse<T: serde::Serialize + serde::de::DeserializeOwned + Default>(bytes: &[u8]) -> Option<(T, Vec<String>)> {
    if let Ok(v) = serde_json::from_slice::<T>(bytes) {
        return Some((v, Vec::new()));
    }
    let serde_json::Value::Object(got) = serde_json::from_slice(bytes).ok()? else { return None };
    let serde_json::Value::Object(mut base) = serde_json::to_value(T::default()).ok()? else { return None };
    let mut dropped = Vec::new();
    for (k, v) in got {
        let old = base.insert(k.clone(), v);
        if serde_json::from_value::<T>(serde_json::Value::Object(base.clone())).is_err() {
            match old {
                Some(o) => base.insert(k.clone(), o),
                None => base.remove(&k),
            };
            dropped.push(k);
        }
    }
    Some((serde_json::from_value(serde_json::Value::Object(base)).ok()?, dropped))
}

pub fn load_json<T: serde::Serialize + serde::de::DeserializeOwned + Default>(path: &Path) -> Loaded<T> {
    let mut out = Loaded { value: None, from_backup: false, broken: None, dropped: Vec::new(), refuse_save: None };
    let bak = backup_path(path);
    match retry(|| std::fs::read(path)) {
        Ok(bytes) => match parse::<T>(&bytes) {
            Some((v, dropped)) => {
                if dropped.is_empty() {
                    // 确认是好的：留作备份
                    if std::fs::read(&bak).ok().as_deref() != Some(&bytes) {
                        let _ = write_atomic(&bak, &bytes);
                    }
                } else {
                    out.broken = keep_broken(path);
                }
                out.value = Some(v);
                out.dropped = dropped;
                return out;
            }
            None => out.broken = keep_broken(path),
        },
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => out.refuse_save = Some(e.to_string()),
    }
    if let Some((v, dropped)) = std::fs::read(&bak).ok().and_then(|b| parse::<T>(&b)) {
        out.value = Some(v);
        out.dropped = dropped;
        out.from_backup = true;
        out.refuse_save = None;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Serialize, serde::Deserialize, Default, Debug, PartialEq)]
    #[serde(default)]
    struct Cfg {
        name: String,
        gain: f32,
        keys: Vec<u32>,
    }

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("voc-safefile-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn good() -> Cfg {
        Cfg { name: "甲".into(), gain: 1.5, keys: vec![1, 2] }
    }

    #[test]
    fn broken_file_falls_back_to_backup_and_is_kept() {
        let d = dir("bak");
        let p = d.join("a.json");
        assert!(load_json::<Cfg>(&p).value.is_none(), "first run");
        write_atomic(&p, &serde_json::to_vec(&good()).unwrap()).unwrap();
        assert_eq!(load_json::<Cfg>(&p).value, Some(good()));
        // 断电后常见的样子：截断、全是 0、空文件
        for bad in [&b"{\"name\":\"\xe7"[..], &[0u8; 64][..], &b""[..]] {
            std::fs::write(&p, bad).unwrap();
            let l = load_json::<Cfg>(&p);
            assert_eq!((l.value, l.from_backup), (Some(good()), true));
            assert_eq!(std::fs::read(l.broken.unwrap()).unwrap(), bad, "original kept");
        }
        // 没有备份：说得出坏文件在哪，不会悄悄当成第一次运行
        std::fs::remove_file(backup_path(&p)).unwrap();
        let l = load_json::<Cfg>(&p);
        assert!(l.value.is_none() && l.broken.is_some());
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(2));
            keep_broken(&p);
        }
        let n = std::fs::read_dir(&d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".broken-")).count();
        assert_eq!(n, KEEP_BROKEN);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 一项不对（NaN 写成 null、类型变了）只丢那一项，不丢整个配置
    #[test]
    fn one_bad_field_keeps_the_rest() {
        let d = dir("field");
        let p = d.join("a.json");
        std::fs::write(&p, r#"{"name":"乙","gain":null,"keys":[7],"新版本的项":1}"#).unwrap();
        let l = load_json::<Cfg>(&p);
        assert_eq!(l.value, Some(Cfg { name: "乙".into(), gain: 0.0, keys: vec![7] }));
        assert_eq!(l.dropped, ["gain"]);
        assert!(l.broken.is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn failed_write_reports_and_keeps_old_content() {
        let d = dir("write");
        let p = d.join("a.json");
        write_atomic(&p, b"old").unwrap();
        // 目标是个文件夹 / 上级是个文件：写不进去，要报错，旧文件不动，临时文件不留
        assert!(write_atomic(&p.join("x.json"), b"new").is_err());
        std::fs::create_dir(d.join("dir.json")).unwrap();
        assert!(write_atomic(&d.join("dir.json"), b"new").is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"old");
        assert!(!std::fs::read_dir(&d).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains(".tmp")));
        let _ = std::fs::remove_dir_all(&d);
    }
}
