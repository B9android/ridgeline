//! M8 (operational dispatches): a marshal's orders ride to his units, arrive
//! late, can be taken, and tell the enemy what was planned when they are.

use rl_core::{V2, fxi};
use rl_sim::campaign::Path;
use rl_sim::{Arm, Command, Formation, Side, Sim, TICKS_PER_SEC, scenario};
use rl_world::{World, WorldParams};
use std::sync::{Arc, OnceLock};

fn world() -> Arc<World> {
    static W: OnceLock<Arc<World>> = OnceLock::new();
    W.get_or_init(|| Arc::new(World::generate(WorldParams { seed: 1809, size_m: 12_288, spacing_m: 16 }))).clone()
}

/// A campaign with a French unit at least 2 km from the French marshal.
fn far_unit(copies: u8) -> (Sim, u32, V2) {
    let mut sim = scenario::campaign(world(), [Path::Fire, Path::Guns], 1);
    let hq = sim.marshal_hq(Side::French);
    sim.campaign.as_mut().unwrap().marshals.clear(); // only our orders ride
    sim.enable_dispatches(copies);
    let at = hq + V2::new(fxi(2500), fxi(0));
    let bn = sim.add_unit(Side::French, Arm::Infantry, "Far away", at, V2::new(fxi(0), fxi(1)), Formation::Line, 6, 100);
    (sim, bn, hq)
}

#[test]
fn an_order_beyond_earshot_rides_and_arrives_late() {
    let (mut sim, bn, hq) = far_unit(1);
    let to = sim.bns[bn as usize].pos + V2::new(fxi(0), fxi(200));
    assert!(sim.marshal_order(Side::French, hq, Command::MoveTo { bn, to }));
    assert_eq!(sim.bns[bn as usize].dest, None, "not obeyed before the rider arrives");
    assert_eq!(sim.dispatch.riding.len(), 1);
    let t0 = sim.tick;
    // M9: a quiet step can cover a minute, so count the clock, not steps.
    while sim.dispatch.delivered[0] == 0 && sim.tick - t0 < 3600 * TICKS_PER_SEC as u64 {
        sim.step();
    }
    let ticks = sim.tick - t0;
    assert_eq!(sim.dispatch.delivered[0], 1);
    let mins = ticks as f64 / (60 * TICKS_PER_SEC) as f64;
    // 2.5 km at a courier's 5 m/s, slowed by the ground: about 8 to 20 minutes.
    assert!((7.0..25.0).contains(&mins), "{mins} minutes");
    assert!(sim.bns[bn as usize].dest.is_some() || sim.bns[bn as usize].pos.dist(to) < fxi(5), "obeyed on arrival");
}

#[test]
fn an_order_within_earshot_is_obeyed_at_once() {
    let (mut sim, _, hq) = far_unit(1);
    let near = sim.add_unit(Side::French, Arm::Infantry, "Near", hq + V2::new(fxi(100), fxi(0)), V2::new(fxi(0), fxi(1)), Formation::Line, 6, 100);
    let to = hq + V2::new(fxi(100), fxi(300));
    sim.marshal_order(Side::French, hq, Command::MoveTo { bn: near, to });
    assert_eq!(sim.bns[near as usize].dest, Some(to));
    assert!(sim.dispatch.riding.is_empty());
}

/// Mechanic 15: three copies by three lines; the first to arrive is obeyed
/// and the others are dropped.
#[test]
fn send_it_three_ways() {
    let (mut sim, bn, hq) = far_unit(3);
    let to = sim.bns[bn as usize].pos + V2::new(fxi(0), fxi(200));
    sim.marshal_order(Side::French, hq, Command::MoveTo { bn, to });
    assert_eq!(sim.dispatch.riding.len(), 3);
    for _ in 0..3600 * TICKS_PER_SEC {
        sim.step();
        if sim.dispatch.riding.is_empty() {
            break;
        }
    }
    assert_eq!(sim.dispatch.delivered[0], 1, "one order carried out, once");
    assert!(sim.dispatch.riding.is_empty(), "the other copies are dropped");
}

/// A rider who passes enemy horse is taken in most trials, and the captor
/// learns where the unit was being sent.
#[test]
fn a_rider_near_enemy_horse_is_taken_and_the_papers_read() {
    let mut taken = 0;
    for k in 0..10u64 {
        let (mut sim, bn, hq) = far_unit(1);
        sim.seed = 77 + k;
        sim.enable_dispatches(1);
        let mid = hq + (sim.bns[bn as usize].pos - hq).scale(rl_core::fx(1, 2));
        sim.add_unit(Side::Allied, Arm::Cavalry, "Cossacks", mid + V2::new(fxi(0), fxi(150)), V2::new(fxi(0), fxi(-1)), Formation::Line, 2, 100);
        let to = sim.bns[bn as usize].pos + V2::new(fxi(0), fxi(200));
        sim.marshal_order(Side::French, hq, Command::MoveTo { bn, to });
        for _ in 0..3600 * TICKS_PER_SEC {
            sim.step();
            if sim.dispatch.riding.is_empty() {
                break;
            }
        }
        if sim.dispatch.taken[0] > 0 {
            taken += 1;
            assert!(sim.belief[1].iter().any(|c| c.bn == bn && c.pos == to), "captured papers show where the unit was sent");
            assert_eq!(sim.bns[bn as usize].dest, None, "a taken order is never obeyed");
        }
    }
    assert!(taken >= 3, "taken in {taken} of 10");
}

#[test]
fn dispatches_replay_to_the_same_hash() {
    let run = || {
        let (mut sim, bn, hq) = far_unit(2);
        let to = sim.bns[bn as usize].pos + V2::new(fxi(0), fxi(200));
        sim.marshal_order(Side::French, hq, Command::MoveTo { bn, to });
        for _ in 0..600 * TICKS_PER_SEC {
            sim.step();
        }
        sim.hash()
    };
    assert_eq!(run(), run());
}
