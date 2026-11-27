//! 播出：起播、收掉、字幕、让路。

use super::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn play(
    commands: &mut Commands,
    speech: &mut Speech,
    ambience: &mut Option<ResMut<crate::ambience::Ambience>>,
    handle: Handle<AudioSource>,
    volume: f32,
    seat: usize,
    id: u32,
    prio: u8,
    now: f64,
    seconds: Option<f32>,
    lane: &mut Option<ResMut<crate::audio::SpeechLane>>,
    subtitle: Option<&str>,
) {
    if let Some(p) = &speech.playing {
        if prio <= p.prio {
            info!("让 #{id}  「{}」上一句还在说", subtitle.unwrap_or(""));
            return;
        }
        kill(commands, p.entity);
        speech.playing = None;
    }
    let secs = seconds.unwrap_or(2.0);
    let entity = commands
        .spawn((
            AudioPlayer::new(handle),
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(volume)),
            TalkVoice,
        ))
        .id();
    speech.playing = Some(Playing {
        entity,
        since: now,
        until: now + secs as f64,
        prio,
    });
    let end = now + secs as f64;
    speech.last_line_end = speech.last_line_end.max(end);
    if let Some(l) = lane.as_deref_mut() {
        l.claim(end);
    }
    if let Some(t) = subtitle
        && !t.is_empty()
    {
        let who = crate::play::SEAT_NAMES.get(seat).copied().unwrap_or("他");
        // 记账放在**这里**：正常路径和排队路径（开局/结算）都要写
        // （2026-11-26 检视 P1-3：以前排队播的那几句，另外两家"没听见"）
        speech.recent.push_back(t.to_string());
        while speech.recent.len() > 5 {
            speech.recent.pop_front();
        }
        let heard = format!("{who}：{t}");
        for other in speech.talking.clone() {
            if other == seat {
                continue;
            }
            let h = &mut speech.histories[other];
            h.push(Turn::named(who, heard.clone()));
            if h.len() > 400 {
                let cut = h.len() - 400;
                h.drain(0..cut);
            }
        }
        speech.subtitle = Some((format!("{who}：{t}"), end + 0.3));
    }
    if let Some(amb) = ambience.as_deref_mut() {
        amb.note_voice((now as f32) + secs);
    }
}

/// 收掉一句声音，**允许它已经不在了**。
pub(crate) fn kill(commands: &mut Commands, entity: Entity) {
    if let Ok(mut cmd) = commands.get_entity(entity) {
        cmd.despawn();
    }
}

/// 正在播的一句。
#[derive(Component)]
pub(crate) struct TalkVoice;

/// 解说说话的时候，念牌音让一让（45%）。
pub(crate) fn duck(
    time: Res<Time>,
    speech: Res<Speech>,
    mix: Res<Mix>,
    mut lines: Query<&mut AudioSink, With<VoiceLine>>,
) {
    let now = time.elapsed_secs() as f64;
    let busy = speech.playing.as_ref().is_some_and(|p| now < p.until);
    let target = if busy { 0.45 } else { 1.0 };
    for mut sink in &mut lines {
        let want = Volume::Linear(mix.voice * target);
        if (sink.volume().to_linear() - want.to_linear()).abs() > 0.01 {
            sink.set_volume(want);
        }
    }
}
