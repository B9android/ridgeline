//! S2: army will, and battles that end the way the period's did.

use rl_sim::will::{self, Cause};
use rl_sim::{Formation, Side, scenario};
use rl_world::{World, WorldParams};
use std::sync::{Arc, OnceLock};

fn world() -> Arc<World> {
    static W: OnceLock<Arc<World>> = OnceLock::new();
    W.get_or_init(|| Arc::new(World::generate(WorldParams { seed: 1809, size_m: 6_144, spacing_m: 16 }))).clone()
}

/// A battery shelling a line that cannot reply: the battle begins with the
/// first shot, the line's will falls with its losses, and the battle is
/// decided against the line, at the latest at dusk.
#[test]
fn a_battle_starts_at_the_first_shot_and_ends_at_dusk_at_the_latest() {
    let mut sim = scenario::guns_vs(world(), 3, Formation::Line, 600);
    // Start ten minutes before dusk.
    sim.clock.start_s = will::dusk_s(169, 5068) - 10 * 60;
    assert!(sim.will.battle.is_none());
    let mut began = None;
    for _ in 0..20 * 60 * rl_sim::TICKS_PER_SEC {
        sim.step();
        if began.is_none() && sim.will.battle.is_some() {
            began = Some(sim.tick);
        }
        if !sim.will.history.is_empty() {
            break;
        }
    }
    assert!(began.is_some(), "the guns' first shot began a battle");
    let v = *sim.will.last().expect("decided within twenty minutes");
    assert_eq!(v.loser, Some(Side::French), "the line under fire leaves the field: {v:?}");
    assert!(v.will[0] < v.will[1]);
    if v.cause == Some(Cause::Nightfall) {
        let dusk_tick = 10 * 60 * rl_sim::TICKS_PER_SEC as u64;
        assert!(v.ended >= dusk_tick && v.ended <= dusk_tick + 8, "nightfall falls at dusk: {}", v.ended);
    }
}

/// Will is read from the field: losses and running men lower it.
#[test]
fn will_falls_with_losses_and_men_running() {
    let mut sim = scenario::guns_vs(world(), 5, Formation::Column, 500);
    let mut last = will::FULL;
    let mut fell = false;
    for _ in 0..8 * 60 * rl_sim::TICKS_PER_SEC {
        sim.step();
        if let Some(b) = &sim.will.battle {
            assert_eq!(b.will[1], will::FULL, "the battery loses nothing");
            fell |= b.will[0] < last;
            last = b.will[0];
        }
        if !sim.will.history.is_empty() {
            break;
        }
    }
    assert!(fell, "a column under round shot loses will");
}

/// Dusk comes later in summer and further north.
#[test]
fn dusk_moves_with_the_season() {
    assert!(will::dusk_s(172, 5068) > will::dusk_s(355, 5068) + 3 * 3600);
    assert!(will::dusk_s(172, 6000) > will::dusk_s(172, 4000));
}

/// S2: a duel is fought to a decision; a lull does not end it while the
/// armies are in contact.
#[test]
#[cfg_attr(not(feature = "slow-tests"), ignore = "slow tier, about a minute: run with cargo test-slow")]
fn a_doctrine_duel_reaches_a_verdict() {
    let w = world();
    let mut sim = scenario::doctrine_duel(w, 2, [rl_sim::campaign::Path::Fire, rl_sim::campaign::Path::Guns]);
    let winner = scenario::duel_verdict(&mut sim, 12 * 3600);
    let v = sim.will.last().expect("a verdict");
    assert!(v.cause.is_some(), "decided, not lapsed: {v:?}");
    assert_eq!(winner, v.winner());
}
