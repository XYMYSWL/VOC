//! 聊天图片：选图 / 粘贴 / 拖入 → 压到 20 MB 以内 → 端到端加密分块上传；接收端拼块、解密、解码。
//! 图片只在内存里，不写任何文件；自己的缓冲用完就覆盖清零（阅后即焚）。

use voc_i18n::tr;
use eframe::egui;
use std::sync::Arc;
use voc_proto::file::MAX_IMAGE_BYTES;

/// 聊天里显示用的图片最长边（原图更大时缩小，省显存）
const DISPLAY_MAX: u32 = 2048;
/// 超过 20 MB 时缩到的最长边
const SHRINK_MAX: u32 = 4096;
/// 解码时允许的最大尺寸（防止恶意图片撑爆内存）
const DECODE_MAX_SIDE: u32 = 16384;
const DECODE_MAX_ALLOC: u64 = 768 * 1024 * 1024;

pub use voc_core::images::wipe;

/// 准备好要发送的图片
pub struct Prepared {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub width: u32,
    pub height: u32,
    /// 自己这边显示用
    pub preview: egui::ColorImage,
}

fn limits() -> image::Limits {
    let mut l = image::Limits::default();
    l.max_image_width = Some(DECODE_MAX_SIDE);
    l.max_image_height = Some(DECODE_MAX_SIDE);
    l.max_alloc = Some(DECODE_MAX_ALLOC);
    l
}

fn decode(bytes: &[u8]) -> Result<(image::DynamicImage, image::ImageFormat), String> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    r.limits(limits());
    let fmt = r.format().ok_or(tr("不是支持的图片格式（支持 PNG、JPEG、GIF、WebP、BMP）"))?;
    let img = r.decode().map_err(|e| tr!("图片解码失败：{e}", "e" => e))?;
    Ok((img, fmt))
}

/// 转成显示用的贴图数据（最长边不超过 2048）
pub fn to_display(img: &image::DynamicImage) -> egui::ColorImage {
    let img = if img.width().max(img.height()) > DISPLAY_MAX {
        img.resize(DISPLAY_MAX, DISPLAY_MAX, image::imageops::FilterType::Triangle)
    } else {
        img.clone()
    };
    let rgba = img.to_rgba8();
    egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw())
}

fn mime_of(fmt: image::ImageFormat) -> &'static str {
    match fmt {
        image::ImageFormat::Png => "image/png",
        image::ImageFormat::Jpeg => "image/jpeg",
        image::ImageFormat::Gif => "image/gif",
        image::ImageFormat::WebP => "image/webp",
        image::ImageFormat::Bmp => "image/bmp",
        _ => "application/octet-stream",
    }
}

fn encode_jpeg(img: &image::DynamicImage, quality: u8) -> Vec<u8> {
    let mut out = Vec::new();
    let rgb = img.to_rgb8();
    let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&rgb);
    out
}

fn encode_png(img: &image::DynamicImage) -> Vec<u8> {
    let mut out = Vec::new();
    let _ = img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png);
    out
}

/// 原图不超过 20 MB 且格式通用就原样发（不损失画质）；否则缩小、转 JPEG，压到 20 MB 以内
fn finish(mut bytes: Vec<u8>, img: image::DynamicImage, fmt: image::ImageFormat) -> Result<Prepared, String> {
    let preview = to_display(&img);
    let ok_format = matches!(fmt, image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::Gif | image::ImageFormat::WebP);
    if bytes.len() <= MAX_IMAGE_BYTES && ok_format {
        return Ok(Prepared { bytes, mime: mime_of(fmt), width: img.width(), height: img.height(), preview });
    }
    wipe(&mut bytes);
    let small = if img.width().max(img.height()) > SHRINK_MAX {
        img.resize(SHRINK_MAX, SHRINK_MAX, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    for q in [90u8, 80, 70, 55] {
        let mut out = encode_jpeg(&small, q);
        if out.len() <= MAX_IMAGE_BYTES {
            return Ok(Prepared { bytes: out, mime: "image/jpeg", width: small.width(), height: small.height(), preview });
        }
        wipe(&mut out);
    }
    Err(tr("图片太大，压缩后仍超过 20 MB").into())
}

/// 从文件准备（选图 / 拖入）
pub fn prepare_file(path: &std::path::Path) -> Result<Prepared, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > 200 * 1024 * 1024 {
        return Err(tr("文件太大").into());
    }
    let bytes = std::fs::read(path).map_err(|e| tr!("读取失败：{e}", "e" => e))?;
    let (img, fmt) = decode(&bytes)?;
    finish(bytes, img, fmt)
}

/// 从剪贴板的 RGBA 像素准备（截图粘贴）：先存 PNG，太大再转 JPEG
pub fn prepare_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Result<Prepared, String> {
    let buf = image::RgbaImage::from_raw(width, height, rgba).ok_or(tr("剪贴板图片格式不对"))?;
    let img = image::DynamicImage::ImageRgba8(buf);
    let png = encode_png(&img);
    finish(png, img, image::ImageFormat::Png)
}

/// 新图片的 id 和密钥
/// 接收端：传输在 voc-core（手机版也用），这里只管解成界面贴图
pub type ImageStore = voc_core::images::ImageStore<egui::ColorImage>;
pub type ImageEvent = voc_core::images::ImageEvent<egui::ColorImage>;
pub use voc_core::images::{new_id_and_key, spawn_upload};

/// 接收端：解密后解码成显示用的贴图（最长边 2048），明文用完清零
pub fn new_store() -> ImageStore {
    ImageStore::new(Arc::new(|mut plain: Vec<u8>| {
        let r = decode(&plain).map(|(img, _)| to_display(&img));
        wipe(&mut plain);
        r
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use voc_proto::file::{self, ImageMeta, CHUNK_PLAIN};

    fn test_png(w: u32, h: u32) -> Vec<u8> {
        let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([x as u8, y as u8, 128, 255])));
        encode_png(&img)
    }

    /// 发送端加密分块 → 服务器格式 → 接收端拼块、解密、解码（块乱序、密钥后到也行）
    #[test]
    fn image_roundtrip_through_store() {
        let png = test_png(300, 200);
        let (id, key) = new_id_and_key();
        let total = file::chunk_count(png.len());
        let meta = ImageMeta {
            id,
            key: voc_proto::e2e::b64(&key),
            size: png.len() as u32,
            chunks: total,
            mime: "image/png".into(),
            width: 300,
            height: 200,
        };
        let mut store = new_store();
        let mut wire: Vec<Vec<u8>> = png
            .chunks(CHUNK_PLAIN)
            .enumerate()
            .map(|(s, p)| file::server_chunk(9, &file::client_chunk(id, s as u32, total, &file::encrypt_chunk(&key, id, s as u32, p))))
            .collect();
        wire.reverse();
        for w in &wire {
            store.on_chunk(w);
        }
        store.on_meta(9, meta);
        let t = Instant::now();
        loop {
            let ev = store.poll();
            if let Some(ImageEvent::Ready { key: k, image }) = ev.into_iter().find(|e| matches!(e, ImageEvent::Ready { .. })) {
                assert_eq!(k, (9, id));
                assert_eq!(image.size, [300, 200]);
                assert_eq!(image.pixels[201].r(), 201); // 第一行 x=201 的像素
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(5), "decode did not finish");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn tampered_image_is_rejected() {
        let png = test_png(64, 64);
        let (id, key) = new_id_and_key();
        let mut store = new_store();
        let mut c = file::encrypt_chunk(&key, id, 0, &png);
        c[3] ^= 0xff;
        store.on_chunk(&file::server_chunk(5, &file::client_chunk(id, 0, 1, &c)));
        store.on_meta(
            5,
            ImageMeta { id, key: voc_proto::e2e::b64(&key), size: png.len() as u32, chunks: 1, mime: "image/png".into(), width: 64, height: 64 },
        );
        let t = Instant::now();
        loop {
            if let Some(ImageEvent::Failed { reason, .. }) = store.poll().into_iter().next() {
                assert!(reason.contains("篡改"), "{reason}");
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn small_files_are_sent_as_is_and_huge_ones_shrink() {
        let png = test_png(50, 40);
        let (img, fmt) = decode(&png).unwrap();
        let p = finish(png.clone(), img, fmt).unwrap();
        assert_eq!(p.bytes, png, "small PNG unchanged");
        assert_eq!(p.mime, "image/png");
        // 剪贴板 5000×5000 噪点图：PNG 远超 20 MB，应缩小并转成 JPEG
        let mut seed = 1u32;
        let raw: Vec<u8> = (0..5000 * 5000 * 4)
            .map(|_| {
                seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                (seed >> 16) as u8
            })
            .collect();
        let p = prepare_rgba(5000, 5000, raw).unwrap();
        assert!(p.bytes.len() <= MAX_IMAGE_BYTES, "{}", p.bytes.len());
        assert_eq!(p.mime, "image/jpeg");
        assert!(p.width <= SHRINK_MAX && p.height <= SHRINK_MAX);
        assert!(p.preview.size[0] <= DISPLAY_MAX as usize);
    }

    #[test]
    fn wipe_zeroes_buffer() {
        let mut v = vec![7u8; 100];
        let p = v.as_ptr();
        wipe(&mut v);
        assert!(v.is_empty());
        assert!(unsafe { std::slice::from_raw_parts(p, 100) }.iter().all(|&b| b == 0));
    }
}

/// 头像（第 98-75 项）：裁成正方形、缩到 128×128，压成 JPEG，直到不超过 [`voc_proto::e2e::AVATAR_MAX_BYTES`]
pub fn prepare_avatar(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let img = image::open(path).map_err(|e| voc_i18n::tr!("图片打不开：{e}", "e" => e))?;
    avatar_from_image(&img)
}

pub fn avatar_from_image(img: &image::DynamicImage) -> Result<Vec<u8>, String> {
    let (w, h) = (img.width(), img.height());
    let side = w.min(h);
    if side == 0 {
        return Err(voc_i18n::tr("图片是空的").into());
    }
    let sq = img.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    let small = sq.resize_exact(128, 128, image::imageops::FilterType::Lanczos3).to_rgb8();
    for q in [85u8, 75, 65, 55, 45, 35] {
        let mut out = Vec::new();
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, q);
        small.write_with_encoder(enc).map_err(|e| e.to_string())?;
        if out.len() <= voc_proto::e2e::AVATAR_MAX_BYTES {
            return Ok(out);
        }
    }
    Err(voc_i18n::tr("头像压不到足够小，换一张简单点的图试试").into())
}

/// 解码共享缩略图（第 98-59 项，最多 480×480，否则不显示）
pub fn decode_thumb(bytes: &[u8]) -> Option<egui::ColorImage> {
    let img = image::load_from_memory(bytes).ok()?;
    (img.width() <= 480 && img.height() <= 480 && img.width() > 0).then(|| to_display(&img))
}

/// 解码头像（别人发来的，最多 256×256，否则不显示）
pub fn decode_avatar(bytes: &[u8]) -> Option<egui::ColorImage> {
    let img = image::load_from_memory(bytes).ok()?;
    (img.width() <= 256 && img.height() <= 256 && img.width() > 0).then(|| to_display(&img))
}

#[cfg(test)]
mod avatar_tests {
    #[test]
    fn avatar_is_small_square_jpeg() {
        // 一张有噪声的大图（最难压）
        let img = image::RgbImage::from_fn(900, 600, |x, y| image::Rgb([(x * 7 % 251) as u8, (y * 13 % 241) as u8, ((x ^ y) % 256) as u8]));
        let out = super::avatar_from_image(&image::DynamicImage::ImageRgb8(img)).unwrap();
        assert!(out.len() <= voc_proto::e2e::AVATAR_MAX_BYTES, "{}", out.len());
        let back = super::decode_avatar(&out).unwrap();
        assert_eq!(back.size, [128, 128]);
    }
}
