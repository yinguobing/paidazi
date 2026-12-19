//! 从 `menu.rs` 拆出来的部分（`use super::*` 拿类型和常量）。

use super::*;
use crate::menu::LampSway;

/// `MJ3D_TRACE` 里"上一次打过的命中框"的指纹：页码 / 焦点 / 条数 / 首条中心。
type LoggedKey = (u8, usize, usize, i32, i32);

/// 鼠标/键盘驱动菜单：悬停、点击、上下键、回车、Esc 返回。
///
/// 命中判定不用 picking 插件：拿 UI 的 `ComputedNode`（尺寸）和 `UiGlobalTransform`
/// （中心）自己算矩形，跟 3D 那套光线打平面的手感一致。
#[allow(clippy::too_many_arguments)]
/// 菜单那堆"要读也要写"的资源，捆成一个参数。
///
/// Bevy 的函数系统最多 16 个参数；`menu_input` 加上名字浮层正好越过这条线。
/// 捆成 `SystemParam` 之后，函数体里照旧用 `choice` / `settings` 这些名字
/// （见函数开头那段解构）。
#[derive(bevy::ecs::system::SystemParam)]
pub struct MenuCtx<'w> {
    pub choice: ResMut<'w, MenuChoice>,
    pub settings: ResMut<'w, MenuSettings>,
    pub leave: ResMut<'w, MenuLeave>,
    pub enter: ResMut<'w, MenuEnter>,
    pub saved: ResMut<'w, crate::session::PendingResume>,
    pub fresh: ResMut<'w, crate::session::FreshGame>,
}

// 参数多不是设计问题：菜单要读键、读鼠标、读光标下的条目，还要改八个资源。
// 已经为了 Bevy 的 16 个上限捆过一个 `MenuCtx`，剩下的只能这么摊着。
#[allow(clippy::too_many_arguments)]
pub fn menu_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    ctx: MenuCtx,
    mut nav: ResMut<MenuNav>,
    items: Query<(
        Entity,
        &ComputedNode,
        &UiGlobalTransform,
        &MenuItem,
        &Visibility,
        &Node,
    )>,
    mut next: ResMut<NextState<crate::AppState>>,
    mut exit: MessageWriter<AppExit>,
    session: Option<Res<crate::play::Table>>,
    mut lamp: ResMut<LampSway>,
    mut last_focus: Local<(u8, usize)>,
    mut last_logged: Local<Option<LoggedKey>>,
    mut onboarding: Option<ResMut<crate::onboard::Onboarding>>,
) {
    let MenuCtx {
        mut choice,
        mut settings,
        mut leave,
        enter,
        mut saved,
        mut fresh,
    } = ctx;
    // 过渡动画期间菜单不吃键鼠（2026-11-26 检视 P1-12）：
    // 离场 1.3 s 里还能按 ↓+Enter 钻进二级页、甚至打开引导，随后状态照切 Play，
    // 引导就盖在牌局上了，而它的 `replay` 只有菜单会取 —— 点"开始"的动作丢失。
    if leave.active || enter.active {
        return;
    }
    // 三步引导挡着的时候，菜单一概不响应（它在 OnEnter(Menu) 里弹出来）
    if let Some(o) = onboarding.as_deref()
        && o.active
    {
        return;
    }
    // 名字浮层优先：先看它有没有交回一个菜单动作，再看它是不是正挡着菜单。
    if let Some(act) = onboarding.as_mut().and_then(|o| o.replay.take()) {
        apply(
            act,
            &mut next,
            &mut exit,
            &mut nav,
            &mut choice,
            &mut settings,
            &mut leave,
            session.as_deref(),
            &mut saved,
            &mut fresh,
        );
        return;
    }
    // 桌上有局吗（内存里的，或磁盘上上次的存档）—— Esc 在首页要不要回牌局看它
    let has_session = session.is_some() || saved.0.is_some();

    // ---- 当前页的条目，按节点在屏幕上的位置从上到下排 ----
    //
    // 换算用**窗口自己的比例**（物理 → 逻辑），**不是** `ComputedNode::inverse_scale_factor`：
    // 后者还除了一遍 `UiScale`（界面按窗口宽度等比缩放，见 `display::sync_ui_scale`），
    // 用它算出来的矩形会整体缩到 1/1.5 处 —— 全屏时鼠标停在菜单左边的空白
    // 却能点中「退出」（用户 2026-11-23 报的）。
    let window_scale = windows
        .single()
        .map(|w| 1.0 / w.scale_factor())
        .unwrap_or(1.0);
    let mut rows: Vec<(f32, f32, Entity, MenuAct, Vec2, Vec2)> = Vec::new();
    for (entity, node, tf, item, vis, ui) in &items {
        // 隐藏的条目（没有遗留局时的"新开一局"）用 `Display::None` 藏，不是 `Visibility`。
        // 以前只判了 `Visibility`，于是输入这一侧的焦点下标比显示那一侧**多一项**：
        // 点第一项时 `nav.focus` 算出来还是旧值，松手后高亮就跳到"设置"（用户 2026-11-20 报的）。
        // 信息行（`Noop`：关于页的字体/壁画出处、规矩页的说明）不占焦点 ——
        // 它们点不出任何结果，占着焦点只会让上下键空转（2026-11-20）
        if item.page != nav.page
            || item.act == MenuAct::Noop
            || *vis == Visibility::Hidden
            || ui.display == Display::None
        {
            continue;
        }
        let center = tf.translation * window_scale;
        let size = node.size() * window_scale;
        rows.push((center.y, center.x, entity, item.act, center, size));
    }
    rows.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    // 命中框打到日志里（`MJ3D_TRACE`）：这类"鼠标和菜单对不上"的毛病，
    // 光看截图分不清是画错了还是算错了 —— 有这几个数就能跟像素位置直接对。
    let key = (
        nav.page,
        nav.focus,
        rows.len(),
        rows.first().map(|r| r.4.x as i32).unwrap_or(0),
        rows.first().map(|r| r.4.y as i32).unwrap_or(0),
    );
    if crate::tuning::tuning().trace && last_logged.as_ref() != Some(&key) {
        *last_logged = Some(key);
        for (_, _, _, act, center, size) in &rows {
            info!(
                "菜单命中框 {act:?}：中心 ({:.0}, {:.0}) 大小 {:.0}×{:.0}",
                center.x, center.y, size.x, size.y
            );
        }
    }

    // ---- 鼠标 ----
    let mut clicked: Option<MenuAct> = None;
    if let Ok(window) = windows.single()
        && let Some(cursor) = window.cursor_position()
    {
        // **光标真的动了，悬停才接管焦点**。用户报的"上下键没反应"就是这么来的：
        // 光标恰好停在某一项上，`focused_entity` 优先用 `hovered`，
        // 方向键改的 `focus` 永远显示不出来。
        //
        // 进菜单的第一帧（`last_cursor = None`）不算"动了"：光标可能是在牌局里
        // 拖过牌、位置没变，不该一开菜单就把记住的焦点抢走。
        let moved = match nav.last_cursor {
            Some(prev) => prev != cursor,
            None => false,
        };
        nav.last_cursor = Some(cursor);
        // 只在**打中**的时候改悬停，打不中（比如光标在菜单外面）就保持上一次 ——
        // 否则标记会跳回键盘焦点那一项，看着像在乱跳。
        for (i, (_, _, entity, act, center, size)) in rows.iter().enumerate() {
            if (cursor - *center).abs().cmple(*size / 2.0).all() {
                if moved && nav.hovered != Some(*entity) {
                    nav.hovered = Some(*entity);
                    // 键盘焦点跟着鼠标走：接着按 ↓ 是从这一项往下
                    nav.focus = i;
                }
                if mouse.just_pressed(MouseButton::Left) {
                    // 点中哪一项，焦点就落在哪一项 —— 不能只靠"光标动过"那一路
                    // （光标早就停在上面、直接点的情况下，`moved` 是 false）
                    nav.focus = i;
                    clicked = Some(*act);
                }
                break;
            }
        }
    }

    // ---- 键盘 ----
    let n = rows.len();
    // 焦点是跨次记忆的（Esc 回牌局再开菜单还在原来那一项），但条目会变
    // （没局时「新开一局」不出现）：越界就夹回当前页最后一条
    if n > 0 && nav.focus >= n {
        nav.focus = n - 1;
    }
    if n > 0 {
        let down = keys.just_pressed(KeyCode::ArrowDown);
        let up = keys.just_pressed(KeyCode::ArrowUp);
        if down || up {
            // 键盘接管：把悬停清掉，不然 `focused_entity` 还是看光标
            nav.hovered = None;
        }
        if down {
            nav.focus = (nav.focus + 1) % n;
        }
        if up {
            nav.focus = (nav.focus + n - 1) % n;
        }
        // ←/→ 直接改这一行的值（滑块行加/减一档，循环项 关→听牌→全部）
        let left = keys.just_pressed(KeyCode::ArrowLeft);
        let right = keys.just_pressed(KeyCode::ArrowRight);
        if (left || right) && clicked.is_none() {
            let act = rows[nav.focus.min(n - 1)].3;
            if crate::menu::is_adjustable(act) {
                adjust(act, if right { 1 } else { -1 }, &mut settings, &mut choice);
                nav.hovered = None;
            }
        }
        if keys.just_pressed(KeyCode::Enter) && clicked.is_none() {
            clicked = Some(rows[nav.focus.min(n - 1)].3);
        }
    }
    if keys.just_pressed(KeyCode::Escape) {
        if nav.page != 0 {
            // 二级/三级页：退回上一页
            clicked = Some(MenuAct::Back);
        } else if has_session {
            // 首页：跟「继续对局」同义 —— Esc 开菜单，再 Esc 回牌局（用户 2026-11-19 要的）
            clicked = Some(MenuAct::Start);
        }
    }

    // ---- 焦点挪了：顺手把灯带得微微一晃 ----
    //
    // 幅度比鼠标扫过小得多（0.1 m/s → 峰值约 0.6°）：这一屏"有人气"就够了，
    // 主角仍然是鼠标碰灯那一下。方向跟着上下走：往下选择 → 灯往镜头这边摆。
    let now_focus = (nav.page, nav.focus);
    if now_focus != *last_focus && last_focus.0 == now_focus.0 {
        let down = now_focus.1 > last_focus.1;
        lamp.nudge(Vec2::new(0.0, if down { 1.0 } else { -1.0 }), 0.10);
        if crate::tuning::tuning().trace {
            info!("菜单焦点 → {}（灯轻轻一碰）", now_focus.1);
        }
    }
    *last_focus = now_focus;

    // ---- 执行 ----
    if let Some(act) = clicked {
        // 设置页那一行「玩家名字」：回车打开输入框，改完留在菜单
        if matches!(act, MenuAct::RenameName) {
            if let Some(o) = onboarding.as_mut() {
                o.begin_name(None);
            }
            return;
        }
        // 「接口 Key」：从第一步（DeepSeek）开始补配，名字那页跳过
        if matches!(act, MenuAct::ConfigKeys) {
            if let Some(o) = onboarding.as_mut() {
                o.begin_keys();
            }
            return;
        }
        // 新开一局先问一句"你叫什么"（用户 2026-11-26）。继续对局不问 ——
        // 名字是建牌局之前的事，局已经在桌上了就不用再问。
        // 只在"还没名字"时才问：三步引导里已经填过的话，这里直接开。
        let fresh_start =
            matches!(act, MenuAct::NewGame) || (matches!(act, MenuAct::Start) && !has_session);
        // HarmonyOS first cut: no egui name panel, so never stop here.
        if !cfg!(target_env = "ohos")
            && fresh_start
            && crate::settings::player_name().is_none()
        {
            if let Some(o) = onboarding.as_mut() {
                o.begin_name(Some(act));
            }
            return;
        }
        apply(
            act,
            &mut next,
            &mut exit,
            &mut nav,
            &mut choice,
            &mut settings,
            &mut leave,
            session.as_deref(),
            &mut saved,
            &mut fresh,
        );
    }
}

/// 条目行的查询
type ItemQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static MenuItem,
        &'static UiGlobalTransform,
        &'static Visibility,
        &'static mut Node,
    ),
    (Without<MenuPageRoot>, Without<MenuRootBox>),
>;
/// 每页容器的查询
type PageQuery<'w, 's> = Query<
    'w,
    's,
    (&'static MenuPageRoot, &'static mut Node),
    (Without<MenuItem>, Without<MenuRootBox>),
>;
/// 行内零件的查询（Clippy：类型太长，拆别名）
type RowPartQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static MenuRowPart,
        &'static mut Text,
        &'static mut TextColor,
        &'static mut TextFont,
    ),
    Without<MenuTitle>,
>;
/// 刻度条填充的查询
type FillQuery<'w, 's> = Query<
    'w,
    's,
    (&'static MenuFill, &'static mut Node),
    (
        Without<MenuItem>,
        Without<MenuPageRoot>,
        Without<MenuRootBox>,
    ),
>;
/// 标题的查询
type TitleQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Text,
        &'static mut TextFont,
        &'static mut TextColor,
    ),
    (With<MenuTitle>, Without<MenuRowPart>, Without<MenuFooter>),
>;
/// 两条脚注（底部操作提示 / 规矩页的"Esc 返回"）合成一个查询：都是 `Text`，
/// 靠 `Has<MenuFooter>` 区分。合成一个是为了省参数 —— Bevy 的系统参数上限是 16。
type NoteQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut Text, &'static mut TextColor),
    (With<MenuFooter>, Without<MenuTitle>, Without<MenuRowPart>),
>;
/// 外框：按页切"底部对齐 / 顶端对齐"
type RootQuery<'w, 's> = Query<
    'w,
    's,
    &'static mut Node,
    (
        With<MenuRootBox>,
        Without<MenuItem>,
        Without<MenuPageRoot>,
        Without<MenuFill>,
    ),
>;

/// 装饰线跟着文字一起淡。单独一条系统：`sync_menu` 的参数已经到 Bevy 的上限。
pub fn fade_menu_deco(nav: Res<MenuNav>, mut deco: Query<(&MenuDeco, &mut BackgroundColor)>) {
    let k = nav.fade.clamp(0.0, 1.0);
    for (base, mut bg) in &mut deco {
        let want = bevy::color::Srgba::from(bg.0).with_alpha(base.0 * k);
        let want = Color::from(want);
        if bg.0 != want {
            bg.0 = want;
        }
    }
}

/// 把焦点/悬停画出来：目标行提亮、行首出 `›`，其余压暗；同时按页切显隐、刷新标题，
/// 设置页还要刷「刻度条 + 当前值」，规矩页要刷底部那行说明。
///
/// 行结构见 `menu::room::spawn_ui`：一行一个容器，容器里是若干 `MenuRowPart`
/// （设置页：`›` / 项目名 / 刻度条 / 当前值）。
#[allow(clippy::too_many_arguments)]
pub fn sync_menu(
    time: Res<Time>,
    nav: Res<MenuNav>,
    choice: Res<MenuChoice>,
    settings: Res<MenuSettings>,
    mut items: ItemQuery,
    mut parts: RowPartQuery,
    mut tracks: Query<(&MenuTrack, &mut BackgroundColor)>,
    mut fills: FillQuery,
    mut pages: PageQuery,
    mut title: TitleQuery,
    mut notes: NoteQuery,
    mut root: RootQuery,
    live: Option<Res<crate::session::Live>>,
    saved: Option<Res<crate::session::PendingResume>>,
    table: Option<Res<crate::play::Table>>,
    mut flash: Local<Flash>,
) {
    // 换页：`Display::None` 而不是 `Visibility::Hidden`（后者仍占布局）
    for (page, mut node) in &mut pages {
        let want = if page.0 == nav.page {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != want {
            node.display = want;
        }
    }

    // 有会话 = 内存里这一局还在，或者磁盘上有上次的中途存档。
    // **`saved` 是 `Option<Res<..>>`：资源一直在，里面是不是有存档得看 `.0`**
    let has_session = live.is_some() || saved.as_ref().is_some_and(|p| p.0.is_some());
    // 打到第几局：内存里那局优先，其次是磁盘上的存档
    let round_no = table.as_deref().map(|t| t.series.round_no).or_else(|| {
        saved
            .as_ref()
            .and_then(|p| p.0.as_ref().map(|s| s.round_no))
    });

    // 当前页的条目按屏幕 y 排一遍：`nav.focus` 就是这条序列的下标
    let mut rows: Vec<(f32, Entity, u8)> = Vec::new();
    for (entity, item, tf, vis, node) in &items {
        // 隐藏的条目（没有遗留局时的"新开一局"）不参与焦点序列
        if item.page == nav.page
            && item.act != MenuAct::Noop
            && *vis != Visibility::Hidden
            && node.display != Display::None
        {
            rows.push((tf.translation.y, entity, item.page));
        }
    }
    rows.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let focused_entity = match nav.hovered {
        Some(e) => Some(e),
        None => rows
            .get(nav.focus.min(rows.len().saturating_sub(1)))
            .map(|r| r.1),
    };

    // ---- 每一行：字面 / 值 / 是否该显示 ----
    let mut item_rows: Vec<(u8, u8, String, String, Option<f32>, bool)> = Vec::new();
    for (entity, item, _, _, mut node) in &mut items {
        // "新开一局"只在有遗留的局时出现（用户定的规则）
        let want_display = if item.page == 0 && item.act == MenuAct::NewGame && !has_session {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != want_display {
            node.display = want_display;
        }
        if item.page != nav.page {
            continue;
        }
        let focused = Some(entity) == focused_entity;
        let label = match item.act {
            // 首页第一项：有遗留的局就是「入座继续 · 第 N 局」
            //
            // 用"入座/换一桌"这种牌桌边的话，而不是"开始/继续对局"这种系统措辞
            // （用户 2026-11-20 给的例子）。
            MenuAct::Start => {
                if has_session {
                    match round_no {
                        Some(n) => format!("入座继续 · 第 {} 局", n + 1),
                        None => "入座继续".to_string(),
                    }
                } else {
                    "开局".to_string()
                }
            }
            _ => item.label.to_string(),
        };
        // 三级两页（规则 / 素材）是只读说明：内容行的字是算出来的，不是 `item.label`
        let label = match item.page {
            3 => rule_page_lines()
                .get(item.row as usize)
                .cloned()
                .unwrap_or_else(|| label.clone()),
            2 if item.row == 0 => format!("版本 {}", &crate::menu::version_label()[1..]),
            4 => credits_page_lines()
                .get(item.row as usize)
                .cloned()
                .unwrap_or_else(|| label.clone()),
            _ => label,
        };
        let (text, value, frac) = if crate::menu::is_settings_page(item.page) {
            (
                label,
                setting_value(item.act, &settings, choice.rule),
                setting_fraction(item.act, &settings),
            )
        } else {
            // 其它页：整行一句，焦点用「› … ‹」括起来
            let text = if focused {
                format!("› {label} ‹")
            } else {
                label
            };
            (text, String::new(), None)
        };
        item_rows.push((item.page, item.row, text, value, frac, focused));
    }

    // 刚改过值的那一行，铜色闪一下（0.35 s）—— 键盘上改完能立刻确认
    let now = time.elapsed_secs_f64();
    // 换页淡入：切页那一刻起 0.15 s 从 0 到 1（硬切太生硬）
    if flash.page != nav.page {
        flash.page = nav.page;
        flash.page_at = now;
    }
    let page_fade = (((now - flash.page_at) as f32) / 0.15).clamp(0.0, 1.0);
    let snapshot = (
        settings.inner.sfx_volume,
        settings.inner.voice_volume,
        settings.inner.ai_delay_ms,
        settings.inner.hint,
        nav.page,
    );
    if snapshot != flash.prev {
        flash.prev = snapshot;
        flash.until = now + 0.35;
    }
    let flashing = now < flash.until;

    for (page, row, text, value, frac, focused) in &item_rows {
        let copper = crate::menu::is_settings_page(*page) && flashing && *focused;
        for (part, mut t, mut color, mut font) in &mut parts {
            if part.page != *page || part.row != *row {
                continue;
            }
            let (want, want_color) = match part.kind {
                RowPart::Caret => (
                    if *focused {
                        "›".to_string()
                    } else {
                        String::new()
                    },
                    if *focused { BRASS } else { DIM },
                ),
                RowPart::Label => {
                    // 焦点行一律铜色 —— 不分页，选中状态只有一种语言
                    let c = if *focused { BRASS } else { DIM };
                    (text.clone(), c)
                }
                RowPart::Value => {
                    let c = if *focused {
                        if copper { BRASS } else { TEXT }
                    } else {
                        DIM
                    };
                    (value.clone(), c)
                }
            };
            if t.0 != want {
                t.0 = want;
            }
            // 字号层级：首页第一项最大（它是主轴），其它项小一号
            let want_px = if part.kind == RowPart::Label {
                match *page {
                    // 首页：主轴一项大，其余小一号
                    0 => {
                        if *row == 0 {
                            38.0
                        } else {
                            26.0
                        }
                    }
                    // 关于页：最后两行是素材出处（片尾字幕），再小一号
                    2 => {
                        if *row >= 4 {
                            18.0
                        } else {
                            22.0
                        }
                    }
                    _ => 0.0,
                }
            } else {
                0.0
            };
            if want_px > 0.0 && font.font_size != FontSize::Px(want_px) {
                font.font_size = FontSize::Px(want_px);
            }
            let a = want_color.alpha() * nav.fade.clamp(0.0, 1.0) * page_fade;
            let want_color = TextColor(want_color.with_alpha(a));
            if color.0 != want_color.0 {
                *color = want_color;
            }
        }
        // 刻度条：有条的行才有底槽；填充宽度按当前值
        for (track, mut bg) in &mut tracks {
            if track.page == *page && track.row == *row {
                let want = if frac.is_some() { 0.28 } else { 0.0 };
                let c = BRASS.with_alpha(want * nav.fade.clamp(0.0, 1.0));
                if bg.0 != c {
                    bg.0 = c;
                }
            }
        }
        for (fill, mut node) in &mut fills {
            if fill.page == *page && fill.row == *row {
                let pct = frac.unwrap_or(0.0).clamp(0.0, 1.0) * 100.0;
                let want = percent(pct);
                if node.width != want {
                    node.width = want;
                }
            }
        }
    }

    // 两条脚注：底部操作提示 / 规矩页的"Esc 返回"
    let footer_want = match nav.page {
        0 => "↑↓ 选择 · Enter 确认 · Esc 入座继续",
        // 设置页：页脚解释**光标停的那一项**（"节奏是什么""听牌提示在哪"这类问题
        // 光靠名字回答不了）。没有可解释的（比如停在「返回」）才退回按键提示。
        1 => {
            let acts: Vec<crate::menu::MenuAct> = crate::menu::page_items(1)
                .into_iter()
                .map(|(_, a)| a)
                .collect();
            match acts.get(nav.focus).copied() {
                Some(act) => crate::menu::setting_explain(act),
                None => "↑↓ 选择 · ←→ 调值 · Esc 返回",
            }
        }
        _ => "↑↓ 选择 · Enter 确认 · Esc 返回",
    };
    for (mut text, mut color) in &mut notes {
        if text.0 != footer_want {
            text.0 = footer_want.to_string();
        }
        // 页脚跟正文一起淡（离场时文字没了，它却还挂在那里）
        let want = Color::srgba(0.93, 0.90, 0.83, 0.34 * nav.fade.clamp(0.0, 1.0));
        if color.0 != want {
            color.0 = want;
        }
    }

    // 外框：首页底对齐（压在桌面亮区上），二级页**顶端对齐** —— 条目往下长，
    // 多几项也不会把标题往上顶（以后条目变多就靠这个）。
    if let Ok(mut node) = root.single_mut() {
        // 首页：贴底（压在桌面亮区上）；二级页：贴顶（条目往下长，多几项也不会顶到灯罩）
        //
        // 那个 33.5% 不是随手写的：吊灯灯罩在屏幕上的下沿量出来在 31.6%（1440 高、坐姿机位），
        // 再留 2% 的呼吸 —— 顶端对齐也不能把标题压到灯上（用户 2026-11-20：
        // "设置界面有点问题：挡住吊灯了"）。
        let (top, bottom) = if nav.page == 0 {
            (Val::Auto, percent(26.0))
        } else {
            (percent(33.5), Val::Auto)
        };
        if node.top != top {
            node.top = top;
        }
        if node.bottom != bottom {
            node.bottom = bottom;
        }
    }

    // 标题：首页大字「牌搭子」，二级/三级页是这一页的名字（小一号）
    let (want_text, want_px) = match nav.page {
        0 => ("牌搭子", TITLE_PX),
        1 => ("设置", 40.0),
        2 => ("关于", 40.0),
        3 => ("规则", 40.0),
        4 => ("素材", 40.0),
        5 => ("作者", 40.0),
        // 设置的分组页：标题就是组名（跟 `page_items(1)` 的行名一致）
        6 => ("我的", 40.0),
        7 => ("声音", 40.0),
        8 => ("牌局", 40.0),
        9 => ("显示", 40.0),
        _ => ("搭子", 40.0),
    };
    let title_alpha = nav.fade.clamp(0.0, 1.0) * page_fade;
    for (mut text, mut font, mut color) in &mut title {
        if text.0 != want_text {
            text.0 = want_text.to_string();
        }
        if font.font_size != FontSize::Px(want_px) {
            font.font_size = FontSize::Px(want_px);
        }
        let want = TEXT.with_alpha(TEXT.alpha() * title_alpha);
        if color.0 != want {
            color.0 = want;
        }
    }
}

/// 记上一次画出来的设置值，用来判断"刚刚改过"（闪铜色）
#[derive(Default)]
pub struct Flash {
    /// 上一次画的是哪一页 + 切到这一页的时刻（换页时淡入 0.15 s）
    page: u8,
    page_at: f64,
    prev: (
        Option<f32>,
        Option<f32>,
        Option<f32>,
        Option<crate::hint::Hint>,
        u8,
    ),
    until: f64,
}

/// 桌沿/名牌那些东西在主菜单里该收起来（还没开局）
pub fn sync_sideboard(
    state: Res<State<crate::AppState>>,
    mut boards: Query<&mut Visibility, With<crate::sideboard::SideBoard>>,
) {
    let want = if *state.get() == crate::AppState::Menu {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut vis in &mut boards {
        if *vis != want {
            *vis = want;
        }
    }
}

/// 现场手调：焦距 / 光圈 / 弥散圆 / 辉光 / 机位，全部有按键，读数在左上角。
///
/// | 键 | 作用 |
/// |---|---|
/// | `[` `]` | 对焦距离 ∓ 2 cm |
/// | `-` `=` | 光圈 f 值 ÷/× 1.15 |
/// | `;` `'` | 弥散圆上限 ∓ 2 px |
/// | `,` `.` | 辉光强度 ∓ 0.02 |
/// | `W` `S` `A` `D` `Q` `E` | 机位（前后 / 左右 / 高低） |
/// | `I` `K` `J` `L` | 看向哪里（前后 / 左右） |
/// | `R` | 回到默认 |
/// | `P` | 把当前值打印到日志 |
/// 有人在打字吗（名字输入框 / 三步引导）—— 打字的键不能再当快捷键用。
///
/// 用户 2026-11-26："设置里改名字时……似乎和摄像头调整按键冲突了"：
/// 菜单调机位的键是 `[` `]` `-` `=` `;` `'` `,` `.`，正打字的人一敲标点
/// 镜头就动了。
pub fn typing_now(onboarding: Res<crate::onboard::Onboarding>) -> bool {
    onboarding.active
}

#[allow(clippy::too_many_arguments)]
pub fn tune_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut tune: ResMut<MenuTune>,
    mut hud_state: ResMut<TuneHud>,
    mut hud_vis: Query<&mut Visibility, With<MenuHud>>,
    mut camera: Query<&mut Transform, With<crate::scene::MainCamera>>,
    mut dof: Query<&mut DepthOfField, With<crate::scene::MainCamera>>,
    mut bloom: Query<&mut Bloom, With<crate::scene::MainCamera>>,
    mut hud: Query<&mut Text, With<MenuHud>>,
    mut dirty: Local<bool>,
) {
    let step = |keys: &ButtonInput<KeyCode>, lo: KeyCode, hi: KeyCode, amount: f32| {
        let mut d = 0.0;
        if keys.pressed(lo) {
            d -= amount;
        }
        if keys.pressed(hi) {
            d += amount;
        }
        d
    };
    let mut changed = false;
    let df = step(&keys, KeyCode::BracketLeft, KeyCode::BracketRight, 0.02);
    let dn = step(&keys, KeyCode::Minus, KeyCode::Equal, 1.0);
    let dc = step(&keys, KeyCode::Semicolon, KeyCode::Quote, 2.0);
    let db = step(&keys, KeyCode::Comma, KeyCode::Period, 0.02);
    if df != 0.0 {
        tune.focal = (tune.focal + df).clamp(0.05, 4.0);
        changed = true;
    }
    if dn != 0.0 {
        tune.fstop = (tune.fstop * if dn > 0.0 { 1.15 } else { 1.0 / 1.15 }).clamp(0.5, 22.0);
        changed = true;
    }
    if dc != 0.0 {
        tune.coc = (tune.coc + dc).clamp(2.0, 80.0);
        changed = true;
    }
    if db != 0.0 {
        tune.bloom = (tune.bloom + db).clamp(0.0, 2.0);
        changed = true;
    }
    // 机位
    let mv = 0.01;
    let dx = step(&keys, KeyCode::KeyA, KeyCode::KeyD, mv);
    let dz = step(&keys, KeyCode::KeyW, KeyCode::KeyS, mv);
    let dy = step(&keys, KeyCode::KeyQ, KeyCode::KeyE, mv);
    if dx != 0.0 || dy != 0.0 || dz != 0.0 {
        tune.eye += Vec3::new(dx, dy, dz);
        changed = true;
    }
    // 看向
    let dlx = step(&keys, KeyCode::KeyJ, KeyCode::KeyL, mv * 2.0);
    let dlz = step(&keys, KeyCode::KeyI, KeyCode::KeyK, mv * 2.0);
    if dlx != 0.0 || dlz != 0.0 {
        tune.look += Vec3::new(dlx, 0.0, dlz);
        changed = true;
    }
    if keys.just_pressed(KeyCode::KeyR) {
        *tune = MenuTune::default();
        changed = true;
    }
    if keys.just_pressed(KeyCode::KeyT) {
        hud_state.shown = !hud_state.shown;
        if let Ok(mut v) = hud_vis.single_mut() {
            *v = if hud_state.shown {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
        info!(
            "手调读数：{}",
            if hud_state.shown { "显示" } else { "隐藏" }
        );
    }
    if keys.just_pressed(KeyCode::KeyP) || (changed && *dirty) {
        info!(
            "菜单参数 eye={:?} look={:?} focal={:.3} fstop={:.2} coc={:.1} bloom={:.2}",
            tune.eye, tune.look, tune.focal, tune.fstop, tune.coc, tune.bloom
        );
    }
    *dirty = changed;
    if changed {
        if let Ok(mut tf) = camera.single_mut() {
            *tf = Transform::from_translation(tune.eye).looking_at(tune.look, Vec3::Y);
        }
        if let Ok(mut d) = dof.single_mut() {
            d.focal_distance = tune.focal;
            d.aperture_f_stops = tune.fstop;
            d.max_circle_of_confusion_diameter = tune.coc;
        }
        if let Ok(mut b) = bloom.single_mut() {
            b.intensity = tune.bloom;
        }
    }
    if hud_state.shown
        && let Ok(mut text) = hud.single_mut()
    {
        let want = format!(
            "对焦 {:.2}  f/{:.1}  圈 {:.0}  辉光 {:.2}\n\
             [ ]  对焦    − =  光圈    ; '  圈    , .  辉光\n\
             WASD/QE 机位    IJKL 看向    R 复位    P 打印    T 收起",
            tune.focal, tune.fstop, tune.coc, tune.bloom
        );
        if text.0 != want {
            text.0 = want;
        }
    }
}

/// 右下角版本号：只在首页显示，透明度跟着页脚一起淡。
pub fn sync_version(
    nav: Res<MenuNav>,
    mut versions: Query<(&mut Visibility, &mut TextColor), With<crate::menu::MenuVersion>>,
) {
    let want = if nav.page == 0 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for (mut vis, mut color) in &mut versions {
        if *vis != want {
            *vis = want;
        }
        let a = 0.30 * nav.fade;
        if (color.0.alpha() - a).abs() > 1e-3 {
            color.0.set_alpha(a);
        }
    }
}

/// 「电脑难度」那一行的图标：跟着当前难度换，只有这一行显示。
///
/// 单独一个系统、不并进 `sync_menu`：那个系统的参数已经快到 Bevy 的 16 个上限了。
pub fn sync_difficulty_icon(
    assets: Option<Res<MenuAssets>>,
    settings: Res<MenuSettings>,
    nav: Res<MenuNav>,
    mut icons: Query<(&MenuRowIcon, &mut ImageNode, &mut Node)>,
) {
    let Some(assets) = assets else {
        return;
    };
    // 这一行在第 1 页的哪一条：按条目表查，别写死下标（上面加一行就错位）
    let Some(row) = page_items(1)
        .iter()
        .position(|(_, act)| *act == MenuAct::DifficultyCycle)
    else {
        return;
    };
    let d = settings.difficulty();
    let at = majiang_ai::Difficulty::ALL
        .iter()
        .position(|x| *x == d)
        .unwrap_or(1);
    for (icon, mut image, mut node) in &mut icons {
        if icon.page != 1 || icon.row as usize != row {
            if node.display != Display::None {
                node.display = Display::None;
            }
            continue;
        }
        if node.display != Display::Flex {
            node.display = Display::Flex;
        }
        image.image = assets.difficulty[at].clone();
        // 没聚焦时压暗一档（跟右栏读数的 DIM 一个道理：这一行没被选中）
        let tint = if nav.focus == row {
            Color::WHITE
        } else {
            Color::srgb(0.62, 0.60, 0.57)
        };
        if image.color != tint {
            image.color = tint;
        }
    }
}
