// 把 strings/ 下所有 .tsv 对照表按文件名顺序拼成一份，lib.rs 用 include_str! 打进程序
use std::path::Path;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("strings");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "tsv")).collect())
        .unwrap_or_default();
    files.sort();
    let mut all = String::new();
    for f in &files {
        println!("cargo:rerun-if-changed={}", f.display());
        all.push_str(&std::fs::read_to_string(f).expect("读对照表"));
        all.push('\n');
    }
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("strings.tsv");
    std::fs::write(out, all).unwrap();
}
