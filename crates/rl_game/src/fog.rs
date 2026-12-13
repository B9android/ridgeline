//! Fog of war for the player: what of the enemy is drawn.
//!
//! The player is the general. In the default command mode
//! ([`CommandMode::General`]) an enemy battalion is drawn only while the
//! general can see it himself, or while it is close to one of our own
//! battalions (the fight there shows). Everything else the player knows of
//! the enemy is headquarters' belief: the report markers the overlay and
//! the minimap draw, where each unit was when it was last reported.
//!
//! "With the staff" shows what any of our battalions sees now, with no
//! courier delay; "All-seeing" shows the whole field. The sight rule is the
//! sim's own ([`rl_sim::Sim::sees`]), so the player is never shown less, or
//! more, than the same men would report.
//!
//! This is client state only: the sim never reads it, so it changes no hash.

use crate::{
    GameSet, Launch, Origin,
    hud::settings::{CommandMode, Settings},
    input::PLAYER,
    sim_bridge::SimRes,
};
use bevy::prelude::*;
use rl_core::fxi;

/// An enemy this close to one of our battalions is drawn in any mode.
pub const CONTACT_M: i64 = 200;
/// How often the view is worked out, in sim ticks (one second).
const EVERY_TICKS: u64 = rl_sim::TICKS_PER_SEC as u64;

pub struct FogPlugin;

impl Plugin for FogPlugin {
    fn build(&self, app: &mut App) {
        // After input and with the sim step: the drawing systems in `Sync` read it.
        app.add_systems(Update, update.in_set(GameSet::Sim)).add_systems(Update, reported.in_set(GameSet::Present));
    }
}

/// The command mode in force: `--command` if given; otherwise screenshots,
/// benches and the training ground show the whole field.
pub fn mode(settings: Option<&Settings>, launch: Option<&Launch>, s: &SimRes) -> CommandMode {
    if let Some(m) = launch.and_then(|l| l.command) {
        return m;
    }
    let fixed = launch.is_some_and(|l| l.screenshot.is_some() || l.bench_frames > 0) || s.sim.training.is_some();
    if fixed { CommandMode::AllSeeing } else { settings.map_or(CommandMode::General, |s| s.command) }
}

/// Which battalions the player is shown in `mode`.
pub fn shown(sim: &rl_sim::Sim, mode: CommandMode) -> Vec<bool> {
    if mode == CommandMode::AllSeeing {
        return Vec::new();
    }
    let sight = sim.sight_range();
    let ours: Vec<_> = sim.bns.iter().filter(|b| b.side == PLAYER && b.alive > 0 && !b.aggregated).map(|b| b.pos).collect();
    let general = sim.officers.iter().find(|o| o.side == PLAYER).map_or_else(|| sim.hq_pos(PLAYER), |o| o.pos);
    sim.bns
        .iter()
        .map(|e| {
            if e.side == PLAYER {
                return true;
            }
            if e.alive == 0 {
                return false;
            }
            match mode {
                CommandMode::Staff => ours.iter().any(|&w| sim.sees(w, e, sight)),
                _ => sim.sees(general, e, sight) || ours.iter().any(|&w| sim.sees(w, e, fxi(CONTACT_M).min(sight))),
            }
        })
        .collect()
}

fn update(mut s: ResMut<SimRes>, settings: Option<Res<Settings>>, launch: Option<Res<Launch>>, mut last: Local<Option<(u64, CommandMode, usize)>>) {
    let mode = mode(settings.as_deref(), launch.as_deref(), &s);
    let key = (s.sim.tick / EVERY_TICKS, mode, s.sim.bns.len());
    if *last == Some(key) {
        return;
    }
    *last = Some(key);
    let fog = shown(&s.sim, mode);
    s.fog = fog;
    s.generals_eye = mode.instant_orders();
}

/// Where headquarters last heard the enemy was, for each reported unit the
/// player is not shown now: a ring on the ground, its size the reported
/// strength, fading as the report grows old. A formed body has an inner
/// ring; men reported routing have none.
fn reported(s: Res<SimRes>, origin: Res<Origin>, rig: Res<crate::camera::CamRig>, mut gizmos: Gizmos) {
    if s.fog.is_empty() {
        return;
    }
    let sim = &s.sim;
    let base = crate::overlay::srgb(crate::overlay::THEIRS);
    for c in &sim.belief[PLAYER.idx()] {
        if s.shown(c.bn) {
            continue;
        }
        let age = (sim.tick.saturating_sub(c.seen) as f32 / rl_sim::command::BELIEF_TICKS as f32).clamp(0.0, 1.0);
        let (x, y) = c.pos.to_f32();
        // Never smaller than a few pixels, however far the camera.
        let r = ((c.strength.max(50) as f32).sqrt() * 1.6).max(rig.dist * 0.012);
        let color = base.with_alpha(if c.routing { 0.4 } else { 0.9 } * (1.0 - age) + 0.1);
        let at = Vec2::new(x, y);
        crate::overlay::ground_arc(&mut gizmos, &sim.world, &origin, at, r, None, color);
        if !c.routing {
            // A formed body: a second, inner ring. Routing men: one faint ring.
            crate::overlay::ground_arc(&mut gizmos, &sim.world, &origin, at, r * 0.6, None, color.with_alpha(color.alpha() * 0.5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn duel() -> rl_sim::Sim {
        let world = std::sync::Arc::new(rl_world::World::generate(rl_world::WorldParams::default()));
        rl_sim::scenario::battle(world, false)
    }

    #[test]
    fn all_seeing_shows_everything_and_own_men_are_always_shown() {
        let sim = duel();
        assert!(shown(&sim, CommandMode::AllSeeing).is_empty());
        for mode in [CommandMode::General, CommandMode::Staff] {
            let fog = shown(&sim, mode);
            assert_eq!(fog.len(), sim.bns.len());
            for b in sim.bns.iter().filter(|b| b.side == PLAYER) {
                assert!(fog[b.id as usize]);
            }
        }
    }

    #[test]
    fn an_enemy_out_of_everyone_s_sight_is_hidden() {
        let mut sim = duel();
        // Put every enemy battalion far beyond sight of anyone of ours.
        let far = rl_core::V2::new(fxi(50_000), fxi(50_000));
        let enemy: Vec<u32> = sim.bns.iter().filter(|b| b.side != PLAYER).map(|b| b.id).collect();
        for &id in &enemy {
            sim.bns[id as usize].pos = far;
        }
        for mode in [CommandMode::General, CommandMode::Staff] {
            let fog = shown(&sim, mode);
            for &id in &enemy {
                assert!(!fog[id as usize], "{mode:?} shows a battalion no one can see");
            }
        }
    }
}
