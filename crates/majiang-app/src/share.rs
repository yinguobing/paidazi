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
#[allow(dead_code)] // 版面重构后不再按"信息条"切分，留着给外部引用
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
    /// 海报的 PNG 字节。**不自动落盘**（用户 2026-11-21：不要自动存到数据目录），
    /// 只有玩家点「保存」时才写文件，所以字节留在内存里。
    pub png: Option<Vec<u8>>,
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

/// 版面（都是 1080x1440 画布上的绝对坐标）
const MARGIN: u32 = 56; // 最外层留白
const FRAME_IN: u32 = 40; // 双线外框
const PHOTO: u32 = 904; // 照片边长（方形裁切）
const PHOTO_AT: u32 = 88;
const RULE_Y: u32 = 1032; // 分隔线
const TITLE_Y: u32 = 1128; // 产品名的基线
const CAPTION_Y: u32 = 1204; // 结果行的基线
const QR_BLOCK: u32 = 228; // 二维码白底块（含留白）
const SEAL: u32 = 96; // 印章边长

const INK: Rgba<u8> = Rgba([0x12, 0x1f, 0x19, 255]);
const INK_DEEP: Rgba<u8> = Rgba([0x0b, 0x13, 0x10, 255]);
const IVORY: Rgba<u8> = Rgba([0xf3, 0xed, 0xe1, 255]);
const BRASS: Rgba<u8> = Rgba([0xc9, 0xb8, 0x92, 255]);
const VERMILION: Rgba<u8> = Rgba([0xa6, 0x2b, 0x22, 255]);

/// 拼一张海报。`table_rgba` 是牌桌那部分的整帧（中心裁成正方形贴进相框）。
///
/// 版面是"印出来的战绩帖"：双线外框、带象牙边的方照片、一道分隔线、
/// 大字产品名、结果一行、右下角白底二维码、左下角一枚朱红「战绩」印章。
pub fn compose(table_rgba: &[u8], w: u32, h: u32, caption: &str) -> RgbaImage {
    let mut out = ink_background();

    // —— 照片：中心裁方形 → 缩放 → 暗角 → 贴进象牙"相框"
    let side = w.min(h);
    let src = image::RgbaImage::from_raw(w, h, table_rgba.to_vec()).expect("截图尺寸对不上");
    let cropped =
        image::imageops::crop_imm(&src, (w - side) / 2, (h - side) / 2, side, side).to_image();
    let mut photo = image::imageops::resize(
        &cropped,
        PHOTO,
        PHOTO,
        image::imageops::FilterType::Lanczos3,
    );
    // 截图可能带透明像素；海报是不透明印刷品
    for px in photo.pixels_mut() {
        px[3] = 255;
    }
    vignette(&mut photo, 0.20);

    // 相框底影（往下偏 10 px 的暗块）
    fill_rect(
        &mut out,
        PHOTO_AT + 10,
        PHOTO_AT + 10,
        PHOTO + 16,
        PHOTO + 16,
        Rgba([0, 0, 0, 90]),
    );
    // 象牙相框 8 px
    fill_rect(
        &mut out,
        PHOTO_AT - 8,
        PHOTO_AT - 8,
        PHOTO + 16,
        PHOTO + 16,
        IVORY,
    );
    image::imageops::replace(&mut out, &photo, PHOTO_AT as i64, PHOTO_AT as i64);
    hairline_rect_at(&mut out, PHOTO_AT, PHOTO, 1, Rgba([0xf3, 0xed, 0xe1, 70]));

    // —— 双线外框
    hairline_rect(&mut out, FRAME_IN, 2, BRASS);
    hairline_rect(&mut out, FRAME_IN + 8, 1, Rgba([0xc9, 0xb8, 0x92, 110]));

    // —— 分隔线 + 中间一颗菱形
    hairline(&mut out, RULE_Y, MARGIN + 32, POSTER_W - MARGIN - 32, BRASS);
    diamond(&mut out, POSTER_W / 2, RULE_Y, 9, BRASS);
    diamond(&mut out, MARGIN + 32, RULE_Y, 5, BRASS);
    diamond(&mut out, POSTER_W - MARGIN - 32, RULE_Y, 5, BRASS);

    // —— 产品名（字距拉开一点，像烫金标题）
    draw_text_spaced(
        &mut out,
        BRAND,
        104.0,
        (MARGIN + 32) as f32,
        TITLE_Y as f32,
        16.0,
        IVORY,
    );

    // —— 结果一行
    if !caption.is_empty() {
        draw_text_spaced(
            &mut out,
            caption,
            40.0,
            (MARGIN + 32) as f32,
            CAPTION_Y as f32,
            3.0,
            BRASS,
        );
    }

    // —— 结果下面一道朱红短线：把印章的红和标题区分开，视觉上收口
    if !caption.is_empty() {
        fill_rect(&mut out, MARGIN + 32, CAPTION_Y + 34, 120, 3, VERMILION);
    }

    // —— 左下角朱红印章「战绩」（竖排两个字）
    let seal_x = MARGIN + 32;
    let seal_y = POSTER_H - MARGIN - SEAL;
    fill_rect(&mut out, seal_x, seal_y, SEAL, SEAL, VERMILION);
    // 印章里两个字竖排，按实际字宽居中
    for (i, ch) in ["战", "绩"].iter().enumerate() {
        let w = text_width(ch, 42.0);
        draw_text_spaced(
            &mut out,
            ch,
            42.0,
            seal_x as f32 + (SEAL as f32 - w) / 2.0,
            seal_y as f32 + 56.0 + i as f32 * 44.0,
            0.0,
            IVORY,
        );
    }

    // —— 右下角二维码：白底块 + 细铜线边
    let qr = qr_image(QR_BLOCK - 20);
    let qx = POSTER_W - MARGIN - QR_BLOCK;
    let qy = POSTER_H - MARGIN - QR_BLOCK;
    fill_rect(&mut out, qx - 2, qy - 2, QR_BLOCK + 4, QR_BLOCK + 4, BRASS);
    fill_rect(
        &mut out,
        qx,
        qy,
        QR_BLOCK,
        QR_BLOCK,
        Rgba([0xfa, 0xf7, 0xf0, 255]),
    );
    let inner = (QR_BLOCK - qr.width()) / 2;
    image::imageops::replace(&mut out, &qr, (qx + inner) as i64, (qy + inner) as i64);

    out
}

/// 墨绿底：上深下浅的极轻渐变 + 一层几乎看不见的颗粒（避免大面积死平）
fn ink_background() -> RgbaImage {
    let mut img = RgbaImage::from_pixel(POSTER_W, POSTER_H, INK);
    let mut seed: u32 = 0x9e37_79b9;
    for (y, row) in img.rows_mut().enumerate() {
        let t = y as f32 / POSTER_H as f32;
        let mut base = [0u8; 3];
        for i in 0..3 {
            base[i] = (INK[i] as f32 * (1.0 - t) + INK_DEEP[i] as f32 * t) as u8;
        }
        for px in row {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let n = ((seed >> 24) & 0x07) as i32 - 3;
            *px = Rgba([
                (base[0] as i32 + n).clamp(0, 255) as u8,
                (base[1] as i32 + n).clamp(0, 255) as u8,
                (base[2] as i32 + n).clamp(0, 255) as u8,
                255,
            ]);
        }
    }
    img
}

/// 不透明色块（简单覆盖，不做混合）
fn fill_rect(img: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32, color: Rgba<u8>) {
    for yy in y..(y + h).min(img.height()) {
        for xx in x..(x + w).min(img.width()) {
            img.put_pixel(xx, yy, color);
        }
    }
}

/// 一条横线
fn hairline(img: &mut RgbaImage, y: u32, x0: u32, x1: u32, color: Rgba<u8>) {
    fill_rect(img, x0, y, x1.saturating_sub(x0), 1, color);
}

/// 一圈矩形框线（粗细可调）
fn hairline_rect(img: &mut RgbaImage, inset: u32, thick: u32, color: Rgba<u8>) {
    let x0 = inset;
    let y0 = inset;
    let w = POSTER_W - inset * 2;
    let h = POSTER_H - inset * 2;
    fill_rect(img, x0, y0, w, thick, color);
    fill_rect(img, x0, y0 + h - thick, w, thick, color);
    fill_rect(img, x0, y0, thick, h, color);
    fill_rect(img, x0 + w - thick, y0, thick, h, color);
}

/// 指定方框内一圈细线（用于照片压边）
fn hairline_rect_at(img: &mut RgbaImage, x: u32, side: u32, thick: u32, color: Rgba<u8>) {
    fill_rect(img, x, x, side, thick, color);
    fill_rect(img, x, x + side - thick, side, thick, color);
    fill_rect(img, x, x, thick, side, color);
    fill_rect(img, x + side - thick, x, thick, side, color);
}

/// 量一行字的宽度（印章居中用）
fn text_width(text: &str, px: f32) -> f32 {
    use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
    let Ok(font) = FontRef::try_from_slice(MENU_FONT) else {
        return 0.0;
    };
    let scaled = font.as_scaled(PxScale::from(px));
    text.chars()
        .map(|c| scaled.h_advance(scaled.glyph_id(c)))
        .sum()
}

/// 菱形装饰
fn diamond(img: &mut RgbaImage, cx: u32, cy: u32, r: u32, color: Rgba<u8>) {
    for dy in 0..=r {
        let span = r - dy;
        for dx in 0..=span {
            img.put_pixel(cx + dx, cy + dy, color);
            img.put_pixel(cx + dx, cy.wrapping_sub(dy), color);
            img.put_pixel(cx.wrapping_sub(dx), cy + dy, color);
            img.put_pixel(cx.wrapping_sub(dx), cy.wrapping_sub(dy), color);
        }
    }
}

/// 照片暗角：越靠边压得越暗（印刷感的关键）
fn vignette(img: &mut RgbaImage, strength: f32) {
    let (w, h) = img.dimensions();
    let cx = w as f32 / 2.0;
    let cy = h as f32 / 2.0;
    let max_r = (cx * cx + cy * cy).sqrt();
    for (x, y, px) in img.enumerate_pixels_mut() {
        let dx = x as f32 - cx;
        let dy = y as f32 - cy;
        let r = (dx * dx + dy * dy).sqrt() / max_r;
        let k = 1.0 - strength * (r * r);
        for i in 0..3 {
            px[i] = (px[i] as f32 * k).clamp(0.0, 255.0) as u8;
        }
    }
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
fn draw_text_spaced(
    img: &mut RgbaImage,
    text: &str,
    px: f32,
    x: f32,
    y: f32,
    tracking: f32,
    color: Rgba<u8>,
) {
    use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
    let Ok(font) = FontRef::try_from_slice(MENU_FONT) else {
        return;
    };
    let scaled = font.as_scaled(PxScale::from(px));
    let mut caret = x;
    for ch in text.chars() {
        let gid = scaled.glyph_id(ch);
        if let Some(g) =
            scaled.outline_glyph(gid.with_scale_and_position(PxScale::from(px), point(caret, y)))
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
                for i in 0..3 {
                    dst[i] = (dst[i] as f32 * (1.0 - coverage) + color[i] as f32 * coverage) as u8;
                }
                dst[3] = 255;
            });
        }
        caret += scaled.h_advance(gid) + tracking;
    }
}

#[allow(dead_code)] // 保留无字距版本（印章/短文本可能用）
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

/// 默认的保存位置（`~/图片` 或 `~/Pictures`，没有就放家目录）
pub fn default_save_path() -> PathBuf {
    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    let pictures = ["Pictures", "图片", "图片集"]
        .iter()
        .map(|d| home.join(d))
        .find(|p| p.is_dir())
        .unwrap_or_else(|| home.clone());
    pictures.join(format!("牌搭子-战绩-{}.png", time_stamp()))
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

/// 让用户挑一个位置（zenity），返回目标路径；取消就 None。
pub fn ask_save_path(default: &Path) -> Option<PathBuf> {
    let out = std::process::Command::new("zenity")
        .args([
            "--file-selection",
            "--save",
            "--confirm-overwrite",
            "--title=保存战绩海报",
            &format!("--filename={}", default.display()),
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
    fn 海报有外框和印章() {
        let table = vec![128u8; 400 * 400 * 4];
        let p = compose(&table, 400, 400, "东圈 第 1 局 · 自摸");
        // 双线外框：最外那条在 FRAME_IN 处
        let frame = p.get_pixel(FRAME_IN, FRAME_IN + 100);
        assert!(
            frame[0] > 0x80 && frame[1] > 0x70,
            "外框应该是铜色：{frame:?}"
        );
        // 印章：左下角一块朱红
        let seal = p.get_pixel(MARGIN + 60, POSTER_H - MARGIN - SEAL + 40);
        assert!(seal[0] > 0x80 && seal[2] < 0x60, "印章应该是朱红：{seal:?}");
        // 照片有暗角：角落比中心暗
        let corner = p.get_pixel(PHOTO_AT + 4, PHOTO_AT + 4)[0];
        let mid = p.get_pixel(PHOTO_AT + PHOTO / 2, PHOTO_AT + PHOTO / 2)[0];
        assert!(corner < mid, "暗角没压下来：角 {corner} 中心 {mid}");
    }

    #[test]
    fn 默认保存路径是个png() {
        let p = default_save_path();
        assert_eq!(p.extension().and_then(|e| e.to_str()), Some("png"));
        assert!(p.to_string_lossy().contains("牌搭子-战绩"), "{p:?}");
    }
}
