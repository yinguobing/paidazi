//! 战绩海报：一局结束**自动**生成一张 1080x1440 的竖版图。
//!
//! 用户的决定（2026-11-21）：
//! > 不要制作实体分享按钮。每一局结束自动生成海报，然后从屏幕右下角弹出，
//! > 用户点击则放大显示，然后允许用户将这张图片存在他指定的位置。
//!
//! 所以这里只做三件事：拼图、落盘、交给 UI（`share_ui`）去弹/放大/另存。
//! 为什么不做"一键分享到微信"：桌面端没有官方通道（见 docs/SHARE.md）。

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use image::{Rgba, RgbaImage};

/// 海报尺寸：竖版 3:4，微信里看刚好一屏（朋友圈缩略图也不会裁到字）
pub const POSTER_W: u32 = 1080;
pub const POSTER_H: u32 = 1440;
/// 底部信息条高度（牌桌图占上面 1080x1080 的方图）
pub const BAND_H: u32 = 360;

/// 落地页（二维码指向这里）
pub const SHARE_URL: &str = "https://yinguobing.cn/tools/paidazi/";

/// 产品名：海报上只放这个 + 二维码（用户明确要求，不写介绍）
pub const BRAND: &str = "牌搭子";

/// 用游戏自己的字库把字画上去，不依赖系统字体
const MENU_FONT: &[u8] = include_bytes!("../../../assets/fonts/ZhuqueFangsong-Regular.ttf");

/// 生成好的海报：纹理给 UI 显示，路径给"另存为"用
#[derive(Resource, Default)]
pub struct Poster {
    pub image: Option<Handle<Image>>,
    pub path: Option<PathBuf>,
    /// 大图弹层是否打开
    pub enlarged: bool,
}

/// 一局结束 → 等牌摊开 → 抓一帧 → 拼图
#[derive(Resource, Default)]
pub struct PosterTiming {
    /// 距离"该生成海报了"还有多久（秒）；None = 不在等待
    pub countdown: Option<f32>,
    /// 已经向渲染器要过这一帧
    pub requested: bool,
    /// 这一局已经生成过，别每帧重复生成
    pub done_round: bool,
}

/// 这张牌的圈/局/结果，拼图时写在信息条上
#[derive(Resource, Default, Clone)]
pub struct PosterCaption {
    pub line: String,
}

/// 拼一张海报。`table_rgba` 是牌桌那部分的整帧（会被中心裁成正方形）。
pub fn compose(table_rgba: &[u8], w: u32, h: u32, caption: &str) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(POSTER_W, POSTER_H, Rgba([0x12, 0x21, 0x1a, 255]));

    // 上面：中心裁正方形，缩放到 1080x1080
    let side = w.min(h);
    let src = image::RgbaImage::from_raw(w, h, table_rgba.to_vec()).expect("截图尺寸对不上");
    let cropped =
        image::imageops::crop_imm(&src, (w - side) / 2, (h - side) / 2, side, side).to_image();
    let mut table = image::imageops::resize(
        &cropped,
        POSTER_W,
        POSTER_W,
        image::imageops::FilterType::Lanczos3,
    );
    // 窗口截图可能带透明像素（首帧/未渲染区域）。海报是给人看的不透明图，
    // 一律压成不透明——否则小卡片上会透出台呢，看着像"图片没加载"。
    for px in table.pixels_mut() {
        px[3] = 255;
    }
    image::imageops::replace(&mut out, &table, 0, 0);

    // 底部：墨色信息条
    let band = RgbaImage::from_pixel(POSTER_W, BAND_H, Rgba([0x12, 0x21, 0x1a, 255]));
    image::imageops::replace(&mut out, &band, 0, POSTER_W as i64);

    // 二维码：右下角
    let qr = qr_image(220);
    image::imageops::replace(
        &mut out,
        &qr,
        (POSTER_W - 220 - 64) as i64,
        (POSTER_W + (BAND_H - 220) / 2) as i64,
    );

    // 产品名：左边，字号跟着条高走
    draw_text(
        &mut out,
        BRAND,
        96.0,
        72.0,
        (POSTER_W + 120) as f32,
        Rgba([0xf5, 0xf0, 0xe6, 255]),
    );

    // 这一局的结果：产品名下面一行小字
    if !caption.is_empty() {
        draw_text(
            &mut out,
            caption,
            44.0,
            72.0,
            (POSTER_W + 240) as f32,
            Rgba([0xc9, 0xb8, 0x92, 255]),
        );
    }
    out
}

/// 二维码画成 RGBA 图（带安静区）
fn qr_image(size: u32) -> RgbaImage {
    use qrcode::QrCode;
    let code = QrCode::new(SHARE_URL.as_bytes()).expect("二维码内容编不出来");
    let modules = code.width() as u32;
    let quiet = 2u32; // 每个模块 2 格安静区，够扫码
    let total = modules + quiet * 2;
    let scale = (size / total).max(1);
    let drawn = total * scale;
    let mut img = RgbaImage::from_pixel(drawn, drawn, Rgba([255, 255, 255, 255]));
    let colors = code.to_colors();
    for y in 0..modules {
        for x in 0..modules {
            if colors[(y * modules + x) as usize] != qrcode::types::Color::Dark {
                continue;
            }
            for dy in 0..scale {
                for dx in 0..scale {
                    img.put_pixel(
                        (x + quiet) * scale + dx,
                        (y + quiet) * scale + dy,
                        Rgba([0x12, 0x21, 0x1a, 255]),
                    );
                }
            }
        }
    }
    // 白底圆角（这里不做圆角：扫码更稳）
    img
}

/// 用朱雀仿宋把一行字画上去（左上角对齐到 `x, y` 的基线附近）。
fn draw_text(img: &mut RgbaImage, text: &str, px: f32, x: f32, y: f32, color: Rgba<u8>) {
    use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
    let Ok(font) = FontRef::try_from_slice(MENU_FONT) else {
        return;
    };
    let scaled = font.as_scaled(PxScale::from(px));
    let mut caret = x;
    let baseline = y;
    for ch in text.chars() {
        let gid = scaled.glyph_id(ch);
        if let Some(g) = scaled
            .outline_glyph(gid.with_scale_and_position(PxScale::from(px), point(caret, baseline)))
        {
            let bbox = g.px_bounds();
            g.draw(|gx, gy, coverage| {
                let px_x = bbox.min.x as i32 + gx as i32;
                let px_y = bbox.min.y as i32 + gy as i32;
                if px_x < 0 || px_y < 0 || px_x as u32 >= img.width() || px_y as u32 >= img.height()
                {
                    return;
                }
                let dst = img.get_pixel_mut(px_x as u32, px_y as u32);
                let a = coverage;
                for i in 0..3 {
                    dst[i] = (dst[i] as f32 * (1.0 - a) + color[i] as f32 * a) as u8;
                }
                dst[3] = 255;
            });
        }
        caret += scaled.h_advance(gid);
    }
}

/// 落盘：`~/.local/share/paidazi/share/局-时间.png`，返回路径
pub fn save_png(data: &[u8]) -> std::io::Result<PathBuf> {
    let dir = share_dir();
    std::fs::create_dir_all(&dir)?;
    let stamp = time_stamp();
    let path = dir.join(format!("战绩-{stamp}.png"));
    std::fs::write(&path, data)?;
    Ok(path)
}

pub fn share_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("XDG_DATA_HOME") {
        PathBuf::from(dir).join("paidazi").join("share")
    } else if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home).join(".local/share/paidazi/share")
    } else {
        PathBuf::from("share")
    }
}

fn time_stamp() -> String {
    // 不引 chrono：用系统时间拼一个够用的
    let now = std::time::SystemTime::now();
    let secs = now
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

/// 让用户挑一个位置保存（zenity 有就用，没有就退回到"已经存到默认目录"）
pub fn ask_save_as(src: &Path) -> Option<PathBuf> {
    let out = std::process::Command::new("zenity")
        .args([
            "--file-selection",
            "--save",
            "--confirm-overwrite",
            "--title=保存战绩海报",
            &format!("--filename={}", src.display()),
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let target = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if target.is_empty() {
        return None;
    }
    std::fs::copy(src, &target).ok()?;
    Some(PathBuf::from(target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 海报是一张1080x1440的竖图() {
        let table = vec![0u8; 400 * 300 * 4];
        let p = compose(&table, 400, 300, "东圈 第 1 局 · 自摸");
        assert_eq!(p.dimensions(), (POSTER_W, POSTER_H));
    }

    #[test]
    fn 二维码能编出来而且有安静的边() {
        let qr = qr_image(220);
        assert!(qr.width() > 0);
        // 左上角应该是白的（安静区）
        assert_eq!(qr.get_pixel(0, 0)[0], 255);
    }

    #[test]
    fn 结果行会被画到信息条里() {
        let table = vec![0u8; 300 * 300 * 4];
        let a = compose(&table, 300, 300, "");
        let b = compose(&table, 300, 300, "东圈 第 1 局 · 自摸");
        // 有字的那张，信息条里应该多出亮像素
        let lit = |img: &RgbaImage| {
            (POSTER_W..POSTER_H)
                .flat_map(|y| (0..POSTER_W).map(move |x| (x, y)))
                .filter(|(x, y)| img.get_pixel(*x, *y)[0] > 120)
                .count()
        };
        assert!(lit(&b) > lit(&a));
    }

    #[test]
    fn 海报目录在数据目录下() {
        let dir = share_dir();
        assert!(dir.ends_with("paidazi/share"), "{dir:?}");
    }
}
