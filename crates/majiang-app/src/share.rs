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

/// 版面常量（1080x1350 的"牌谱纸"）
const PAPER: Rgba<u8> = Rgba([0xef, 0xe7, 0xd6, 255]);
const INK: Rgba<u8> = Rgba([0x1c, 0x1a, 0x17, 255]);
const ZHU: Rgba<u8> = Rgba([0xb2, 0x3a, 0x2e, 255]);
const MUTED: Rgba<u8> = Rgba([0x6b, 0x60, 0x4e, 255]);
const BRASS: Rgba<u8> = Rgba([0xa9, 0x8b, 0x4f, 255]);

/// 本局称号：玩家这一局"挣"到的身份。
///
/// 必须由**这一局真实发生的事**推出（可复现、可解释）；`rare` 的称号在海报上
/// 用朱批（红圈 + 竖排小注）标出来，而不是一个色块。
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
    pub after_kong: bool,
    pub your_kongs: u32,
    pub you_declared: bool,
    pub wall_empty: bool,
    pub first_round: bool,
    pub you_dealt_in: bool,
    pub draw: bool,
    pub fan_names: Vec<&'static str>,
}

/// 按优先级给这一局定一个称号
pub fn honor_for(f: &HonorFacts) -> Honor {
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

/// 海报上要写的字（都由 `share_ui` 从这一局里摘出来）
pub struct SheetText<'a> {
    /// 页眉右上：`东 圈 · 第 三 局`
    pub round: &'a str,
    /// 收尾一行：`你 · 自 摸 · 4 番`
    pub caption: &'a str,
    /// 番种：`缺门 · 杠上开花 · 自摸`
    pub fan_line: &'a str,
    /// 朱批小注（竖排）：`杠后补牌`
    pub note: &'a str,
    /// 数据表四格：标签 + 值
    pub stats: [(&'a str, String); 4],
}

/// 拼一张海报。
///
/// 设计取向：这张图不该是"游戏截图 + 装饰"，而应该像**一张手填的牌谱**——
/// 暖白纸、墨线、一栏朱丝；称号竖排在最右一栏（中文特有的竖排，横向版式做不到），
/// 稀有称号用**朱批**（红圈 + 竖排小注）标记，而不是一个色块。
pub fn compose(table_rgba: &[u8], w: u32, h: u32, text: &SheetText, honor: &Honor) -> RgbaImage {
    // 手机上这张图大概只占 380 pt 宽，1080 的图缩到 1/3：
    // 所有字号都得按"缩完还能一眼看清"来定。所以只留四样东西——
    // 牌桌照片、称号（最大）、一行战绩、二维码。别的全砍掉。
    let mut out = paper();

    // —— 照片：铺满顶部整宽（牌桌宽大于高，方图会裁掉两侧牌墙）
    let photo_h = ((POSTER_W as u64 * h as u64) / w.max(1) as u64) as u32;
    let photo_h = photo_h.clamp(560, 760);
    let target = POSTER_W as f32 / photo_h as f32;
    let (cw, ch) = if (w as f32 / h as f32) > target {
        ((h as f32 * target) as u32, h)
    } else {
        (w, (w as f32 / target) as u32)
    };
    let src = image::RgbaImage::from_raw(w, h, table_rgba.to_vec()).expect("截图尺寸对不上");
    let mut photo = image::imageops::crop_imm(&src, (w - cw) / 2, (h - ch) / 2, cw, ch).to_image();
    photo = image::imageops::resize(
        &photo,
        POSTER_W,
        photo_h,
        image::imageops::FilterType::Lanczos3,
    );
    for px in photo.pixels_mut() {
        px[3] = 255;
    }
    vignette(&mut photo, 0.10);
    image::imageops::replace(&mut out, &photo, 0, 0);
    // 照片与白纸之间一道金线，别的线一概不加
    hairline(&mut out, photo_h, 0, POSTER_W, BRASS);
    hairline(
        &mut out,
        photo_h + 1,
        0,
        POSTER_W,
        Rgba([0xa9, 0x8b, 0x4f, 90]),
    );

    // —— 称号：整张图的主角（稀有 = 朱红，普通 = 墨）
    let title_color = if honor.rare { ZHU } else { INK };
    let size = title_size(honor.title);
    // 照片下面留一口气，再落称号
    let title_y = photo_h as f32 + 44.0 + size * 0.92;
    draw_text_spaced(
        &mut out,
        honor.title,
        size,
        MARGIN - optical_left(honor.title, size),
        title_y,
        size * 0.06,
        title_color,
    );
    // 朱红短线：称号下面压一道，别的不加
    fill_rect(&mut out, MARGIN as u32, (title_y + 34.0) as u32, 96, 6, ZHU);

    // —— 战绩一行（第二重要的信息）
    draw_text_spaced(
        &mut out,
        text.caption,
        58.0,
        MARGIN - optical_left(text.caption, 58.0),
        title_y + 142.0,
        2.0,
        INK,
    );

    // —— 二维码 + 产品名（出站用；码要大，扫得到）
    let qr = 220u32;
    let qx = POSTER_W - MARGIN as u32 - qr;
    let qy = POSTER_H - MARGIN as u32 - qr;
    let code = qr_image_on_paper(qr);
    image::imageops::replace(&mut out, &code, qx as i64, qy as i64);
    // 一圈极细的墨线：二维码的白底和纸色太接近，没有边界时右边距看着就不齐
    hairline_rect_on(
        &mut out,
        qx as i32 - 1,
        qy as i32 - 1,
        qr + 2,
        Rgba([0x1c, 0x1a, 0x17, 60]),
    );
    // 产品名跟二维码底边对齐（不是"差不多高"，是同一个底）
    draw_text_spaced(
        &mut out,
        BRAND,
        44.0,
        MARGIN - optical_left(BRAND, 44.0),
        // 字有 3~4 px 的收笔会落到基线下面，抬一点让"字的底"和二维码的底对齐
        (qy + qr - 4) as f32,
        6.0,
        MUTED,
    );

    out
}

/// 版心到画布边缘的距离（四边同一数值，眼睛才觉得齐）
const MARGIN: f32 = 72.0;

/// 一行字"看起来"的左边界：CJK 字形自带左留白，直接按 x 画会显得缩进去
fn optical_left(text: &str, px: f32) -> f32 {
    use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
    let Ok(font) = FontRef::try_from_slice(MENU_FONT) else {
        return 0.0;
    };
    let scaled = font.as_scaled(PxScale::from(px));
    let Some(ch) = text.chars().next() else {
        return 0.0;
    };
    let gid = scaled.glyph_id(ch);
    match scaled.outline_glyph(gid.with_scale_and_position(PxScale::from(px), point(0.0, 0.0))) {
        Some(g) => g.px_bounds().min.x,
        None => 0.0,
    }
}

/// 称号字号：一行放得下为上限，最小保到手机上还能看清
fn title_size(title: &str) -> f32 {
    let mut size: f32 = 150.0;
    while text_width(title, size) > (POSTER_W - 144) as f32 && size > 96.0 {
        size -= 4.0;
    }
    size
}

/// 暖白纸：底色 + 极细颗粒（像纸纤维）
fn paper() -> RgbaImage {
    let mut img = RgbaImage::from_pixel(POSTER_W, POSTER_H, PAPER);
    let mut seed: u32 = 0x1234_5678;
    for px in img.pixels_mut() {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let n = ((seed >> 24) & 0x03) as i32 - 1;
        for i in 0..3 {
            px[i] = (px[i] as i32 + n).clamp(0, 255) as u8;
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

/// 二维码：白底换成纸色，安静区照留（扫描靠黑白对比，不靠白底）
fn qr_image_on_paper(size: u32) -> RgbaImage {
    let mut img = qr_image(size);
    for px in img.pixels_mut() {
        if px[0] > 200 {
            *px = PAPER; // 和纸一个色：二维码看着像直接印在纸上，而不是贴了一块白
        }
    }
    img
}

/// 任意位置的细线框（不给整个画布居中用）
fn hairline_rect_on(img: &mut RgbaImage, x: i32, y: i32, side: u32, color: Rgba<u8>) {
    for i in 0..side as i32 {
        for (dx, dy) in [
            (0, 0),
            (i, 0),
            (0, i),
            (i, side as i32 - 1),
            (side as i32 - 1, i),
        ] {
            let (xx, yy) = (x + dx, y + dy);
            if xx >= 0 && yy >= 0 && (xx as u32) < img.width() && (yy as u32) < img.height() {
                img.put_pixel(xx as u32, yy as u32, color);
            }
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

    fn frame(color: u8, w: u32, h: u32) -> Vec<u8> {
        let mut v = vec![0u8; (w * h * 4) as usize];
        for px in v.chunks_mut(4) {
            px[0] = color;
            px[1] = color;
            px[2] = color;
            px[3] = 255;
        }
        v
    }

    fn sheet() -> SheetText<'static> {
        SheetText {
            round: "东 圈 · 第 三 局",
            caption: "你 · 自 摸 · 4 番",
            fan_line: "缺门 · 杠上开花 · 自摸",
            note: "杠后补牌",
            stats: [
                ("番", "4".into()),
                ("底分", "3".into()),
                ("座位", "你".into()),
                ("结果", "自摸".into()),
            ],
        }
    }

    fn normal() -> Honor {
        honor_for(&HonorFacts::default())
    }

    #[test]
    fn 海报是4比5的竖图() {
        let p = compose(&frame(90, 1600, 900), 1600, 900, &sheet(), &normal());
        assert_eq!(p.dimensions(), (POSTER_W, POSTER_H));
    }

    #[test]
    fn 手机屏幕上称号要看得清() {
        // 手机里这张图大约占 380 pt 宽，1080 的图缩到 1/3
        for title in ["杠上开花", "杠牌收割师", "守到最后的人"] {
            let pt = title_size(title) * 380.0 / POSTER_W as f32;
            assert!(pt >= 34.0, "「{title}」缩到手机上只有 {pt:.1} pt，太小");
        }
    }

    #[test]
    fn 照片铺在顶部而且在文字之上() {
        let p = compose(&frame(90, 1600, 900), 1600, 900, &sheet(), &normal());
        let photo_h = (POSTER_W as u64 * 900 / 1600) as u32;
        assert!(photo_h < POSTER_W, "照片应该宽大于高");
        // 照片区是画面（灰），下面是纸（暖白）
        let in_photo = p.get_pixel(40, photo_h / 2);
        let in_paper = p.get_pixel(40, POSTER_H - 40);
        assert!(in_photo[0] < in_paper[0], "照片和纸要分得开");
    }

    #[test]
    fn 四边留白一样宽() {
        let p = compose(
            &frame(90, 1600, 900),
            1600,
            900,
            &sheet(),
            &Honor {
                title: "自己摸的路",
                rare: false,
            },
        );
        let ink = |x: u32, y: u32| {
            let px = p.get_pixel(x, y);
            px[0] < 110 && px[1] < 110 && px[2] < 110
        };
        // 标题/战绩/品牌这三行字，左边的像素应该落在同一列（72 上下 ±3）
        let mut lefts = Vec::new();
        for band in [(640u32, 900u32), (900, 1000), (1180, 1340)] {
            let mut found = None;
            for x in 0..POSTER_W {
                if (band.0..band.1).any(|y| ink(x, y)) {
                    found = Some(x);
                    break;
                }
            }
            lefts.push(found.expect("这一段应该有字"));
        }
        for x in &lefts {
            assert!((*x as i32 - 72).abs() <= 3, "左边界不齐：{lefts:?}");
        }
        // 二维码右边和下边也落在 72
        let mut qr_right = 0;
        let mut qr_bottom = 0;
        for y in 1000..POSTER_H {
            for x in 700..POSTER_W {
                if ink(x, y) {
                    qr_right = qr_right.max(x);
                    qr_bottom = qr_bottom.max(y);
                }
            }
        }
        assert!(
            (POSTER_W as i32 - 1 - qr_right as i32 - 72).abs() <= 2,
            "二维码右距 {}≠72",
            POSTER_W - 1 - qr_right
        );
        assert!(
            (POSTER_H as i32 - 1 - qr_bottom as i32 - 72).abs() <= 2,
            "二维码下距 {}≠72",
            POSTER_H - 1 - qr_bottom
        );
    }

    #[test]
    fn 稀有称号用朱红() {
        let rare = Honor {
            title: "杠上开花",
            rare: true,
        };
        let p = compose(&frame(90, 1600, 900), 1600, 900, &sheet(), &rare);
        let photo_h = (POSTER_W as u64 * 900 / 1600) as u32;
        let mut found = false;
        for y in photo_h..(photo_h + 320) {
            for x in 72..(POSTER_W - 72) {
                let px = p.get_pixel(x, y);
                if px[0] > 0x90 && px[1] < 0x60 && px[2] < 0x60 {
                    found = true;
                    break;
                }
            }
            if found {
                break;
            }
        }
        assert!(found, "稀有称号应该是朱红");
    }

    #[test]
    fn 称号按优先级取最亮的那条() {
        let h = honor_for(&HonorFacts {
            you_won: true,
            after_kong: true,
            your_kongs: 2,
            ..Default::default()
        });
        assert_eq!(h.title, "杠上开花");
        assert!(h.rare);

        let h = honor_for(&HonorFacts {
            your_kongs: 2,
            ..Default::default()
        });
        assert_eq!(h.title, "杠牌收割师");

        let h = honor_for(&HonorFacts {
            you_won: true,
            you_declared: true,
            ..Default::default()
        });
        assert_eq!(h.title, "说到做到");

        let h = honor_for(&HonorFacts {
            you_dealt_in: true,
            ..Default::default()
        });
        assert_eq!(h.title, "送温暖慈善家");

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
