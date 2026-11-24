//! 一局的生命周期：装进世界 / 保存 / 读盘 / 预载 / 离场。
//!
//! 为什么单列一个模块 —— 这里以前是"三份清单各写一遍"：
//!
//! | 来源 | 在哪 | 装了什么 |
//! |---|---|---|
//! | 新开一局 | `play::start_game` | 牌局 + 音效库 + 环境声 + 念牌音 + 混音(带设置) + 时钟 |
//! | 牌谱重放 | `play::start_game` 里的 `MJ3D_REPLAY` 分支 | 同上，但**混音是默认值** |
//! | 从存档继续 | `boot::install_session` | 同上，但**混音是默认值** |
//!
//! 三份清单一旦不一致，症状就是"玩着好好的，一换条路进来就 panic / 音量变成 100%"：
//! 2026-11-19 一天里踩了两次（缺 `SoundBank` 直接 panic；从存档继续丢音量设置）。
//! 现在只有 `install_game` 这一份清单，三条路都走它。
//!
//! 另一个职责是把"菜单 / 牌局"这条缝收在一处：`preload_saved_session`（进菜单先读盘）、
//! `enter_play`（进牌局）、`save_session` / `save_on_exit`（离场与关窗口写盘）。
//! 这四个函数就是主菜单与牌局之间**全部**的状态交接。

use bevy::prelude::*;

use crate::boot::{BootAssets, PendingDeal};
use crate::play::Table;
use crate::resume::Saved;

/// 进牌局时要不要**先拆掉旧局、重新开局**。
///
/// 主菜单里点「新开一局」或"没有遗留的局"时置 true；点「继续对局」保持 false，
/// 那就不拆、直接接着打（牌局的 `Table` 和各实体都还在）。
#[derive(Resource, Default)]
pub struct FreshGame(pub bool);

/// 刚离开牌局：主菜单据此演一遍**反向**的镜头过渡（从坐姿退到菜单机位）。
///
/// 跟 `FreshGame` / `PendingResume` 一起，这三样是菜单与牌局之间全部的状态交接 ——
/// 但它们属于"正在换幕"这件事，不属于菜单（过渡动画在 `menu`，事实在这里）。
#[derive(Resource, Default)]
pub struct CameFromPlay(pub bool);

/// 启动时读到的存档（有就说明上次是中途退出的，主菜单该显示"继续对局"）。
///
/// 注意这是 `Option<Res<PendingResume>>` 的"里面有东西没"要看 `.0`，
/// 资源本身从启动就一直在 —— 这里曾经把一个"永远 Some"当成"有存档"，
/// 于是空机器也显示「继续对局」（PLAN 44.15）。
#[derive(Resource, Default)]
pub struct PendingResume(pub Option<Saved>);

/// "桌面上现在有局" —— 只有 `session` 能置位/清掉。
///
/// 以前这件事是靠"`play::Table` 资源在不在"推出来的：`Table` 既是游戏状态，
/// 又兼职当"桌面是不是活的"。两个角色挤在一个东西上，判据就会写歪
/// （2026-11-19：坐在菜单里 AI 还在打牌，就是把"有局"当成了"在打牌"）。
///
/// 现在分开：`Table` 只放"这一局的牌与交互"，`Live` 只回答"桌上有局吗"。
/// 两者由 `install_game` 一起放进世界，由 `enter_play` 的"新开"分支一起撤掉。
#[derive(Resource)]
pub struct Live;

/// 启动时把 `resume.json` 读进内存（不装世界，装世界要等素材到齐）。
pub fn read_saved_at_startup(mut pending: ResMut<PendingResume>) {
    pending.0 = crate::resume::load();
    if pending.0.is_some() {
        info!("读到上次的中途存档，主菜单会显示「继续对局」");
    }
}

/// **本模块的核心**：把一局装进世界 —— 游戏状态加上它带的那一整套资源。
///
/// 三条来路（新开 / 重放 / 继续）都经过这里，所以"牌局需要什么资源"只有一份答案：
///
/// | 资源 | 谁用 | 缺了会怎样 |
/// |---|---|---|
/// | `Table` | 几乎所有牌局系统 | 什么都不跑 |
/// | `SoundBank` | `audio::*` | 没声音（`Option` 挡住，不 panic） |
/// | `Ambience` | `ambience::*` | **panic**（不是 `Option`） |
/// | `VoiceBank` | `audio::*` | 没念牌音 |
/// | `Mix` | 全部音量 | 音量回到默认（曾经从存档继续就丢设置） |
/// | `DelayedSfx` / `AudioClock` | 声音排队与节奏 | panic |
/// | `Prefs` / `SettingsFile` | 改设置要写盘 | panic |
pub fn install_game(
    commands: &mut Commands,
    server: &AssetServer,
    boot: &BootAssets,
    mut table: Table,
) {
    // 玩家在游戏里调过的设置优先于环境变量（环境变量只是默认值）
    let prefs = crate::settings::load();
    if let Some(ms) = prefs.ai_delay_ms {
        table.ai_base_ms = ms.clamp(0.0, 3000.0);
    }
    table.hint = prefs.hint.unwrap_or(crate::tuning::tuning().hint);
    // 混音只认设置文件，**不要**在这里 `init_resource::<Mix>()` 了：
    // 那样从存档继续 / 重放牌谱会拿默认值，玩家调好的音量白调
    let mix = crate::audio::Mix::from_prefs(&prefs);
    info!(
        "混音：牌声 {:.0}% · 念牌 {:.0}% · 环境声 {:.0}%",
        mix.sfx * 100.0,
        mix.voice * 100.0,
        mix.ambience * 100.0
    );
    commands.insert_resource(mix);
    commands.insert_resource(crate::driver::Prefs(prefs));
    commands.insert_resource(table);
    commands.insert_resource(Live);
    // 新的一局装进来，过渡时间轴必须是干净的：上一局可能停在"发牌/收桌"
    // 那一段上（比如在结算画面点了重开），不清就会把新局当成还在演旧的那段。
    commands.insert_resource(crate::flow::Flow::default());
    commands.init_resource::<crate::audio::DelayedSfx>();
    commands.init_resource::<crate::audio::AudioClock>();
    commands.insert_resource(crate::driver::SettingsFile(crate::settings::path()));
    // 牌搭子：说话的整套状态 + 预录台词库。放进这份清单的理由跟音量一样 ——
    // 三条来路都得有，漏一条就是"从存档继续之后没人说话了"。
    commands.insert_resource(boot.talk());
    commands.insert_resource(crate::talk::Speech::new(&prefs));
    // 麦克风：只在这句里开一次（放在"装一局"的清单里，三条来路都有）
    commands.insert_resource(crate::voice_in::Recorder::new());
    // 说话通道：同一时刻只许一个人开口（念牌音、短评、台词共用）
    commands.init_resource::<crate::audio::SpeechLane>();
    // 声音那几样：以前只在 `start_game` 里挂，从存档继续那条路漏了（一进牌局就 panic）
    commands.insert_resource(boot.sounds());
    commands.insert_resource(crate::ambience::Ambience::load(server));
    if let Some(voice) = boot.voice() {
        commands.insert_resource(voice);
    }
}

/// 牌局那一屏的 UI（动作栏、状态牌、听牌提示）。
///
/// 单独一个函数是因为**菜单里不该有它**：启动预载的局只装世界不装 UI，
/// 真正进牌局（`enter_play`）时再补。以前预载和进牌局混在一处，结果菜单里
/// 会浮着「碰/杠/胡/过」。
pub fn install_ui(commands: &mut Commands, boot: &BootAssets) {
    crate::ui::spawn_ui(commands, boot.font());
}

/// 把存档重放成 `Table`（不含资源）。
pub fn table_from_saved(saved: &Saved) -> Option<Table> {
    let game = match saved.record.replay() {
        Ok(game) => game,
        Err(err) => {
            warn!("存档重放失败：{err}");
            return None;
        }
    };
    // 指纹对不上说明引擎行为变过（存档是旧版本写的）：不拦，但要喊出来 ——
    // 不然用户看到的是"继续了，但手牌跟离开时不一样"
    if !saved.record.hash.is_empty() && game.state_hash() != saved.record.hash {
        warn!(
            "存档指纹不一致：记录 {} / 现在 {}（继续出来的牌可能跟离开时不同）",
            saved.record.hash,
            game.state_hash()
        );
    }
    info!(
        "从存档继续：{} 手，第 {} 局，种子 {}",
        saved.record.steps.len(),
        saved.round_no + 1,
        saved.record.seed
    );
    let mut table = Table::new(game, crate::tuning::tuning().autoplay, false);
    // 这一桌的规矩从牌谱里带回来（换局时照抄，别再去读环境变量）
    table.rule_key = crate::play::rule_key_of(&saved.record.rule);
    table.record = saved.record.clone();
    table.series.round_no = saved.round_no;
    table.series.zhuang_done = saved.zhuang_done;
    table.series.match_over = saved.match_over;
    table.series.carry = saved.carry;
    // 存档里那一局**已经打完**（结算画面上退出的）：继续时直接开下一局。
    //
    // 不这么做的话，玩家会在结算画面上被"继续"回同一局的结算，再退出、再继续 ——
    // 一直是同一局。一将打完（`match_over`）不走这条，那种情况 `save_session`
    // 直接把档清掉了。
    if !table.series.match_over && matches!(table.game.phase, majiang_core::engine::Phase::Ended) {
        info!("存档的那一局已经打完，继续时直接开下一局");
        crate::play::next_round(&mut table);
    }
    Some(table)
}

/// 进牌局这一步该做什么 —— 三种来路的判断本身是个纯函数，好测。
///
/// 这张表值得单独存在，因为它错过一次：`apply(Start)` 只看"内存里有没有 `Table`"，
/// 于是"关掉程序再进来、存档在磁盘上"被当成新开一局（PLAN 44.15）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnterAction {
    /// 内存里这一局还在（回菜单再继续）：什么都不建
    ResumeInMemory,
    /// 磁盘上有存档（刚启动 / 启动预载没跑成）：重放
    ResumeFromDisk,
    /// 新开一局
    Fresh,
}

/// 三个输入就是三个事实：`Table` 在不在、是不是点了「新开一局」、磁盘上有没有存档。
pub fn plan_enter(has_table: bool, fresh: bool, has_saved: bool) -> EnterAction {
    if has_table && !fresh {
        EnterAction::ResumeInMemory
    } else if !fresh && has_saved {
        EnterAction::ResumeFromDisk
    } else {
        EnterAction::Fresh
    }
}

/// 进牌局：有旧局就继续，没有（或点了新开）就建新的。
///
/// 三个分支，**每个分支只做自己该做的**：
/// 1. 内存里已经有局（回菜单再继续）：什么都不建，只在 UI 缺了时补上；
/// 2. 磁盘上有存档（刚启动）：重放 → 装世界 → 装 UI；
/// 3. 其余（新开一局）：先拆干净上一局，再开局。
///
/// `teardown` 只在第 3 种跑 —— 回菜单再点继续，桌面、牌、账都还留着。
#[allow(clippy::too_many_arguments)]
pub fn enter_play(
    mut fresh: ResMut<FreshGame>,
    table: Option<Res<Table>>,
    mut commands: Commands,
    server: Res<AssetServer>,
    assets: Option<Res<crate::scene::TileAssets>>,
    boot: Option<Res<BootAssets>>,
    choice: Res<crate::menu::MenuChoice>,
    mut pending: ResMut<PendingDeal>,
    debris: Query<Entity, Or<crate::play::RoundDebris>>,
    ui: Query<Entity, With<crate::ui::UiRoot>>,
    digits: Query<Entity, With<crate::settle::TotalDigit>>,
    mut totals: Option<ResMut<crate::settle::TotalsShown>>,
    mut plates: Query<&mut crate::mechanism::Plate>,
    mut resume: ResMut<PendingResume>,
) {
    // `MJ3D_AUTOSTART` / `MJ3D_FAST` 是"撤了加载屏就开局"的验收开关 —— 它跳过了菜单，
    // 也就跳过了"要不要继续"这一步。不强制新开的话，磁盘上任何一份旧档都会被
    // **悄悄接着打**：`MJ3D_SEED` / `MJ3D_DICE` 全部失效，截图和录像拍的是上一局的残局，
    // 而且看起来一切正常（日志里只有一行「从存档继续」）。验收要的是可复现的新局。
    let want_fresh = fresh.0 || crate::tuning::tuning().autostart;
    match plan_enter(table.is_some(), want_fresh, resume.0.is_some()) {
        // 1）继续：旧局还在（可能是启动时预载的），什么都不用建（镜头由 `enter_play_camera` 摆）
        EnterAction::ResumeInMemory => {
            fresh.0 = false;
            // **从菜单回到这局**：把菜单里改过的设置接上。
            //
            // 以前这条路直接 return —— 菜单里调完音量、难度、牌搭子，回到牌局一点变化都没有，
            // 得"新开一局"才生效（`Prefs` 是装局时快照的）。`sync_mix` / `sync_settings`
            // 盯着 `Prefs` 变没变，所以这里换一份就够。
            commands.insert_resource(crate::driver::Prefs(crate::settings::load()));
            if ui.is_empty()
                && let Some(boot) = boot.as_deref()
            {
                install_ui(&mut commands, boot);
            }
            return;
        }
        // 2）从磁盘继续
        EnterAction::ResumeFromDisk => {
            fresh.0 = false;
            if let Some(saved) = resume.0.take()
                && let Some(boot) = boot.as_deref()
                && let Some(table) = table_from_saved(&saved)
            {
                install_game(&mut commands, &server, boot, table);
                install_ui(&mut commands, boot);
                return;
            }
            // 存档读不出来：往下掉成新开一局（`Fresh` 分支会把桌面上剩下的一起收掉）
        }
        EnterAction::Fresh => {}
    }
    // 3）新开：先把上一局的东西收干净（含"桌上有局"这个标记）
    fresh.0 = false;
    commands.remove_resource::<Live>();
    let leftovers: Vec<Entity> = debris
        .iter()
        .chain(ui.iter())
        .chain(digits.iter())
        .collect();
    crate::play::teardown_entities(
        &mut commands,
        &leftovers,
        totals.as_deref_mut(),
        &mut plates,
    );
    let (Some(assets), Some(boot)) = (assets, boot) else {
        return;
    };
    let plan = crate::play::start_game(&mut commands, &assets, &server, &boot, choice.rule_key());
    pending.store(plan);
    install_ui(&mut commands, &boot);
}

/// 启动进主菜单时，磁盘上那一局**先读进桌面**。
///
/// 以前是"点「继续对局」才加载"：桌上是空的，镜头推过去才开始摆牌，
/// 用户看到的是"点了继续才开始读盘"。现在读盘发生在菜单建好的第一帧，
/// 菜单里那张桌子已经摆着上次的局面（`main.rs` 里那条"桌面画面"链负责摆）。
///
/// 失败（重放不认 / 素材没到）就把存档塞回去，`enter_play` 那条路还会再试一次。
pub fn preload_saved_session(
    mut commands: Commands,
    resume: Option<ResMut<PendingResume>>,
    table: Option<Res<Table>>,
    server: Res<AssetServer>,
    boot: Option<Res<BootAssets>>,
) {
    let Some(mut resume) = resume else {
        return;
    };
    if table.is_some() {
        return;
    }
    let Some(saved) = resume.0.clone() else {
        return;
    };
    resume.0 = None;
    let installed = boot
        .as_deref()
        .and_then(|boot| table_from_saved(&saved).map(|table| (boot, table)))
        .map(|(boot, table)| install_game(&mut commands, &server, boot, table))
        .is_some();
    if !installed {
        resume.0 = Some(saved);
    }
}

/// 把这一局写到磁盘（`resume.json`）。两条路都走它：
///
/// - `OnExit(Play)`：回主菜单（用户按 Esc 或者去点「退出」）；
/// - `AppExit`：直接关窗口 —— 这条路以前**不写盘**，用户"关掉窗口再开"就白打了。
///
/// 一将打完就不存，顺手把旧存档删掉：否则下次启动主菜单会冒出「继续对局」，
/// 点进去是一个已经打完的局。
pub fn save_session(table: Option<&Table>) {
    if table.is_some_and(|t| t.series.match_over) {
        crate::resume::clear();
        info!("一将打完，清掉中途存档");
        return;
    }
    let Some(table) = table.filter(|t| crate::resume::should_save(&t.game)) else {
        return;
    };
    let mut record = table.record.clone();
    record.hash = table.game.state_hash();
    let saved = Saved {
        record,
        round_no: table.series.round_no,
        zhuang_done: table.series.zhuang_done,
        carry: table.series.carry,
        match_over: table.series.match_over,
    };
    match crate::resume::save(&saved) {
        Some(path) => info!(
            "退出写盘：{}（{} 手）",
            path.display(),
            saved.record.steps.len()
        ),
        None => warn!("退出写盘失败（配置目录写不进去？）"),
    }
}

/// **点窗口右上角的 X** 时先写盘。
///
/// 为什么不只靠 `AppExit`：X 触发的是 `WindowCloseRequested`，Bevy 的
/// `despawn_windows` / `exit_on_all_closed` 也在同一帧里处理它，`AppExit` 往往在
/// `Last` 里我们那条 `save_on_exit` **之后**才发出来 —— 于是窗口一关，一个字节都没写。
/// （`MJ3D_QUIT_AT` 那条路是自己 `exit.write(AppExit)`，所以一直验得过，把这个坑盖住了。）
/// `WindowCloseRequested` 是在事件循环里、`Update` 之前就发出的，在这里存最稳。
pub fn save_on_window_close(
    mut closes: MessageReader<bevy::window::WindowCloseRequested>,
    table: Option<Res<Table>>,
) {
    if closes.read().count() == 0 {
        return;
    }
    if table.is_some() {
        info!("关窗口：先把这一局写到磁盘");
    }
    save_session(table.as_deref());
}

/// `AppExit` 一来就写盘。
///
/// 为什么不能只靠 `OnExit(Play)`：关窗口的时候状态机不跑 —— `AppExit` 是一帧里
/// 最后才被处理的，`OnExit` 永远等不到。用户实测："我退出游戏，然后再进入" ——
/// 他是点窗口的 X，那条路上以前一个字节都没写。
pub fn save_on_exit(mut exits: MessageReader<AppExit>, table: Option<Res<Table>>) {
    if !exits.read().any(|e| *e == AppExit::Success) {
        return;
    }
    if table.is_some() {
        info!("关程序：先把这一局写到磁盘");
    }
    save_session(table.as_deref());
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::boot::BootAssets;
    /// 自播一整局，把动作记成牌谱（跟 `replay` 的测试同一套打法）。
    fn 打完一局的牌谱(seed: u32) -> crate::replay::Record {
        use majiang_ai::{Difficulty, Persona, choose_claim, choose_turn_action};
        use majiang_core::engine::{Game, Pending, SeatSpec};
        use majiang_core::rules::Rules;
        let seats: Vec<SeatSpec> = crate::play::SEAT_NAMES
            .iter()
            .map(|n| SeatSpec::new(*n))
            .collect();
        let mut game = Game::new(Rules::shanxi(), seed, seats, 0);
        game.start();
        let mut record = crate::replay::Record::new(seed, 0, 0, "shanxi");
        let mut guard = 0;
        while let Some(pending) = game.pending.clone() {
            guard += 1;
            assert!(guard < 6000, "打不完");
            let seat = pending.acting_seat();
            let action = match pending {
                Pending::Turn { .. } => {
                    choose_turn_action(&game, seat, Persona::Laochen, Difficulty::Fox)
                }
                Pending::Claim { .. } => choose_claim(&game, seat, Persona::Laochen),
            };
            let forced = game.pending.as_ref().and_then(|p| p.forced()).is_some();
            game.act(seat, action).expect("动作合法");
            if !forced {
                record.push(seat, action);
            }
        }
        assert!(
            matches!(game.phase, majiang_core::engine::Phase::Ended),
            "这一局该打完了"
        );
        record.hash = game.state_hash();
        record
    }

    /// 打完的那一局也要存档 —— 不存的话，结算画面上退出，磁盘上留着**这一局中途**的
    /// 旧档，下次"继续"把你扔回同一局的中途，打完再退，还是那一份旧档。
    /// 用户："每次开局继续，都卡在同一局。"
    #[test]
    fn 打完的一局也要存() {
        let record = 打完一局的牌谱(2024);
        let game = record.replay().expect("重放");
        assert!(matches!(game.phase, majiang_core::engine::Phase::Ended));
        assert!(crate::resume::should_save(&game), "打完的一局必须还能存");
    }

    /// 从"已经打完"的存档继续：直接开下一局，不能把玩家扔回结算画面。
    #[test]
    fn 打完的存档继续时直接开下一局() {
        let saved = Saved {
            record: 打完一局的牌谱(2024),
            round_no: 1,
            zhuang_done: 0,
            carry: [0; 4],
            match_over: false,
        };
        let table = table_from_saved(&saved).expect("应该能继续");
        assert!(
            !matches!(table.game.phase, majiang_core::engine::Phase::Ended),
            "继续出来还在结算画面 —— 又卡回同一局了"
        );
        assert_eq!(table.series.round_no, 2, "局数该往前推一局");
        assert!(table.record.steps.is_empty(), "新的一局是从空牌谱开始的");
    }

    /// 三种来路的判断：8 种组合全钉住。
    ///
    /// 其中这一条是 2026-11-19 的真事故：关掉程序再进来时 `Table` 还没有、
    /// 磁盘上有存档 —— 必须"从磁盘继续"，不是"新开"。
    #[test]
    fn 进牌局该怎么走() {
        use EnterAction::*;
        // (有 Table, fresh, 有存档) -> 动作
        let table = [
            ((true, false, false), ResumeInMemory),
            ((true, false, true), ResumeInMemory),
            ((true, true, true), Fresh), // 点「新开一局」：拆掉重开
            ((true, true, false), Fresh),
            ((false, false, true), ResumeFromDisk), // ← 关程序再进来
            ((false, false, false), Fresh),         // 全新机器
            ((false, true, true), Fresh),           // 点「新开一局」但内存里本来没有
            ((false, true, false), Fresh),
        ];
        for ((has_table, fresh, has_saved), want) in table {
            assert_eq!(
                plan_enter(has_table, fresh, has_saved),
                want,
                "Table={has_table} fresh={fresh} 存档={has_saved}"
            );
        }
    }

    /// 无头 App：够跑"装一局"和"进/离牌局"这几步 —— 不要窗口、不要渲染。
    ///
    /// 这类测试以前一个都没有，于是"从存档继续缺资源直接 panic""预载后进牌局
    /// 不建 UI"这种错只能靠手跑截图发现（见 `docs/REVIEW-2026-11-19.md`）。
    fn test_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()));
        // 只挂了 AssetPlugin 的话，这些类型的句柄分配不出来（会 panic）。
        // 我们要的只是"资源装齐了没有"，不需要真的把素材加载完
        app.init_asset::<bevy::text::Font>();
        app.init_asset::<bevy::image::Image>();
        app.init_asset::<bevy::audio::AudioSource>();
        app.init_resource::<PendingResume>();
        app.init_resource::<FreshGame>();
        app.init_resource::<crate::menu::MenuChoice>();
        app.init_resource::<PendingDeal>();
        let boot = BootAssets::load(&app.world().resource::<AssetServer>().clone());
        app.insert_resource(boot);
        app
    }

    fn test_table() -> Table {
        let mut game = majiang_core::engine::Game::new(
            majiang_core::rules::Rules::shanxi(),
            1,
            crate::play::seats(),
            0,
        );
        game.start();
        Table::new(game, false, false)
    }

    fn count<C: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<C>>()
            .iter(world)
            .count()
    }

    fn install_only(
        mut commands: Commands,
        server: Res<AssetServer>,
        boot: Res<BootAssets>,
        table: Option<Res<Table>>,
    ) {
        // 装一次就够（测试里要能"拿掉 Live"看判据，别每帧又装回去）
        if table.is_some() {
            return;
        }
        crate::session::install_game(&mut commands, &server, &boot, test_table());
    }

    /// 装一局的清单：少一样运行时就会 panic 或者静悄悄地不对。
    ///
    /// 这条测试盯的是 2026-11-19 那两次事故：从存档继续缺 `SoundBank`/`Ambience`
    /// 一进牌局就 panic；重放/继续用 `init_resource::<Mix>()` 把玩家音量丢了。
    #[test]
    fn 装一局要带上全部资源() {
        let mut app = test_app();
        app.add_systems(Update, install_only);
        app.update();
        let world = app.world();
        assert!(world.get_resource::<Table>().is_some(), "缺牌局");
        assert!(world.get_resource::<Live>().is_some(), "缺桌上有局这个标记");
        assert!(
            world.get_resource::<crate::audio::SoundBank>().is_some(),
            "缺音效库"
        );
        assert!(
            world.get_resource::<crate::ambience::Ambience>().is_some(),
            "缺环境声（这个不是 Option，缺了直接 panic）"
        );
        assert!(
            world.get_resource::<crate::audio::Mix>().is_some(),
            "缺混音"
        );
        assert!(
            world.get_resource::<crate::driver::Prefs>().is_some(),
            "缺玩家设置"
        );
        assert!(
            world.get_resource::<crate::audio::AudioClock>().is_some(),
            "缺音频时钟"
        );
        assert!(
            world.get_resource::<crate::audio::DelayedSfx>().is_some(),
            "缺延迟音效队列"
        );
        assert!(
            world
                .get_resource::<crate::driver::SettingsFile>()
                .is_some(),
            "缺设置文件路径（改设置写不回去）"
        );
        // 装世界**不该**顺手建 UI：菜单里不该出现动作栏
        assert_eq!(count::<crate::ui::UiRoot>(&mut app), 0, "装世界时不该建 UI");
    }

    /// 预载 → 进牌局：世界只装一次、UI 在进牌局时补一次，重复进不叠加。
    #[test]
    fn 预载不建界面_进牌局才补界面() {
        let mut app = test_app();
        app.world_mut().resource_mut::<PendingResume>().0 = Some(crate::resume::Saved {
            record: crate::replay::Record::new(1, 0, 0, "shanxi"),
            round_no: 0,
            zhuang_done: 0,
            carry: [0; 4],
            match_over: false,
        });
        app.add_systems(Update, (preload_saved_session, enter_play).chain());
        app.update();
        assert!(
            app.world().get_resource::<Table>().is_some(),
            "有存档时预载就该把这一局装进世界"
        );
        assert_eq!(count::<crate::ui::UiRoot>(&mut app), 1, "进牌局要补上 UI");
        // 再来一次（回菜单再点继续）：世界和 UI 都不该长第二份
        app.update();
        assert_eq!(count::<crate::ui::UiRoot>(&mut app), 1, "UI 不该重复建");
    }

    /// 没有存档时预载什么都不做；`Live` 也就不该在。
    #[test]
    fn 没存档时预载不装世界() {
        let mut app = test_app();
        app.add_systems(Update, preload_saved_session);
        app.update();
        assert!(
            app.world().get_resource::<Table>().is_none(),
            "没存档不该装世界"
        );
    }

    /// 「有局」和「在打牌」是两件事：桌面那条链只看 `session::Live` 在不在。
    ///
    /// 这里用"挂一个探针系统 + `resource_exists::<Live>`"来测判据本身 ——
    /// 判据写错的话，菜单里那串"把牌摆出来"的系统就会该跑不跑 / 不该跑乱跑。
    #[derive(Resource, Default)]
    struct Hit(bool);

    fn probe(mut hit: ResMut<Hit>) {
        hit.0 = true;
    }

    #[test]
    fn 有局就看_live_在不在() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = test_app();
        app.init_resource::<Hit>();
        // 先手工装一局（一次性，绕开"每帧都装"的干扰）
        let _ = app.world_mut().run_system_once(install_only);
        assert!(
            app.world().get_resource::<Live>().is_some(),
            "装完该有 Live"
        );
        app.add_systems(
            Update,
            probe.run_if(bevy::ecs::schedule::common_conditions::resource_exists::<Live>),
        );
        app.update();
        assert!(app.world().resource::<Hit>().0, "有局时这条链该跑");
        // 拿掉"有局"：链就不该跑（`Table` 还在也一样 —— 判据是 `Live`）
        app.world_mut().remove_resource::<Live>();
        app.world_mut().resource_mut::<Hit>().0 = false;
        app.update();
        assert!(!app.world().resource::<Hit>().0, "没局时这条链不该跑");
    }
}
