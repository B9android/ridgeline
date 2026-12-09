use rl_core::{V2, fxi};
use rl_rules::WorkKind;
use rl_sim::{Command, Formation, Rejection, Side, Sim, scenario};
use rl_world::{World, WorldParams};
use std::sync::Arc;

fn world() -> Arc<World> {
    Arc::new(World::generate(WorldParams { seed: 1809, size_m: 6_144, spacing_m: 16 }))
}

fn run(w: Arc<World>, ticks: u64) -> Sim {
    let mut sim = scenario::skeleton(w);
    for t in 0..ticks {
        if t == 200 {
            sim.apply(Command::SetFormation { bn: 0, formation: Formation::Square }).unwrap();
        }
        if t == 500 {
            let p = sim.bns[1].pos + V2::from_int(40, -30);
            sim.apply(Command::MoveTo { bn: 1, to: p }).unwrap();
        }
        sim.step();
    }
    sim
}

#[test]
fn twin_runs_hash_equal() {
    let w = world();
    assert_eq!(run(w.clone(), 1200).hash(), run(w, 1200).hash());
}

#[test]
fn replay_from_log_matches() {
    let w = world();
    let live = run(w.clone(), 1200);
    let again = Sim::replay(scenario::skeleton(w), &live.log, 1200);
    assert_eq!(live.hash(), again.hash());
}

#[test]
fn different_seed_differs() {
    let a = run(world(), 100).hash();
    let w2 = Arc::new(World::generate(WorldParams { seed: 1810, size_m: 6_144, spacing_m: 16 }));
    assert_ne!(a, run(w2, 100).hash());
}

#[test]
fn french_column_advances() {
    let mut sim = scenario::skeleton(world());
    let start = sim.bns[1].pos;
    for _ in 0..(4 * 120) {
        sim.step();
    }
    let moved: f64 = sim.bns[1].pos.dist(start).to_num();
    assert!(moved > 40.0 && moved < 200.0, "moved {moved} m");
    let b = &sim.bns[1];
    let far = (b.first..b.first + b.men).filter(|&k| sim.soldiers.pos[k as usize].dist(b.pos) > fxi(60)).count();
    assert!(far < 10, "{far} stragglers");
}

#[test]
fn doctrine_changes_the_shape_of_a_line() {
    // Allied took the two-rank doctrine; French kept three ranks.
    let sim = scenario::skeleton(world());
    assert_eq!(sim.rules(Side::Allied).ranks, 2);
    assert_eq!(sim.rules(Side::French).ranks, 3);
}

#[test]
fn locked_works_are_rejected() {
    let mut sim = scenario::skeleton(world());
    // Allied never took the redoubt doctrine.
    let p = sim.bns[3].pos;
    let r = sim.apply(Command::PlaceWork { side: Side::Allied, kind: WorkKind::Redoubt, pos: p, facing: V2::from_int(0, 1) });
    assert_eq!(r, Err(Rejection::Locked));
    // The French did.
    let p = sim.bns[0].pos;
    assert!(sim.apply(Command::PlaceWork { side: Side::French, kind: WorkKind::Redoubt, pos: p, facing: V2::from_int(0, 1) }).is_ok());
}

#[test]
fn trench_is_dug_by_labour_in_realistic_time() {
    let mut sim = scenario::skeleton(world());
    // 560 men on a 300 man-hour trench: about 32 minutes.
    for _ in 0..(4 * 60 * 10) {
        sim.step();
    }
    let p10: f64 = sim.works[0].progress().to_num();
    assert!(p10 > 0.2 && p10 < 0.45, "after 10 min: {p10}");
    for _ in 0..(4 * 60 * 30) {
        sim.step();
    }
    assert!(sim.works[0].complete(), "after 40 min the trench is done");
    assert!(sim.bns[3].task.is_none(), "diggers are released");
}
