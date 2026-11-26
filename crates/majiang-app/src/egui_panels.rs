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

/// 三步引导：名字 → DeepSeek key → 百炼 key，一页一项。
pub fn onboarding_ui(
    mut contexts: EguiContexts,
    mut entry: ResMut<Onboarding>,
    mut dialog: ResMut<crate::name_dialog::NameDialog>,
) {
    if !entry.active {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let step = entry.step.min(STEPS.len() - 1);
    let meta = STEPS[step];

    // 暗背景：铺满整个视口，让底下的菜单退到后面去
    dim(ctx, "onboarding-dim");

    let mut advance = false;
    let mut back = false;
    let mut skip = false;
    let mut want_system = false;

    card("onboarding").show(ctx, |ui| {
        ui.set_width(520.0);
        ui.add_space(6.0);
        ui.heading(
            egui::RichText::new(meta.title)
                .size(22.0)
                .color(egui::Color32::from_rgb(230, 220, 190)),
        );
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(meta.body)
                .size(14.0)
                .color(egui::Color32::from_gray(190)),
        );
        ui.add_space(12.0);

        let field = entry.field_at(step);
        let te = ui.add(
            egui::TextEdit::singleline(field)
                .hint_text(meta.hint_text)
                .desired_width(f32::INFINITY)
                .font(egui::TextStyle::Monospace)
                .margin(egui::Vec2::new(10.0, 10.0)),
        );
        if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            advance = true;
        }

        // 名字那一步多给两条退路：系统输入框 / 粘贴
        if matches!(meta.field, crate::onboard::Field::Name) {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("用系统输入框").clicked() {
                    want_system = true;
                }
                if ui.button("粘贴").clicked()
                    && let Some(text) = ctx.input(|i| {
                        i.events.iter().find_map(|e| match e {
                            egui::Event::Paste(t) => Some(t.clone()),
                            _ => None,
                        })
                    })
                {
                    entry.name = text;
                }
                ui.label(
                    egui::RichText::new("中文打不进去时，用这两个")
                        .size(12.0)
                        .color(egui::Color32::from_gray(150)),
                );
            });
        }

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(step > 0, egui::Button::new("上一步"))
                .clicked()
            {
                back = true;
            }
            if ui.button("跳过这一步").clicked() {
                skip = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if step + 1 == STEPS.len() {
                    "完成"
                } else {
                    "下一步"
                };
                if ui.button(label).clicked() {
                    advance = true;
                }
            });
        });
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new(format!("{} / {}", step + 1, STEPS.len()))
                .size(12.0)
                .color(egui::Color32::from_gray(140)),
        );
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
