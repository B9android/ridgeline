//! M7: watch a save as a replay (`--replay file.save`).
//!
//! The save's scenario is rebuilt and its command log is fed back in at the
//! ticks it was given (`rl_sim::replay::Replay`), so the battle plays out
//! exactly as it was fought and reaches the saved state hash, which the
//! replay bar checks when it gets there. The camera is the usual free
//! camera; Space pauses and + / - change the speed as in a live game.
//!
//! Scrubbing: `[` and `]` jump five minutes back or forward (with Shift,
//! half an hour), Home goes to the start and End to the end of the save.
//! A keyframe is kept every five minutes as the replay plays, so a jump
//! back restores the nearest keyframe and plays forward from there.
//! Figures are drawn for every man the sim has, so a jump back never goes
//! past the raising of a regiment (or the forming of elites): it stops at
//! the first keyframe that has the same men.
//!
//! Orders cannot be given in a replay: the bridge does not step or command
//! the sim while one is loaded.

use crate::sim_bridge::SimRes;
use crate::{AppState, GameSet};
use bevy::prelude::*;
use rl_sim::TICKS_PER_SEC;
use rl_sim::replay::Replay;

pub struct ReplayPlugin;

impl Plugin for ReplayPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Battle), spawn_bar.run_if(resource_exists::<ReplayRes>))
            .add_systems(
                Update,
                (scrub_keys, play).chain().in_set(GameSet::Sim).run_if(resource_exists::<ReplayRes>).run_if(in_state(AppState::Battle)),
            )
            .add_systems(Update, update_bar.in_set(GameSet::Present).run_if(resource_exists::<ReplayRes>).run_if(in_state(AppState::Battle)));
    }
}

/// The replay being watched. Its `sim` field is kept empty-handed: the sim
/// itself lives in `SimRes` and is swapped in only while the replay steps.
#[derive(Resource)]
pub struct ReplayRes {
    pub replay: Replay,
    accum: f32,
    /// Result of the hash check at the end of the save, once reached.
    pub verdict: Option<bool>,
}

impl ReplayRes {
    pub fn new(replay: Replay) -> ReplayRes {
        ReplayRes { replay, accum: 0.0, verdict: None }
    }
}

/// Swap the replay's sim with the one being drawn, run `f`, swap back.
fn with_sim(s: &mut SimRes, r: &mut ReplayRes, f: impl FnOnce(&mut Replay)) {
    std::mem::swap(&mut s.sim, &mut r.replay.sim);
    f(&mut r.replay);
    std::mem::swap(&mut s.sim, &mut r.replay.sim);
}

/// Seek to `tick`, not going back past a change in the number of men.
fn seek(s: &mut SimRes, r: &mut ReplayRes, tick: u64) {
    let men = s.sim.soldiers.len();
    let tick = tick.min(r.replay.end);
    with_sim(s, r, |rep| {
        let mut t = tick;
        // Back past a raising: stop at the earliest keyframe with these men.
        while t < rep.sim.tick && !rep.keyframe_has_men(t, men) {
            t = (t / rep.every_ticks() + 1) * rep.every_ticks();
        }
        rep.seek(t.min(rep.end));
    });
    s.prev.clear();
    s.prev.extend_from_slice(&s.sim.soldiers.pos);
    r.accum = 0.0;
}

fn scrub_keys(keys: Res<ButtonInput<KeyCode>>, mut s: ResMut<SimRes>, mut r: ResMut<ReplayRes>) {
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let step = if shift { 30 * 60 } else { 5 * 60 } * TICKS_PER_SEC as u64;
    let now = s.sim.tick;
    let to = if keys.just_pressed(KeyCode::BracketLeft) {
        Some(now.saturating_sub(step))
    } else if keys.just_pressed(KeyCode::BracketRight) {
        Some(now + step)
    } else if keys.just_pressed(KeyCode::Home) {
        Some(0)
    } else if keys.just_pressed(KeyCode::End) {
        Some(r.replay.end)
    } else {
        None
    };
    if let Some(t) = to {
        seek(&mut *s, &mut *r, t);
    }
}

/// Play the replay at the chosen speed, like `step_sim` does a live game.
fn play(time: Res<Time>, mut s: ResMut<SimRes>, mut r: ResMut<ReplayRes>) {
    if r.replay.at_end() || s.paused {
        if r.verdict.is_none() && s.sim.tick >= r.replay.end {
            r.verdict = Some(s.sim.hash() == r.replay.end_hash);
            s.paused = true;
        }
        return;
    }
    let tick = 1.0 / TICKS_PER_SEC as f32;
    r.accum += time.delta_secs().min(0.1) * s.speed;
    let mut n = 0;
    while r.accum >= tick && n < 400 && s.sim.tick < r.replay.end {
        r.accum -= tick;
        n += 1;
    }
    if n == 0 {
        return;
    }
    {
        let st = &mut *s;
        st.prev.clear();
        st.prev.extend_from_slice(&st.sim.soldiers.pos);
    }
    with_sim(&mut *s, &mut *r, |rep| {
        // M9: a quiet step covers a minute; play by the clock, not by steps.
        let target = rep.sim.tick + n;
        while rep.sim.tick < target && rep.sim.tick < rep.end {
            rep.step();
        }
    });
    let dt = time.delta_secs().max(1e-3);
    s.effective = s.effective * 0.9 + 0.1 * (n as f32 * tick / dt);
}

#[derive(Component)]
struct Bar;

fn spawn_bar(mut commands: Commands) {
    commands.spawn((
        Bar,
        Text::new(""),
        TextFont { font_size: bevy::text::FontSize::Px(15.0), ..default() },
        TextColor(Color::srgb(0.17, 0.13, 0.08)),
        BackgroundColor(Color::srgba(0.93, 0.89, 0.79, 0.9)),
        Node { position_type: PositionType::Absolute, top: Val::Px(96.0), left: Val::Percent(26.0), padding: UiRect::axes(Val::Px(12.0), Val::Px(6.0)), ..default() },
    ));
}

fn clock(tick: u64, start_s: i64) -> String {
    let s = start_s + (tick / TICKS_PER_SEC as u64) as i64;
    let day = s / 86_400;
    let (h, m) = (s % 86_400 / 3600, s % 3600 / 60);
    if day > 0 { format!("day {} {h:02}:{m:02}", day + 1) } else { format!("{h:02}:{m:02}") }
}

fn update_bar(s: Res<SimRes>, r: Res<ReplayRes>, mut bar: Query<&mut Text, With<Bar>>) {
    let Ok(mut text) = bar.single_mut() else { return };
    let start = s.sim.clock.start_s;
    let check = match r.verdict {
        Some(true) => "  |  end reached: state hash matches the save".to_string(),
        Some(false) => "  |  end reached: STATE HASH DIFFERS from the save".to_string(),
        None => String::new(),
    };
    text.0 = format!(
        "REPLAY  {} of {}  |  [ ] five minutes, Shift half an hour, Home / End  |  {} keyframes{check}",
        clock(s.sim.tick, start),
        clock(r.replay.end, start),
        r.replay.keyframes()
    );
}
