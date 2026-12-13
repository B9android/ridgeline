//! Slice 1: the general on the field. He can be sent to a post, his
//! presence steadies men near him, and close to the enemy he can be hit.

use rl_core::{fx, fxi};
use rl_sim::{Command, Formation, Hurt, Side, scenario};
use rl_world::{World, WorldParams};
use std::sync::{Arc, OnceLock};

fn world() -> Arc<World> {
    static W: OnceLock<Arc<World>> = OnceLock::new();
    W.get_or_init(|| Arc::new(World::generate(WorldParams { seed: 1809, size_m: 6_144, spacing_m: 16 }))).clone()
}

fn run(sim: &mut rl_sim::Sim, secs: i64) {
    for _ in 0..secs * rl_sim::TICKS_PER_SEC {
        sim.step();
    }
}

/// Sent to a post, he rides there and stays; sent back, he rejoins his men.
#[test]
fn the_general_rides_to_his_post_and_back() {
    let mut sim = scenario::duel(world(), 1, Formation::Line, Formation::Line, 1200, false);
    let behind = sim.bns[0].pos - sim.bns[0].facing.scale(fxi(60));
    let g = sim.add_officer(Side::French, "Gen.", behind, vec![0], fx(5, 10), fx(5, 10), 0);
    let post = sim.bns[0].pos + sim.bns[0].facing.perp().scale(fxi(400));
    sim.apply_as(Side::French, Command::Ride { officer: g, to: Some(post) }).unwrap();
    run(&mut sim, 120);
    assert!(sim.officers[g as usize].pos.dist(post) < fxi(2), "he never reached his post");
    run(&mut sim, 60);
    assert!(sim.officers[g as usize].pos.dist(post) < fxi(2), "he left his post");
    sim.apply_as(Side::French, Command::Ride { officer: g, to: None }).unwrap();
    run(&mut sim, 180);
    assert!(sim.officers[g as usize].pos.dist(behind) < fxi(40), "he did not ride back behind his men");
    // The enemy can't send our general anywhere.
    assert!(sim.apply_as(Side::Allied, Command::Ride { officer: g, to: Some(post) }).is_err());
}

/// Two lines trade fire at 150 m. The French line with its general 150 m
/// behind it (out of danger, within presence) keeps more resolve than the
/// same line with its general a kilometre away.
#[test]
fn presence_steadies_the_line() {
    let resolve = |near: bool| {
        let mut sim = scenario::duel(world(), 3, Formation::Line, Formation::Line, 150, false);
        let back = if near { 150 } else { 1000 };
        let at = sim.bns[0].pos - sim.bns[0].facing.scale(fxi(back));
        let g = sim.add_officer(Side::French, "Gen.", at, vec![], fx(5, 10), fx(5, 10), 0);
        sim.apply(Command::Ride { officer: g, to: Some(at) }).unwrap();
        assert_eq!(sim.in_presence(Side::French, sim.bns[0].pos), near);
        run(&mut sim, 150);
        (sim.bns[0].resolve, sim.officers[g as usize].hurt)
    };
    let (with, hurt) = resolve(true);
    let (without, _) = resolve(false);
    assert_eq!(hurt, Hurt::Fit, "the general was out of danger");
    assert!(with > without, "resolve with the general near {with}, without {without}");
}

/// A general who stands among the enemy's lines is hit before long, and a
/// hurt general steadies no one.
#[test]
fn a_general_under_fire_is_hit() {
    let mut sim = scenario::duel(world(), 1, Formation::Line, Formation::Line, 600, false);
    let at = sim.bns[1].pos - sim.bns[1].facing.scale(fxi(-100));
    let g = sim.add_officer(Side::French, "Gen.", at, vec![0], fx(5, 10), fx(5, 10), 10);
    sim.apply(Command::Ride { officer: g, to: Some(at) }).unwrap();
    for _ in 0..3600 {
        run(&mut sim, 1);
        if sim.officers[g as usize].hurt != Hurt::Fit {
            break;
        }
    }
    let o = &sim.officers[g as usize];
    assert_ne!(o.hurt, Hurt::Fit, "an hour 100 m from the enemy and never hit");
    assert!(o.staff_s >= 20, "his staff should be slower without him");
    assert!(!sim.in_presence(Side::French, o.pos));
}
