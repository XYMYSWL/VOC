// 把 deploy/windows/Assets/voc.ico 做成 .res 交给 MSVC 链接器，exe 在资源管理器里就有 VOC 图标（第 99-5 项）。
// 不依赖 rc.exe 或别的包：.res 的格式很简单，这里直接写。build.rs 里用 include! 引进来。
#[allow(dead_code)]
fn embed_icon(ico: &std::path::Path) {
    println!("cargo:rerun-if-changed={}", ico.display());
    let target = std::env::var("TARGET").unwrap_or_default();
    if !target.contains("windows") || !target.contains("msvc") {
        return;
    }
    let Ok(data) = std::fs::read(ico) else {
        println!("cargo:warning=没找到 {}，exe 不带图标", ico.display());
        return;
    };
    let u16_at = |i: usize| u16::from_le_bytes([data[i], data[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
    if data.len() < 6 || u16_at(2) != 1 {
        println!("cargo:warning={} 不是图标文件", ico.display());
        return;
    }
    let n = u16_at(4) as usize;
    let mut res: Vec<u8> = Vec::new();
    // 一条资源：头（类型、名字都是编号）+ 数据，按 4 字节对齐
    let push = |res: &mut Vec<u8>, ty: u16, name: u16, flags: u16, body: &[u8]| {
        res.extend_from_slice(&(body.len() as u32).to_le_bytes());
        res.extend_from_slice(&32u32.to_le_bytes());
        res.extend_from_slice(&[0xFF, 0xFF]);
        res.extend_from_slice(&ty.to_le_bytes());
        res.extend_from_slice(&[0xFF, 0xFF]);
        res.extend_from_slice(&name.to_le_bytes());
        res.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
        res.extend_from_slice(&flags.to_le_bytes());
        res.extend_from_slice(&0x0409u16.to_le_bytes()); // 语言
        res.extend_from_slice(&0u32.to_le_bytes()); // Version
        res.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
        res.extend_from_slice(body);
        while res.len() % 4 != 0 {
            res.push(0);
        }
    };
    // 开头必须是一条空资源
    res.extend_from_slice(&[0, 0, 0, 0, 0x20, 0, 0, 0, 0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0]);
    res.extend_from_slice(&[0u8; 16]);
    let mut group: Vec<u8> = vec![0, 0, 1, 0];
    group.extend_from_slice(&(n as u16).to_le_bytes());
    for i in 0..n {
        let e = 6 + i * 16;
        let (size, off) = (u32_at(e + 8) as usize, u32_at(e + 12) as usize);
        if off + size > data.len() {
            println!("cargo:warning={} 已损坏", ico.display());
            return;
        }
        push(&mut res, 3, (i + 1) as u16, 0x1010, &data[off..off + size]); // RT_ICON
        group.extend_from_slice(&data[e..e + 8]); // 宽、高、颜色数、保留、位面、位数
        group.extend_from_slice(&(size as u32).to_le_bytes());
        group.extend_from_slice(&((i + 1) as u16).to_le_bytes());
    }
    push(&mut res, 14, 1, 0x1030, &group); // RT_GROUP_ICON
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("voc-icon.res");
    std::fs::write(&out, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
