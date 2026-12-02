//! 用 egui 画两块"要打字"的界面：三步引导、改名字。
//!
//! 为什么换 egui（2026-11-26 用户："换 EGUI，现在根本没法使用"）：
//! 我们自己用 Bevy UI 画的输入框只能靠 `KeyboardInput` + winit 的 IME 事件，
//! 而这台机器（Ubuntu + GNOME + Wayland）**一条 `Ime` 事件都收不到**，中文名
//! 打不进去。egui 有完整的文本控件（选中、光标、输入法、剪贴板），
//! 由 `bevy_egui` 负责渲染和输入对接。
//!
//! 引导和改名字现在共用同一页（`Onboarding` 的 `name_only` 模式），这里只负责画和收字。

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use crate::onboard::{Onboarding, STEPS};

/// 引导页的背景图（永乐宫壁画，跟牌桌用的是同一张）。
#[derive(Resource, Default)]
pub struct PanelArt {
    tex: Option<egui::TextureHandle>,
}

/// 汉字得自己塞给 egui：它自带的字体没有 CJK，不装就是一片方框。
fn load_fonts(ctx: &egui::Context) {
    let path = std::path::PathBuf::from(crate::asset_root()).join("fonts/NotoSansSC-Medium.ttf");
    let Ok(bytes) = std::fs::read(&path) else {
        warn!("egui：读不到中文字体 {}", path.display());
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("cjk".to_owned(), egui::FontData::from_owned(bytes).into());
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, "cjk".to_owned());
    }
    ctx.set_fonts(fonts);
}

/// egui 的 `Context::load_texture` 里有一句 `debug_assert!(边长 <= max_texture_side)`，
/// 而 `max_texture_side` 默认是 2048 —— 超过它的图在 debug 构建里直接 panic。
/// 2026-12-02：`mural_soft.jpg` 是 2560×1390，`cargo run` 一进菜单就炸；
/// release 里那句 assert 被去掉，所以发布版从来没露出过这个雷。
const MAX_TEX_SIDE: u32 = 2048;

/// 超过 [`MAX_TEX_SIDE`] 就等比缩回来，没超原样返回。
fn fit_side(w: u32, h: u32) -> (u32, u32) {
    let m = w.max(h);
    if m <= MAX_TEX_SIDE {
        return (w, h);
    }
    let k = MAX_TEX_SIDE as f32 / m as f32;
    (
        ((w as f32 * k).round() as u32).max(1),
        ((h as f32 * k).round() as u32).max(1),
    )
}

/// 读永乐宫那张壁画当引导页背景。
///
/// 2026-11-26 用户："既然做不了模糊，那干脆复用一下永乐宫那张图片如何？"
/// 跟牌桌用的是同一张，视觉上不打架。
fn load_mural(ctx: &egui::Context, art: &mut PanelArt) {
    // 用离线虚化过的那张（`mural_soft.jpg`：压暗 + 高斯模糊），
    // egui 自己不能模糊，就在烘资源的时候糊好 —— 用户要的就是这一层"虚"
    let path = std::path::PathBuf::from(crate::asset_root()).join("textures/mural_soft.jpg");
    let Ok(bytes) = std::fs::read(&path) else {
        warn!("引导背景：读不到 {}", path.display());
        return;
    };
    let Ok(img) = image::load_from_memory(&bytes) else {
        warn!("引导背景：解不开 {}", path.display());
        return;
    };
    let rgba = img.to_rgba8();
    // 背景是一层虚化过的图，缩到 2048 以内看不出来，但能躲开 egui 那个上限
    let (nw, nh) = fit_side(rgba.width(), rgba.height());
    let rgba = if (nw, nh) != (rgba.width(), rgba.height()) {
        image::imageops::resize(&rgba, nw, nh, image::imageops::FilterType::Triangle)
    } else {
        rgba
    };
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    art.tex = Some(ctx.load_texture("mural", color, egui::TextureOptions::LINEAR));
}

/// 铺满视口的 UV（等比裁切，不拉伸）。
fn cover_uv(tex: &egui::TextureHandle, view: egui::Rect) -> (egui::Rect, egui::Rect) {
    let img = tex.size_vec2();
    let img_aspect = img.x / img.y;
    let view_aspect = view.width() / view.height();
    let uv = if view_aspect > img_aspect {
        let frac = img_aspect / view_aspect;
        egui::Rect::from_min_max(
            egui::pos2(0.0, (1.0 - frac) / 2.0),
            egui::pos2(1.0, 1.0 - (1.0 - frac) / 2.0),
        )
    } else {
        let frac = view_aspect / img_aspect;
        egui::Rect::from_min_max(
            egui::pos2((1.0 - frac) / 2.0, 0.0),
            egui::pos2(1.0 - (1.0 - frac) / 2.0, 1.0),
        )
    };
    (view, uv)
}

/// 第一次拿到 egui 上下文时装字体、装壁画（上下文是相机建出来之后才有的）。
pub fn setup_fonts(mut contexts: EguiContexts, mut art: ResMut<PanelArt>, mut done: Local<bool>) {
    if *done {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    load_fonts(ctx);
    load_mural(ctx, &mut art);
    *done = true;
}

// 引导页版式里两个固定高度（逻辑点）。算纵向节奏要用到（见 `onboarding_ui`）。
const FIELD_H: f32 = 62.0;
const BUTTON_H: f32 = 54.0;

/// 三步引导：全屏、极简、一页一项。
///
/// 用户 2026-11-26 定的版式：**每页四个元素** —— 大标题、说明文字、输入框、按钮。
/// 左上「←」返回、右上「跳过」；返回也可以按 Esc。填完淡出进游戏。
pub fn onboarding_ui(
    time: Res<Time>,
    mut contexts: EguiContexts,
    mut entry: ResMut<Onboarding>,
    art: Res<PanelArt>,
) {
    if !entry.active {
        return;
    }
    let alpha = entry.fade();
    let closing = entry.is_closing();
    if closing {
        entry.tick_close(time.delta_secs());
    }
    entry.tick_anim(time.delta_secs());
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let step = entry.step.min(STEPS.len() - 1);
    let meta = STEPS[step];
    let view = ctx.input(|i| i.viewport_rect());
    // 近不透明的暖黑：底下的菜单还有字，靠透光藏不住 —— 这一层就是"模糊"的替身
    // （见 `dim` 的注释：真高斯模糊要在 3D 后处理里加一个 pass，这里先不值当）。
    let bg = egui::Color32::from_rgba_unmultiplied(8, 7, 6, intensity(130.0, alpha) as u8);
    let ink = egui::Color32::from_rgba_unmultiplied(240, 234, 216, intensity(255.0, alpha) as u8);
    let faint = egui::Color32::from_rgba_unmultiplied(206, 198, 180, intensity(235.0, alpha) as u8);

    let mut advance = false;
    let mut back = false;
    let mut skip = false;

    // 背景：壁画铺满 + 一层压暗。**必须用同一个 painter**：两个 LayerId
    // 谁盖谁看创建顺序，壁画会跑到压暗层上面去（踩过）。
    let wall = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("onboarding-bg"),
    ));
    if let Some(tex) = &art.tex {
        let (rect, uv) = cover_uv(tex, view);
        wall.image(
            tex.id(),
            rect,
            uv,
            egui::Color32::from_white_alpha(intensity(255.0, alpha) as u8),
        );
    }
    wall.rect_filled(view, 0.0, bg);

    // 翻页：新内容从一侧滑进来 + 淡入（0.26 秒，ease-out）
    let ease = 1.0 - (1.0 - entry.anim).powi(3);
    let dx = (1.0 - ease) * 46.0 * entry.slide;
    egui::Area::new(egui::Id::new("onboarding-root"))
        .fixed_pos(view.min + egui::vec2(dx, 0.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_min_size(view.size());
            ui.set_opacity(ease);
            let pad = 30.0;
            ui.add_space(pad);
            // 顶行：左上「←」返回、右上「跳过」。
            // 淡出中不再画、不再收（2026-11-26 检视 P0-4：那 0.5 秒里误点
            // 会再执行一次 skip/back，等于把刚填的东西又改一遍）
            if !closing {
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    if step > 0
                        && ui
                            .add(
                                egui::Button::new(egui::RichText::new("←").size(22.0).color(faint))
                                    .frame(false),
                            )
                            .clicked()
                    {
                        back = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(pad);
                        // 只改名字时没有「跳过」：跳过 = 用默认名，等于把玩家
                        // 存着的名字改成「王磊」（P0-4）。取消请按 Esc。
                        if !entry.name_only
                            && ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("跳过").size(17.0).color(faint),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                        {
                            skip = true;
                        }
                    });
                });
            }
            // 纵向节奏：1080 pt 高的视口上就是原来那套（顶部 0.22 屏、元素间 20/54/10/30）。
            // 窗口矮了就按比例收 —— **1366×768 的笔记本在 1.5 倍缩放下只有 512 pt 高**，
            // 不收的话 key 那两页多出来的第二行提示正好把「继续」顶出屏幕
            // （2026-12-02 检视：1024×790 上按钮已经整颗看不见了）。
            // 每个元素的实际占高（点）。**不是字号**：egui 的行高比字号大 ——
            // 标题字号 66 实占 90，说明 22 实占 30，提示 14 实占 20。
            // 2026-12-02 实测：按字号算会少估 34 pt，1366×768 上按钮正好被切掉。
            const TITLE_H: f32 = 90.0;
            const BODY_H: f32 = 30.0;
            const HINT_ROW_H: f32 = 20.0;
            let (fixed_h, gaps) = if closing {
                // 淡出中只剩标题和说明
                (TITLE_H + BODY_H, 20.0)
            } else {
                (
                    TITLE_H
                        + BODY_H
                        + FIELD_H
                        + crate::onboard::hint_rows(step) as f32 * HINT_ROW_H
                        + BUTTON_H,
                    20.0 + 54.0 + 10.0 + 30.0,
                )
            };
            // 元素之间还有 egui 自己的 item_spacing（默认 4 点 × 4 道缝）
            let fixed_h = fixed_h + 4.0 * 4.0;
            let avail = (view.height() - 80.0).max(1.0); // 顶行（返回 / 跳过）+ 上下留白 + 底部余量
            let s = ((avail - fixed_h) / gaps).clamp(0.2, 1.0);
            // 剩下的空白分给顶部。上限还是原来那个 0.22 屏 —— 大窗口上的观感不变，
            // 小窗口上它才会缩（原来这里是写死的 0.22 屏，那 113 pt 就是溢出的元凶）。
            let spare = (avail - fixed_h - gaps * s).max(0.0);
            ui.add_space((spare * 0.45).min(view.height() * 0.22));
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new(meta.title).size(66.0).color(ink));
                ui.add_space(20.0 * s);
                ui.label(egui::RichText::new(meta.body).size(22.0).color(faint));
                ui.add_space(54.0 * s);

                if !closing {
                    let width = 640.0_f32.min(view.width() * 0.6);
                    // 自己画一个框：不靠 egui 主题的深色描边（在近黑底上看不见）
                    let (field_rect, _) =
                        ui.allocate_exact_size(egui::vec2(width, FIELD_H), egui::Sense::hover());
                    ui.painter().rect_filled(
                        field_rect,
                        4.0,
                        egui::Color32::from_rgba_unmultiplied(
                            0,
                            0,
                            0,
                            intensity(200.0, alpha) as u8,
                        ),
                    );
                    ui.painter().rect_stroke(
                        field_rect,
                        4.0,
                        egui::Stroke::new(
                            1.0,
                            egui::Color32::from_rgba_unmultiplied(
                                210,
                                174,
                                110,
                                intensity(250.0, alpha) as u8,
                            ),
                        ),
                        egui::StrokeKind::Inside,
                    );
                    let te = ui.put(
                        field_rect.shrink(2.0),
                        egui::TextEdit::singleline(entry.field_at(step))
                            .hint_text(egui::RichText::new(meta.hint_text).color(faint))
                            .font(egui::FontId::proportional(28.0))
                            .horizontal_align(egui::Align::Center)
                            .margin(egui::Vec2::new(16.0, 12.0)),
                    );
                    te.request_focus();
                    if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        advance = true;
                    }
                    // 操作提示（回车 / Ctrl+V）：key 那两页最要紧的一条，
                    // 以前定义了 `hint` 却从没画过（2026-11-26 检视 P2-11）
                    ui.add_space(10.0 * s);
                    ui.label(egui::RichText::new(meta.hint).size(14.0).color(faint));
                    if let Some(url) = meta.help {
                        // 单独一行、铜色：跟"回车 / Ctrl+V"那种纯提示分开，
                        // 读起来像"去哪儿问"，而不是"再按一个键"
                        ui.label(
                            egui::RichText::new(format!("没有 Key？浏览器打开 {url}"))
                                .size(14.0)
                                .color(egui::Color32::from_rgba_unmultiplied(
                                    201,
                                    166,
                                    104,
                                    intensity(235.0, alpha) as u8,
                                )),
                        );
                    }
                    ui.add_space(30.0 * s);
                    let label = if entry.name_only || step + 1 == STEPS.len() {
                        "完成"
                    } else {
                        "继续"
                    };
                    // 主按钮用铜色：跟牌桌那套（象牙 + 铜）一个色调，别的不加
                    let primary = egui::Button::new(
                        egui::RichText::new(label)
                            .size(22.0)
                            .color(egui::Color32::from_rgb(26, 20, 12)),
                    )
                    .fill(egui::Color32::from_rgb(201, 166, 104))
                    .stroke(egui::Stroke::new(
                        1.0,
                        egui::Color32::from_rgb(150, 120, 70),
                    ))
                    .corner_radius(3.0)
                    .min_size(egui::vec2(168.0, BUTTON_H));
                    if ui.add(primary).clicked() {
                        advance = true;
                    }
                }
            });
        });

    // 键盘：Esc 回上一步（返回不再占版面）
    if !closing && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        back = true;
    }
    if back {
        entry.back();
    } else if skip {
        entry.skip_step();
    } else if advance {
        entry.advance();
    }
}

/// 把一个 0..=255 的强度按淡出系数缩放成 f32（给 `from_black_alpha` 用）。
fn intensity(base: f32, alpha: f32) -> f32 {
    (base * alpha).clamp(0.0, 255.0)
}

#[cfg(test)]
mod tests {
    use super::fit_side;

    /// 2560 宽的那张壁画缩到 2048（等比），小图不动。
    #[test]
    fn 壁画超过上限就等比缩回来() {
        assert_eq!(fit_side(2560, 1390), (2048, 1112));
        assert_eq!(fit_side(1024, 768), (1024, 768));
        assert_eq!(fit_side(4096, 4096), (2048, 2048));
        assert_eq!(fit_side(2048, 512), (2048, 512), "正好等于上限不缩");
    }
}
