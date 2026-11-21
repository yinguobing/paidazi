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
/// 4:5——朋友圈/小红书都给满屏，比 3:4 更像"一张帖"
pub const POSTER_H: u32 = 1350;
/// 底部信息条高度（牌桌图占上面 1080x1080 的方图）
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

/// 版面常量（1080x1350 画布上的绝对坐标）
const MARGIN: u32 = 56;
const FRAME_IN: u32 = 40;
const PHOTO_X: u32 = 40;
const PHOTO_Y: u32 = 48;
const PHOTO_W: u32 = 1000;
/// 照片最高多少（4:3 的帧会顶到这个上限）
const PHOTO_MAX_H: u32 = 680;
const LEFT: u32 = 72;
const SEAL: u32 = 96;
const QR_BLOCK: u32 = 170;

const INK: Rgba<u8> = Rgba([0x12, 0x1f, 0x19, 255]);
const INK_DEEP: Rgba<u8> = Rgba([0x0b, 0x13, 0x10, 255]);
const IVORY: Rgba<u8> = Rgba([0xf3, 0xed, 0xe1, 255]);
const BRASS: Rgba<u8> = Rgba([0xc9, 0xb8, 0x92, 255]);
const VERMILION: Rgba<u8> = Rgba([0xa6, 0x2b, 0x22, 255]);

/// 本局称号：玩家这一局"挣"到的身份。
///
/// 原则：必须由**这一局真实发生的事**推出（可复现、可解释），否则第二次就不信了。
/// 优先级从上往下取第一条命中；`rare` 的称号用朱红题签排（稀有度直接长在版面上）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Honor {
    pub title: &'static str,
    pub rare: bool,
}

/// 判定称号要用到的事实（由 `share_ui` 从 `Table` 里摘出来，纯数据，方便单测）
#[derive(Clone, Debug, Default)]
pub struct HonorFacts {
    pub you_won: bool,
    pub self_draw: bool,
    /// 胡牌前最后一次杠之后补的牌（杠上开花）
    pub after_kong: bool,
    /// 你本局杠了几组
    pub your_kongs: u32,
    pub you_declared: bool,
    /// 牌墙被摸空
    pub wall_empty: bool,
    pub first_round: bool,
    /// 你点的炮
    pub you_dealt_in: bool,
    pub draw: bool,
    /// 番种名字（你胡的时候才有）
    pub fan_names: Vec<&'static str>,
}

/// 按优先级给这一局定一个称号
pub fn honor_for(f: &HonorFacts) -> Honor {
    // —— 稀有（朱红题签）
    if f.you_won && f.after_kong {
        return Honor {
            title: "杠上开花",
            rare: true,
        };
    }
    if f.you_won && f.self_draw && f.wall_empty {
        return Honor {
            title: "海底捞月",
            rare: true,
        };
    }
    // —— 普通
    if f.your_kongs >= 2 {
        return Honor {
            title: "杠牌收割师",
            rare: false,
        };
    }
    if f.you_won && f.fan_names.contains(&"缺门") {
        return Honor {
            title: "缺门道友",
            rare: false,
        };
    }
    if f.you_won && f.you_declared {
        return Honor {
            title: "说到做到",
            rare: false,
        };
    }
    if f.you_won && f.self_draw {
        return Honor {
            title: "自己摸的路",
            rare: false,
        };
    }
    if f.you_won && f.fan_names.contains(&"青龙") {
        return Honor {
            title: "青龙在手",
            rare: false,
        };
    }
    if f.you_won && f.first_round {
        return Honor {
            title: "开门红",
            rare: false,
        };
    }
    if f.you_dealt_in {
        return Honor {
            title: "送温暖慈善家",
            rare: false,
        };
    }
    if f.you_declared && !f.you_won {
        return Honor {
            title: "差一张先生",
            rare: false,
        };
    }
    if f.draw {
        return Honor {
            title: "守到最后的人",
            rare: false,
        };
    }
    Honor {
        title: "牌桌上的人",
        rare: false,
    }
}

/// 拼一张海报。
///
/// 版面分三块：
/// 1. 上面是**横幅照片**（牌桌视角宽大于高，方图会把两边裁掉）；
/// 2. 下面左栏：本局称号（稀有称号用朱红题签）+ 战绩一行；
/// 3. 下面右栏：产品名 + 二维码，作为"出站"的一组。
pub fn compose(table_rgba: &[u8], w: u32, h: u32, caption: &str, honor: &Honor) -> RgbaImage {
    let mut out = ink_background();

    // —— 照片（保持原始比例，宽度铺满，高度封顶）
    let photo_h = ((PHOTO_W as u64 * h as u64) / w.max(1) as u64) as u32;
    let photo_h = photo_h.min(PHOTO_MAX_H);
    let src = image::RgbaImage::from_raw(w, h, table_rgba.to_vec()).expect("截图尺寸对不上");
    // 按目标比例居中裁一刀（帧比 1000x680 更高时只从中间取）
    let target_ratio = PHOTO_W as f32 / photo_h as f32;
    let (cw, ch) = if (w as f32 / h as f32) > target_ratio {
        ((h as f32 * target_ratio) as u32, h)
    } else {
        (w, (w as f32 / target_ratio) as u32)
    };
    let x0 = (w - cw) / 2;
    let y0 = (h - ch) / 2;
    let mut photo = image::imageops::crop_imm(&src, x0, y0, cw, ch).to_image();
    photo = image::imageops::resize(
        &photo,
        PHOTO_W,
        photo_h,
        image::imageops::FilterType::Lanczos3,
    );
    for px in photo.pixels_mut() {
        px[3] = 255; // 截图可能带透明像素；海报是不透明印刷品
    }
    vignette(&mut photo, 0.18);

    // 照片后面压一道影子，贴上去
    fill_rect(
        &mut out,
        PHOTO_X + 8,
        PHOTO_Y + 8,
        PHOTO_W + 8,
        photo_h + 8,
        Rgba([0, 0, 0, 90]),
    );
    image::imageops::replace(&mut out, &photo, PHOTO_X as i64, PHOTO_Y as i64);
    hairline_rect_at(
        &mut out,
        PHOTO_X,
        PHOTO_W.max(photo_h),
        1,
        Rgba([0xf3, 0xed, 0xe1, 60]),
    );

    // —— 双线外框（照片压在框上，只在下方露出来）
    hairline_rect(&mut out, FRAME_IN, 2, BRASS);
    hairline_rect(&mut out, FRAME_IN + 8, 1, Rgba([0xc9, 0xb8, 0x92, 110]));

    // —— 分隔线
    let rule_y = PHOTO_Y + photo_h + 44;
    hairline(&mut out, rule_y, MARGIN + 16, POSTER_W - MARGIN - 16, BRASS);
    diamond(&mut out, POSTER_W / 2, rule_y, 8, BRASS);
    diamond(&mut out, MARGIN + 16, rule_y, 5, BRASS);
    diamond(&mut out, POSTER_W - MARGIN - 16, rule_y, 5, BRASS);

    // —— 页脚线（先把位置算出来，标题块在它上面居中）
    let footer_y = (rule_y + 300).max(POSTER_H - MARGIN - 190);

    // —— 左栏：称号 + 战绩（在分隔线和页脚线之间垂直居中）
    let block_h = 240u32;
    let top = rule_y + (footer_y - rule_y).saturating_sub(block_h) / 2;
    draw_text_spaced(
        &mut out,
        "本 局 称 号",
        22.0,
        LEFT as f32,
        (top + 24) as f32,
        4.0,
        Rgba([0x8f, 0x84, 0x6a, 255]),
    );
    if honor.rare {
        let (bx, by, bw, bh) = (LEFT - 4, top + 48, 400, 104);
        fill_rect(&mut out, bx, by, bw, bh, VERMILION);
        draw_text_spaced(
            &mut out,
            honor.title,
            72.0,
            (bx + 24) as f32,
            (by + 76) as f32,
            4.0,
            IVORY,
        );
    } else {
        draw_text_spaced(
            &mut out,
            honor.title,
            84.0,
            LEFT as f32,
            (top + 132) as f32,
            6.0,
            IVORY,
        );
    }
    if !caption.is_empty() {
        draw_text_spaced(
            &mut out,
            caption,
            38.0,
            LEFT as f32,
            (top + 206) as f32,
            2.0,
            BRASS,
        );
        fill_rect(&mut out, LEFT, top + 232, 96, 3, VERMILION);
    }

    hairline(
        &mut out,
        footer_y,
        MARGIN + 16,
        POSTER_W - MARGIN - 16,
        Rgba([0xc9, 0xb8, 0x92, 90]),
    );

    let seal_y = POSTER_H - MARGIN - SEAL;
    fill_rect(&mut out, LEFT, seal_y, SEAL, SEAL, VERMILION);
    for (i, ch) in ["战", "绩"].iter().enumerate() {
        let tw = text_width(ch, 42.0);
        draw_text_spaced(
            &mut out,
            ch,
            42.0,
            (LEFT as f32) + (SEAL as f32 - tw) / 2.0,
            (seal_y + 56 + i as u32 * 44) as f32,
            0.0,
            IVORY,
        );
    }

    let qx = POSTER_W - MARGIN - QR_BLOCK;
    let qy = POSTER_H - MARGIN - QR_BLOCK;
    let qr = qr_image(QR_BLOCK - 20);
    draw_text_spaced(
        &mut out,
        BRAND,
        38.0,
        (qx + QR_BLOCK) as f32 - text_width(BRAND, 38.0) - 6.0,
        (qy - 18) as f32,
        3.0,
        Rgba([0xcd, 0xc3, 0xb0, 255]),
    );
    fill_rect(&mut out, qx - 4, qy - 4, QR_BLOCK + 8, QR_BLOCK + 8, BRASS);
    fill_rect(
        &mut out,
        qx - 2,
        qy - 2,
        QR_BLOCK + 4,
        QR_BLOCK + 4,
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

    fn table(color: u8, w: u32, h: u32) -> Vec<u8> {
        let mut v = vec![0u8; (w * h * 4) as usize];
        for px in v.chunks_mut(4) {
            px[0] = color;
            px[1] = color;
            px[2] = color;
            px[3] = 255;
        }
        v
    }

    fn normal() -> Honor {
        honor_for(&HonorFacts::default())
    }

    #[test]
    fn 海报是一张1080x1350的竖图() {
        let p = compose(
            &table(90, 400, 300),
            400,
            300,
            "你 · 自摸 · 4 番",
            &normal(),
        );
        assert_eq!(p.dimensions(), (POSTER_W, POSTER_H));
    }

    #[test]
    fn 照片是横幅而不是方图() {
        // 输入 16:9 的帧：照片区应该宽大于高（方图会把两侧牌墙裁掉）
        let p = compose(&table(90, 1600, 900), 1600, 900, "", &normal());
        let photo_h = ((PHOTO_W as u64 * 900) / 1600) as u32;
        assert!(photo_h < PHOTO_W, "照片高 {photo_h} 不应该 >= 宽 {PHOTO_W}");
        // 照片下沿之上仍是画面，之下是墨色底
        let inside = p.get_pixel(PHOTO_X + 10, PHOTO_Y + photo_h - 10);
        let below = p.get_pixel(PHOTO_X + 10, PHOTO_Y + photo_h + 60);
        assert!(inside[1] > below[1], "照片和底色要分得开");
    }

    #[test]
    fn 海报有外框和印章() {
        let p = compose(
            &table(90, 400, 300),
            400,
            300,
            "你 · 自摸 · 4 番",
            &normal(),
        );
        // 双线外框（底部那块没被照片盖住）
        let frame = p.get_pixel(FRAME_IN, POSTER_H - 140);
        assert!(
            frame[0] > 0x80 && frame[1] > 0x70,
            "外框应该是铜色：{frame:?}"
        );
        // 左下角朱红印章
        let seal = p.get_pixel(LEFT + 40, POSTER_H - MARGIN - SEAL + 40);
        assert!(seal[0] > 0x80 && seal[2] < 0x60, "印章应该是朱红：{seal:?}");
    }

    #[test]
    fn 照片四角有暗角() {
        let p = compose(&table(200, 1600, 900), 1600, 900, "", &normal());
        let photo_h = ((PHOTO_W as u64 * 900) / 1600) as u32;
        let corner = p.get_pixel(PHOTO_X + 4, PHOTO_Y + 4)[1];
        let mid = p.get_pixel(PHOTO_X + PHOTO_W / 2, PHOTO_Y + photo_h / 2)[1];
        assert!(corner < mid, "暗角没压下来：角 {corner} 中心 {mid}");
    }

    #[test]
    fn 称号按优先级取最亮的那条() {
        // 杠上开花压过其它一切
        let h = honor_for(&HonorFacts {
            you_won: true,
            after_kong: true,
            self_draw: true,
            your_kongs: 2,
            you_declared: true,
            ..Default::default()
        });
        assert_eq!(h.title, "杠上开花");
        assert!(h.rare);

        // 两杠 → 杠牌收割师
        let h = honor_for(&HonorFacts {
            you_won: true,
            your_kongs: 2,
            ..Default::default()
        });
        assert_eq!(h.title, "杠牌收割师");

        // 报听之后胡了 → 说到做到
        let h = honor_for(&HonorFacts {
            you_won: true,
            you_declared: true,
            ..Default::default()
        });
        assert_eq!(h.title, "说到做到");

        // 点炮 → 自嘲称号
        let h = honor_for(&HonorFacts {
            you_dealt_in: true,
            ..Default::default()
        });
        assert_eq!(h.title, "送温暖慈善家");

        // 报听没胡
        let h = honor_for(&HonorFacts {
            you_declared: true,
            ..Default::default()
        });
        assert_eq!(h.title, "差一张先生");

        // 荒庄
        let h = honor_for(&HonorFacts {
            draw: true,
            ..Default::default()
        });
        assert_eq!(h.title, "守到最后的人");

        // 什么都没有也要有个称号
        let h = honor_for(&HonorFacts::default());
        assert_eq!(h.title, "牌桌上的人");
        assert!(!h.rare);
    }

    #[test]
    fn 称号里不出现麻将两个字() {
        let cases = [
            HonorFacts {
                you_won: true,
                after_kong: true,
                ..Default::default()
            },
            HonorFacts {
                you_won: true,
                self_draw: true,
                wall_empty: true,
                ..Default::default()
            },
            HonorFacts {
                your_kongs: 2,
                ..Default::default()
            },
            HonorFacts {
                you_dealt_in: true,
                ..Default::default()
            },
            HonorFacts {
                draw: true,
                ..Default::default()
            },
        ];
        for f in cases {
            let t = honor_for(&f).title;
            assert!(!t.contains("麻将"), "称号里不能有麻将：{t}");
            assert!(!t.contains("专家") && !t.contains("大师"), "别用泛词：{t}");
        }
    }

    #[test]
    fn 二维码能编出来而且有安静的边() {
        let qr = qr_image(220);
        assert!(qr.width() > 0);
        assert_eq!(qr.get_pixel(0, 0)[0], 255);
    }

    #[test]
    fn 默认保存路径是个png() {
        let p = default_save_path();
        assert_eq!(p.extension().and_then(|e| e.to_str()), Some("png"));
        assert!(p.to_string_lossy().contains("牌搭子-战绩"), "{p:?}");
    }
}
