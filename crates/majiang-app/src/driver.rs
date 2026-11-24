//! AI 驱动：想多久、什么时候落子；以及现场调节奏的开关。

use bevy::prelude::*;

use majiang_ai::{Persona, choose_claim, choose_turn_action};
use majiang_core::engine::{Game, Pending, Phase};
use majiang_core::hand::evaluate_discard;
use majiang_core::tile::Tile;

use crate::audio::{AudioClock, Mix};
use crate::deal;
use crate::layout;
use crate::motion::anim_scale;
use crate::pacing;
use crate::play::Table;
use crate::tuning::tuning;

/// 设置文件路径（资源化是为了测试：测试指向临时文件，别动用户真配置）。
#[derive(Resource)]
pub struct SettingsFile(pub Option<std::path::PathBuf>);

/// 调一档 AI 思考时长（`slower` = 慢 100 ms，`faster` = 快 100 ms）。
///
/// 返回"真的变了没有"：已经到 0 或 3000 ms 就别再写盘、别再弹提示。
pub fn nudge_pace(table: &mut Table, slower: bool, faster: bool) -> bool {
    let step = if slower {
        100.0
    } else if faster {
        -100.0
    } else {
        return false;
    };
    let before = table.ai_base_ms;
    table.ai_base_ms = (table.ai_base_ms + step).clamp(0.0, 3000.0);
    if (table.ai_base_ms - before).abs() < 1.0 {
        return false;
    }
    table.toast = Some((format!("AI 思考 {:.2}s", table.ai_base_ms / 1000.0), 1.6));
    true
}

/// 游戏里调 AI 思考时长：`[` 慢一档、`]` 快一档（100 ms），按住会连发。
///
/// 为什么挂在游戏里而不是只留环境变量：环境变量对"给家里人玩"是不存在的。
/// 调完写进 `~/.config/majiang-3d/settings.conf`，下次启动还是这个数。
pub fn adjust_pace(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut table: ResMut<Table>,
    config: Option<Res<SettingsFile>>,
    mut prefs: ResMut<Prefs>,
    mut repeat: Local<f32>,
) {
    // toast 倒计时（调完那一行字自己消失）
    if let Some((_, left)) = &mut table.toast {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            table.toast = None;
        }
    }

    // `[` `]`：AI 的快慢（`-` `=` 让给音量了，见 `adjust_mix`）
    let slower = keys.pressed(KeyCode::BracketLeft);
    let faster = keys.pressed(KeyCode::BracketRight);
    let pressed_now =
        keys.just_pressed(KeyCode::BracketLeft) || keys.just_pressed(KeyCode::BracketRight);
    if !pressed_now {
        *repeat += time.delta_secs();
        if *repeat < 0.12 || (!slower && !faster) {
            return;
        }
        *repeat = 0.0;
    }
    if nudge_pace(&mut table, slower, faster) {
        let text = table
            .toast
            .as_ref()
            .map(|(t, _)| t.clone())
            .unwrap_or_default();
        info!("{text}");
        prefs.0.ai_delay_ms = Some(table.ai_base_ms);
        save_prefs(&prefs, config.as_deref());
    }
}

/// `Esc`：暂停/继续。暂停时 AI 不动、点击不响应，屏幕上压一层说明。
pub fn toggle_pause(
    keys: Res<ButtonInput<KeyCode>>,
    gate: Res<crate::flow::BoardGate>,
    mut next_state: ResMut<NextState<crate::AppState>>,
) {
    // **Esc = 回主菜单**（用户 2026-11-19 定的）。离开不会再拆局，
    // 桌面上这一局原样留着，主菜单里会变成「继续对局」。
    // 发牌/收桌/离场那一下不响应，免得手滑把刚发的牌打断。
    if keys.just_pressed(KeyCode::Escape) && gate.input {
        info!("Esc：回主菜单（这一局留着）");
        next_state.set(crate::AppState::Menu);
    }
    // 暂停功能去掉了：**Esc 回主菜单本身就是暂停** ——
    // 菜单状态里牌局系统整套不跑，回来还能接着打（会话保留）。
}

/// 玩家自己调出来的设置（启动时从磁盘读，改了就写回去）。
///
/// 为什么要有这个资源：调音量和调节奏都会写同一个文件，
/// 各自写自己那一项会把别的项抹掉（以前就只写 `ai_delay_ms`）。
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Prefs(pub crate::settings::Settings);

/// 写回磁盘。没有设置文件路径时按默认 XDG 位置存。
pub fn save_prefs(prefs: &Prefs, config: Option<&SettingsFile>) {
    match config.and_then(|c| c.0.clone()) {
        Some(p) => crate::settings::save_to(&p, &prefs.0),
        None => crate::settings::save(&prefs.0),
    }
}

/// `-` `=`：牌声大小；按住 Shift：念牌音大小；按住 Alt：环境声大小。`H`：听牌提示档位。
///
/// 音量、档位都存进 settings.conf —— 家里人不会去开终端敲环境变量。
pub fn adjust_mix(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut table: ResMut<Table>,
    mut mix: ResMut<Mix>,
    mut prefs: ResMut<Prefs>,
    config: Option<Res<SettingsFile>>,
    mut repeat: Local<f32>,
) {
    let voice = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let ambient = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    let down = keys.pressed(KeyCode::Minus);
    let up = keys.pressed(KeyCode::Equal);
    let pressed_now = keys.just_pressed(KeyCode::Minus) || keys.just_pressed(KeyCode::Equal);
    if down || up {
        if !pressed_now {
            *repeat += time.delta_secs();
            if *repeat < 0.12 {
                return;
            }
            *repeat = 0.0;
        }
        let step = if down { -0.05 } else { 0.05 };
        // 三档：平 = 牌声、Shift = 念牌、Alt = 环境声（`Shift` 已经给念牌了）
        let target = if voice {
            &mut mix.voice
        } else if ambient {
            &mut mix.ambience
        } else {
            &mut mix.sfx
        };
        *target = (*target + step).clamp(0.0, 1.5);
        if voice {
            prefs.0.voice_volume = Some(mix.voice);
        } else if ambient {
            prefs.0.ambience_volume = Some(mix.ambience);
        } else {
            prefs.0.sfx_volume = Some(mix.sfx);
        }
        table.toast = Some((
            format!(
                "牌声 {:.2} · 念牌 {:.2} · 环境 {:.2}",
                mix.sfx, mix.voice, mix.ambience
            ),
            1.6,
        ));
        save_prefs(&prefs, config.as_deref());
        return;
    }
    // `H`：切听牌提示档位（off → tenpai → full → off）
    if keys.just_pressed(KeyCode::KeyH) {
        table.hint = match table.hint {
            crate::hint::Hint::Off => crate::hint::Hint::Tenpai,
            crate::hint::Hint::Tenpai => crate::hint::Hint::Full,
            crate::hint::Hint::Full => crate::hint::Hint::Off,
        };
        let name = match table.hint {
            crate::hint::Hint::Off => "关",
            crate::hint::Hint::Tenpai => "报听后提示",
            crate::hint::Hint::Full => "悬停即提示",
        };
        table.toast = Some((format!("听牌提示：{name}"), 1.6));
        prefs.0.hint = Some(table.hint);
        save_prefs(&prefs, config.as_deref());
    }
}

fn persona_of(seat: usize) -> Persona {
    Persona::for_seat(seat)
}

/// AI 的回合：**先算好动作，再按动作类型等一会儿，到点才落下去**。
///
/// 为什么先算再等：等待时长要看"这个动作有多难"。人看一张没用的牌，
/// 瞥一眼就过（0.2 s）；要碰、要报听、要杠，才会顿一下。以前不管做什么
/// 都是同一个 450 ms 定时器，一局下来像节拍器 —— 这就是"像机器"的根源。
///
/// 等待的秒数由 `pacing::delay` 给：动作分档 × 性格手速 × 随机抖动 × 偶尔长考。
/// 全程确定性，同一局同一步的时长永远一样（截图和日志才对得上）。
pub fn ai_driver(
    time: Res<Time>,
    clock: Res<AudioClock>,
    mut table: ResMut<Table>,
    gate: Res<crate::flow::BoardGate>,
    // 难度：设置页里选的（`Settings.difficulty`）优先，没选过就用
    // `MJ3D_DIFFICULTY` / 默认的狐狸。以前这里写死 `Difficulty::Fox`，
    // 于是 AI 只有一档可玩。
    prefs: Res<Prefs>,
    // 牌搭子：决定完就把这句话发出去（提前 0.3~0.9 秒，见 `talk::predict`）。
    // `Option` 是因为有些测试只装 `Table`，不装说话的整套东西。
    mut speech: Option<ResMut<crate::talk::Speech>>,
    mut auto_wait: Local<f32>,
) {
    // `MJ3D_AUTOPLAY` 自播：一局打完停 2.5 秒就开下一局。
    //
    // 为什么要有：**跨局的账只有打多局才看得见**。用户 2026-11-18 报的
    // "我胡牌，为何扣我 5 分"是 `series.carry` 被算了两遍，只看一局
    // （累计还是 0）永远暴露不出来。停 2.5 秒是给 `MJ3D_SHOT_END` 留够帧数，
    // 截的还是这一局的结算画面。
    if table.autoplay && table.game.phase == Phase::Ended {
        *auto_wait += time.delta_secs();
        if *auto_wait > 2.5 {
            *auto_wait = 0.0;
            if !table.series.match_over {
                crate::play::next_round(&mut table);
            }
        }
        return;
    }
    *auto_wait = 0.0;
    let Some(pending) = table.game.pending.clone() else {
        return;
    };
    let seat = pending.acting_seat();
    // 门禁说现在不能动手（发牌/收桌）：等牌都落定了再动，
    // 不然一开局就看见有人把飞着的牌打出去
    if !gate.input {
        return;
    }
    // 玩家自己的回合/响应：等底部按钮，不替他做决定（autoplay 除外）。
    // 例外是报听之后：手牌锁死、只能打刚摸的那张，没有"决定"可做，
    // 让他自己一张一张点反而是负担 —— 这时候也走自动，跟 AI 一样有节奏。
    let forced = pending.forced().is_some();
    if seat == 0 && !table.autoplay && !forced {
        return;
    }

    let key = (seat, pending.kind_str(), table.game.log.len());
    if table.pace_key != Some(key) {
        // 新的一手：现在就把动作想好，再决定要想多久
        table.pace_key = Some(key);
        let persona = persona_of(seat);
        let action = match &pending {
            Pending::Turn { .. } => choose_turn_action(
                &table.game,
                seat,
                persona,
                prefs
                    .0
                    .difficulty
                    .unwrap_or_else(|| crate::tuning::tuning().difficulty),
            ),
            Pending::Claim { .. } => choose_claim(&table.game, seat, persona),
        };
        let kind = pacing::classify(&action, &pending);
        // 摸牌那一手要等牌先落到手上，不然会出现"牌还在半空就打出"
        let wait_draw = if layout::just_drew(&table.game) {
            tuning().draw_pause()
        } else {
            0.0
        };
        // **声音就是拍子。**
        //
        // 一手什么时候动，不看秒表，看桌上有没有人在说话：
        // 1. 上一句（牌名或台词）放完，再喘一口气（`pacing::BREATH`）
        // 2. 正在说话的是**自己**：等自己说完（谁也不能一边说话一边摸牌）
        // 3. 正在说话的是**别人**：让一句，最多 1.2 秒（听着，不抢话）
        // 4. 少数手会真的停一下想想（`pacing::hesitation`，报听/杠更常停）
        //
        // `MJ3D_FAST` / `MJ3D_AI_DELAY_MS=0` 下这一整套都关掉：验收要的是瞬发。
        let now = time.elapsed_secs();
        let base = table.ai_base_ms / 1000.0;
        let mut secs = 0.0;
        if !tuning().fast && base > 0.0 {
            secs = clock.remaining(now) + pacing::BREATH;
            if let Some(speech) = speech.as_deref() {
                let own = speech.seat_left(seat, now as f64);
                let busy = speech.busy_left(now as f64);
                // 方向二：自己有一句短评马上要说，就等它说完再打
                let queued = speech.queued_left(seat, now as f64) as f32;
                if queued > 0.0 {
                    secs = secs.max(queued + pacing::BREATH);
                }
                if busy > 0.0 {
                    // 自己在说自己就等完；别人说着，最多让 1.2 秒
                    let wait = if own > 0.0 {
                        own.min(3.0)
                    } else {
                        busy.min(1.2)
                    };
                    secs = secs.max(wait as f32 + pacing::BREATH);
                }
            }
            // 停顿不看随机数，看这一手到底有多难（决策分差）。
            // `None`（罕见：没有候选）时退回"停半拍"，别变成瞬发。
            let conf = majiang_ai::turn_confidence(
                &table.game,
                seat,
                persona,
                prefs
                    .0
                    .difficulty
                    .unwrap_or_else(|| crate::tuning::tuning().difficulty),
            )
            .unwrap_or(0.5);
            if tuning().trace {
                info!("座位 {seat} 决策分差 {conf:.2}（越大越果断）");
            }
            secs += pacing::hesitation_from_decision(base, kind, conf);
            secs = secs.max(pacing::min_think(kind));
        }
        if wait_draw > 0.0 && !tuning().fast {
            // 摸牌那一手：牌从墙上飞过来要一会儿，别在它还没落定时就打出去
            // （不然会看到"动画没了"——牌刚起飞就被下一次重建收掉）。
            //
            // 两处都要算对：
            // - 停顿不只是 `draw_pause`，还要等念牌音念完（`draw_wait` 取两者的大）；
            // - 飞行时长看距离，最远那张 `FLY_MAX`。
            // 以前写成 `draw_pause + FLY`，两个都偏小，实测能差出 0.23 s。
            let fly = deal::FLY_MAX * anim_scale();
            let wait = crate::audio::draw_wait(&clock, now) * anim_scale();
            secs = secs.max(wait + fly + 0.05);
        }
        table.pace_seq = table.pace_seq.wrapping_add(1);
        if tuning().trace {
            info!("座位 {seat} 想 {secs:.2}s（{kind:?}）{action:?}");
        }
        table.pace_action = Some(action);
        table.ai_timer = Timer::from_seconds(secs, TimerMode::Once);
        // **提前开口**：动作还没落地，但话已经可以开始写了。
        // 端到端实测 2.0~2.6 秒，这 0.3~0.9 秒的提前量是白捡的。
        if let Some(speech) = speech.as_deref_mut() {
            crate::talk::predict(
                speech,
                &table,
                seat,
                table.pace_action.as_ref().expect("刚放进去"),
                secs,
                time.elapsed_secs() as f64,
            );
        }
        return;
    }

    // **声音还没落定，这一手就不动。**
    //
    // 这是"语音时长决定出牌节奏"真正生效的地方：决策时看一次不够 ——
    // 一句话可能在决策之后才开始说（短评是在上一手出牌之后补的）。
    // 所以落子前再看一次：有人在说话，计时器先停，说完再走。
    //
    // 停的是"已经开始播的声音"，不是网络（网络那一段由 `talk::tick` 负责丢弃）。
    // `MJ3D_FAST` / 验收脚本下不等。
    if !tuning().fast
        && let Some(speech) = speech.as_deref()
    {
        let busy = speech.busy_left(time.elapsed_secs() as f64);
        if busy > 0.0 {
            return;
        }
    }

    // 用夹过的 delta 推进：切出去再切回来、或者某一帧卡了半秒，
    // 那一帧的 delta 会把"思考"整个吃掉 —— 看起来就是"AI 突然秒出一张"
    let dt = time.delta_secs();
    let dt = if dt > 0.25 {
        if tuning().trace {
            warn!("一帧 {dt:.2}s，AI 的思考时间按 0.25s 记");
        }
        0.25
    } else {
        dt
    };
    table.ai_timer.tick(std::time::Duration::from_secs_f32(dt));
    if !table.ai_timer.is_finished() {
        return;
    }
    let Some(action) = table.pace_action.take() else {
        return;
    };
    if tuning().trace {
        info!(
            "座位 {seat} 落子（设定 {:.2}s，实等 {:.2}s）",
            table.ai_timer.duration().as_secs_f32(),
            table.ai_timer.elapsed_secs(),
        );
    }
    match crate::play::apply_action(&mut table, seat, action) {
        Ok(()) => table.dirty = true,
        Err(err) => {
            // **引擎拒绝了 AI 的动作。**
            //
            // 以前这里只 warn 一句就完了：`pace_action` 已经 take 走，`pace_key`
            // 却还是"这一手"，于是下一帧认为"算过了"、`pace_action` 又是 `None`
            // —— 每帧直接 return，**整局永久停摆**，屏幕上什么都点不动，日志里
            // 只有一行 warn（太原立四那种"全剩立牌"的死局必现）。
            //
            // 现在：把决策缓存清掉（下一帧重新想），并且隔半秒再试 —— 不重算的话
            // 同一个局面会给出同一个非法动作，60 帧/秒地刷日志。同时弹一行字告诉
            // 玩家"卡住了"，而不是让他对着不动的桌子发呆。
            warn!("座位 {seat} 动作失败：{err}（重新决策）");
            table.pace_key = None;
            table.pace_action = None;
            table.ai_timer = Timer::from_seconds(0.5, TimerMode::Once);
            table.toast = Some((format!("电脑 {seat} 号动作被拒：{err}"), 3.0));
        }
    }
}

/// 能报听的话挑一张打出（有效张最多的那张）。
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn best_declare_tile(game: &Game, seat: usize) -> Option<Tile> {
    let opts = game.turn_options(seat);
    if !opts.declare {
        return None;
    }
    let p = &game.players[seat];
    let seen = game.seen_by();
    let win_opts = game.win_opts();
    let mut best: Option<(i32, Tile)> = None;
    for tile in &opts.declare_tiles {
        let ev = evaluate_discard(&p.hand, *tile, p.melds.len(), win_opts, Some(&seen), true);
        if best.is_none_or(|(u, _)| ev.ukeire > u) {
            best = Some((ev.ukeire, *tile));
        }
    }
    best.map(|(_, t)| t)
}
