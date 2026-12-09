//! M3: officer brains, couriers and belief.

use rl_core::{ONE, ZERO, fx, fxi};
use rl_sim::{Command, Directive, Formation, Intent, Side, scenario};
use rl_world::{World, WorldParams};
use std::sync::{Arc, OnceLock};

fn world() -> Arc<World> {
    static W: OnceLock<Arc<World>> = OnceLock::new();
    W.get_or_init(|| Arc::new(World::generate(WorldParams { seed: 1809, size_m: 6_144, spacing_m: 16 }))).clone()
}

/// An order to a battalion a kilometre from headquarters waits for a rider.
#[test]
fn distant_orders_wait_for_a_courier() {
    let mut sim = scenario::duel(world(), 1, Formation::Line, Formation::Line, 600, false);
    let far = sim.bns[0].pos - sim.bns[0].facing.scale(fxi(1000));
    sim.add_officer(Side::French, "HQ", far, vec![0], fx(5, 10), fx(5, 10), 0);
    let start = sim.bns[0].pos;
    let to = start + sim.bns[0].facing.perp().scale(fxi(200));
    sim.apply(Command::Send { side: Side::French, bn: 0, directive: Directive::Move(to) }).unwrap();
    assert_eq!(sim.couriers.len(), 1);
    // A rider at 5 m/s needs about 200 s (the officer also rides to his men).
    for _ in 0..60 * 4 {
        sim.step();
    }
    assert!(sim.bns[0].dest.is_none(), "order arrived after only a minute");
    for _ in 0..240 * 4 {
        sim.step();
    }
    assert_eq!(sim.delivered, 1);
    assert!(sim.bns[0].pos.dist(start) > fxi(20), "battalion never moved");
}

#[test]
fn orders_within_earshot_are_instant() {
    let mut sim = scenario::duel(world(), 1, Formation::Line, Formation::Line, 600, false);
    let near = sim.bns[0].pos - sim.bns[0].facing.scale(fxi(60));
    sim.add_officer(Side::French, "HQ", near, vec![0], fx(5, 10), fx(5, 10), 0);
    sim.apply(Command::Send { side: Side::French, bn: 0, directive: Directive::Form(Formation::Square) }).unwrap();
    assert!(sim.couriers.is_empty());
    assert!(sim.bns[0].changing.is_some());
}

/// Headquarters believes what reports have reached it, not the truth.
#[test]
fn belief_comes_from_reports() {
    let mut sim = scenario::duel(world(), 1, Formation::Line, Formation::Line, 600, false);
    assert!(sim.belief[0].is_empty());
    for _ in 0..20 * 4 {
        sim.step();
    }
    // 600 m on open ground in daylight: each side has seen the other.
    assert_eq!(sim.belief[0].len(), 1);
    assert_eq!(sim.belief[0][0].bn, 1);
    // The estimate is rounded and the position is as last reported.
    let c = sim.belief[0][0];
    assert_eq!(c.strength % 50, 0);
    assert!(c.seen <= sim.tick);
}

#[test]
fn reverse_slopes_hide_men() {
    let w = world();
    let (site, dir) = w.battle_site();
    let mut sim = scenario::duel(w.clone(), 1, Formation::Line, Formation::Line, 600, false);
    let behind = site + dir.scale(fxi(500));
    if sim.line_of_sight(site, behind) {
        return; // this island has no convenient crest; nothing to test
    }
    // Put both battalions either side of the crest.
    sim.bns[0].pos = site;
    sim.bns[1].pos = behind;
    let (f0, f1) = (sim.bns[0].first as usize, sim.bns[1].first as usize);
    for k in 0..600 {
        sim.soldiers.pos[f0 + k] = site;
        sim.soldiers.pos[f1 + k] = behind;
    }
    for _ in 0..20 * 4 {
        sim.step();
    }
    assert!(sim.belief[0].is_empty(), "saw through the hill");
}

/// The officer brain sees horse coming and forms square in time.
#[test]
fn an_officer_forms_square_when_he_sees_horse() {
    let mut held = 0;
    for seed in 0..20 {
        let mut sim = scenario::cavalry_vs(world(), seed, Formation::Line);
        let b = &sim.bns[0];
        let (pos, facing) = (b.pos, b.facing);
        let o = sim.add_officer(Side::French, "Col.", pos - facing.scale(fxi(40)), vec![0], fx(3, 10), fx(7, 10), 5);
        sim.apply(Command::SetIntent { officer: o, intent: Intent::Hold { at: pos, facing, dig: false } }).unwrap();
        if scenario::fight(&mut sim, 600) != Some(Side::Allied) {
            held += 1;
        }
    }
    // Without the officer a line caught in the flank holds in under 15%.
    assert!(held >= 14, "held in {held} of 20");
}

/// Exit criterion: a dug-in brigade holds against twice its number in most
/// seeds, and far more often than the same brigade in the open. Slow (about
/// a minute in release); run with `cargo test --release -- --ignored`.
#[test]
#[ignore]
fn dug_in_brigade_holds_against_twice_its_number() {
    let holds = |dug: bool| (0..20).filter(|&s| scenario::defenders_hold(&mut scenario::assault_on_works(world(), s, dug), 2400)).count();
    let (dug, open) = (holds(true), holds(false));
    assert!(dug >= 12, "dug in held {dug} of 20");
    assert!(dug >= open + 6, "dug in {dug} vs open {open}");
}

#[test]
fn command_replays_exactly() {
    let run = || {
        let mut sim = scenario::assault_on_works(world(), 4, true);
        for _ in 0..300 * 4 {
            sim.step();
        }
        sim.hash()
    };
    assert_eq!(run(), run());
    let _ = (ONE, ZERO);
}
