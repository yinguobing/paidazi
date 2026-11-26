//! 用 egui 画两块"要打字"的界面：三步引导、改名字。
//!
//! 为什么换 egui（2026-11-26 用户："换 EGUI，现在根本没法使用"）：
//! 我们自己用 Bevy UI 画的输入框只能靠 `KeyboardInput` + winit 的 IME 事件，
//! 而这台机器（Ubuntu + GNOME + Wayland）**一条 `Ime` 事件都收不到**，中文名
//! 打不进去。egui 有完整的文本控件（选中、光标、输入法、剪贴板），
//! 由 `bevy_egui` 负责渲染和输入对接。
//!
//! 两块界面共用一套状态（`Onboarding` / `NameEntry`），这里只负责画和收字。

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use crate::menu::name::NameEntry;
use crate::onboard::{Onboarding, STEPS};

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

/// 第一次拿到 egui 上下文时装字体（上下文是相机建出来之后才有的）。
pub fn setup_fonts(mut contexts: EguiContexts, mut done: Local<bool>) {
    if *done {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    load_fonts(ctx);
    *done = true;
}

/// 整屏压暗（弹窗底下那层）。
fn dim(ctx: &egui::Context, id: &str) {
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new(id),
    ))
    .rect_filled(
        ctx.input(|i| i.viewport_rect()),
        0.0,
        egui::Color32::from_black_alpha(205),
    );
}

/// 画布：`egui::Window` 居中、无标题栏、不能拖。
fn card(title: &str) -> egui::Window<'static> {
    egui::Window::new(title)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .collapsible(false)
        .resizable(false)
        .movable(false)
        .title_bar(false)
}

/// 三步引导：全屏、极简、一页一项。
///
/// 2026-11-26 用户："重新设计三页内容，采用极简模式，全屏幕，说明文字只说用途，
/// 不说 Key 的获取方式。填写完成后渐入到游戏界面。"
///
/// 版式：左上「←」返回、右上「跳过」，中间一列（小圆点 → 大标题 → 一句用途 →
/// 输入框），底部一颗主按钮。背景几乎全黑，填写完淡出。
pub fn onboarding_ui(
    time: Res<Time>,
    mut contexts: EguiContexts,
    mut entry: ResMut<Onboarding>,
    mut dialog: ResMut<crate::name_dialog::NameDialog>,
) {
    if !entry.active {
        return;
    }
    let alpha = entry.fade();
    let closing = entry.is_closing();
    if closing {
        entry.tick_close(time.delta_secs());
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let step = entry.step.min(STEPS.len() - 1);
    let meta = STEPS[step];
    let view = ctx.input(|i| i.viewport_rect());
    let bg = egui::Color32::from_rgba_unmultiplied(10, 9, 7, intensity(252.0, alpha) as u8);
    let ink = egui::Color32::from_rgba_unmultiplied(240, 234, 216, intensity(255.0, alpha) as u8);
    let faint = egui::Color32::from_rgba_unmultiplied(170, 163, 148, intensity(210.0, alpha) as u8);

    let mut advance = false;
    let mut back = false;
    let mut skip = false;
    let mut want_system = false;

    egui::Area::new(egui::Id::new("onboarding-root"))
        .fixed_pos(view.min)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_min_size(view.size());
            ui.painter().rect_filled(ui.max_rect(), 0.0, bg);
            let pad = 28.0;
            ui.add_space(pad);
            // 顶行：左「返回」右「跳过」
            ui.horizontal(|ui| {
                ui.add_space(pad);
                if step > 0
                    && ui
                        .add(
                            egui::Button::new(egui::RichText::new("←").size(20.0).color(faint))
                                .frame(false),
                        )
                        .clicked()
                {
                    back = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(pad);
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("跳过").size(15.0).color(faint))
                                .frame(false),
                        )
                        .clicked()
                    {
                        skip = true;
                    }
                });
            });

            ui.add_space(view.height() * 0.17);
            ui.vertical_centered(|ui| {
                // 三个小圆点：当前那页亮一些
                ui.horizontal(|ui| {
                    let gap = 14.0;
                    let total = STEPS.len() as f32 * 10.0 + gap * (STEPS.len() as f32 - 1.0);
                    ui.add_space((ui.available_width() - total) / 2.0);
                    for i in 0..STEPS.len() {
                        let on = i == step;
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                        ui.painter().circle_filled(
                            rect.center(),
                            if on { 4.5 } else { 3.0 },
                            if on { ink } else { faint },
                        );
                        if i + 1 < STEPS.len() {
                            ui.add_space(gap);
                        }
                    }
                });
                ui.add_space(52.0);
                ui.label(egui::RichText::new(meta.title).size(48.0).color(ink));
                ui.add_space(12.0);
                ui.label(egui::RichText::new(meta.body).size(17.0).color(faint));
                ui.add_space(44.0);

                if !closing {
                    let width = 520.0_f32.min(view.width() * 0.55);
                    let te = ui.add_sized(
                        egui::vec2(width, 48.0),
                        egui::TextEdit::singleline(entry.field_at(step))
                            .hint_text(egui::RichText::new(meta.hint_text).color(faint))
                            .font(egui::TextStyle::Heading)
                            .horizontal_align(egui::Align::Center)
                            .margin(egui::Vec2::new(16.0, 10.0)),
                    );
                    te.request_focus();
                    if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        advance = true;
                    }
                    if matches!(meta.field, crate::onboard::Field::Name) {
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            let text = egui::RichText::new("输入法打不出中文？用系统输入框")
                                .size(12.0)
                                .color(faint);
                            let w = 210.0;
                            ui.add_space((ui.available_width() - w) / 2.0);
                            if ui
                                .add(egui::Button::new(text).frame(false).small())
                                .clicked()
                            {
                                want_system = true;
                            }
                        });
                    }
                    ui.add_space(34.0);
                    let label = if step + 1 == STEPS.len() {
                        "完成"
                    } else {
                        "继续"
                    };
                    let primary = egui::Button::new(egui::RichText::new(label).size(17.0))
                        .min_size(egui::vec2(132.0, 42.0));
                    if ui.add(primary).clicked() {
                        advance = true;
                    }
                }
            });
        });

    if want_system {
        dialog.open(&entry.name);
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

/// 改名字（设置页那一行 / 开局前）。
pub fn rename_ui(mut contexts: EguiContexts, mut entry: ResMut<NameEntry>) {
    if !entry.active {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    dim(ctx, "rename-dim");

    let mut ok = false;
    let mut cancel = false;
    let mut keep = false;
    card("rename").show(ctx, |ui| {
        ui.set_width(420.0);
        ui.heading(
            egui::RichText::new("你叫什么？")
                .size(22.0)
                .color(egui::Color32::from_rgb(230, 220, 190)),
        );
        ui.add_space(10.0);
        let te = ui.add(
            egui::TextEdit::singleline(&mut entry.text)
                .hint_text(crate::player::DEFAULT_NAME)
                .desired_width(f32::INFINITY)
                .margin(egui::Vec2::new(10.0, 10.0)),
        );
        te.request_focus();
        if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            ok = true;
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button("就叫这个").clicked() {
                ok = true;
            }
            if ui.button("算了").clicked() {
                cancel = true;
            }
            ui.label(
                egui::RichText::new("中文打不进去时可以直接粘贴")
                    .size(12.0)
                    .color(egui::Color32::from_gray(150)),
            );
        });
        keep = true;
    });
    let _ = keep;
    if ok {
        entry.confirm();
    } else if cancel {
        entry.cancel();
    }
}
