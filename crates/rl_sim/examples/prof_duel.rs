//! Profiling and golden-hash harness: fights the S2 doctrine duel (fire
//! against guns, seed 2) for `secs` of sim time and prints the state hash
//! every simulated 10 minutes. An optimisation of the battle step must not
//! change any of these hashes.
//! `cargo run --release -p rl_sim --example prof_duel -- [secs]`
use rl_sim::{campaign::Path, scenario};
use rl_world::{World, WorldParams};
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let secs: i64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(3600);
    let w = Arc::new(World::generate(WorldParams { seed: 1809, size_m: 6_144, spacing_m: 16 }));
    let mut sim = scenario::doctrine_duel(w, 2, [Path::Fire, Path::Guns]);
    let t0 = Instant::now();
    let per = 600 * rl_sim::TICKS_PER_SEC as u64;
    let end = sim.tick + secs as u64 * rl_sim::TICKS_PER_SEC as u64;
    while sim.tick < end {
        sim.step();
        if sim.tick % per == 0 {
            println!("t={:>6}s hash {:016x} men {:016x}", sim.tick / rl_sim::TICKS_PER_SEC as u64, sim.hash(), men_hash(&sim));
        }
    }
    println!("final hash {:016x} men {:016x}  verdicts {}  {:.2} s wall", sim.hash(), men_hash(&sim), sim.will.history.len(), t0.elapsed().as_secs_f64());
}

/// Every soldier's place and facing: `Sim::hash` leaves them out.
fn men_hash(sim: &rl_sim::Sim) -> u64 {
    let mut h = rl_core::StateHasher::default();
    let s = &sim.soldiers;
    for k in 0..s.pos.len() {
        h.v2(s.pos[k]);
        h.v2(s.facing[k]);
        h.u64(s.state[k] as u64);
    }
    h.finish()
}
