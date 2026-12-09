//! S2 probe: one doctrine pairing over N seeds, fought to a verdict, in parallel.
//! `cargo run --release --example s2_probe -p rl_sim -- fire guns 20` (V=1 lists every duel).
use rl_sim::campaign::Path;
use rl_sim::{scenario, Side};
use rl_world::{World, WorldParams};
use std::sync::Arc;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let pa = Path::parse(&a[1]).unwrap();
    let pb = Path::parse(&a[2]).unwrap();
    let n: u64 = a[3].parse().unwrap();
    let world = Arc::new(World::generate(WorldParams::default()));
    let res: Vec<(u64, Option<bool>, String)> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..4u64).map(|t| { let world = world.clone(); sc.spawn(move || {
            (0..n).skip(t as usize).step_by(4).map(|seed| {
                let paths = if seed % 2 == 0 { [pa, pb] } else { [pb, pa] };
                let mut sim = scenario::doctrine_duel(world.clone(), 1000 + seed, paths);
                let w = scenario::duel_verdict(&mut sim, 12 * 3600);
                let a_side = if seed % 2 == 0 { Side::French } else { Side::Allied };
                let v = sim.will.history.last();
                (seed, w.map(|w| w == a_side), format!("{:?} t={}m will={:?} kills={:?}", v.and_then(|v| v.cause), sim.tick/240, v.map(|v| v.will), sim.tally.kills))
            }).collect::<Vec<_>>() }) }).collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    let wa = res.iter().filter(|r| r.1 == Some(true)).count();
    let wb = res.iter().filter(|r| r.1 == Some(false)).count();
    if std::env::var("V").is_ok() { for r in &res { println!("{} {:?} {}", r.0, r.1, r.2); } }
    println!("{} vs {}: {}-{} ({} drawn)", pa.name(), pb.name(), wa, wb, res.len() - wa - wb);
}
