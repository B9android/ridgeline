//! Where does a campaign's time go? Prints, per simulated hour, the wall
//! time, the steps taken, the men stepped one by one, the state hash and why
//! steps were not quiet; built with `--features prof`, the time per step
//! phase. The hashes let you check a speed-up changed nothing.
//!
//! cargo run --release -p rl_sim --features prof --example profile_campaign -- [seed] [hours] [from_hour]
use rl_sim::campaign::{HOUR, Path};
use rl_sim::scenario;
use rl_world::{World, WorldParams};
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let a: Vec<u64> = std::env::args().skip(1).map(|s| s.parse().unwrap()).collect();
    let seed = a.first().copied().unwrap_or(1809);
    let hours = a.get(1).copied().unwrap_or(48);
    let from = a.get(2).copied().unwrap_or(0);
    let t = Instant::now();
    let w = Arc::new(World::generate(WorldParams { seed, size_m: 12_288, spacing_m: 16 }));
    println!("world {:.1} s", t.elapsed().as_secs_f64());
    let mut sim = scenario::campaign(w, [Path::Shock, Path::Guns], 1);
    for h in 0..hours {
        if h == from {
            rl_sim::prof::reset();
        }
        let t = Instant::now();
        let mut steps = 0;
        let mut why = std::collections::BTreeMap::<String, u32>::new();
        while sim.tick < (h + 1) * HOUR {
            if sim.tick % 240 == 0 {
                if let Some(w) = sim.not_quiet_why() {
                    let w = w.split(' ').last().unwrap_or("").to_string();
                    *why.entry(w).or_default() += 1;
                }
            }
            sim.step();
            steps += 1;
        }
        let resolved: usize = sim.bns.iter().filter(|b| b.alive > 0 && !b.aggregated).count();
        let men: u32 = sim.bns.iter().filter(|b| !b.aggregated).map(|b| b.alive).sum();
        println!("h{h:>3} {:>7.2} s  steps {steps:>6}  resolved bns {resolved:>3}  men stepped {men:>6}  hash {:016x} not quiet: {why:?}", t.elapsed().as_secs_f64(), sim.hash());
    }
    println!("{}", rl_sim::prof::report());
}
