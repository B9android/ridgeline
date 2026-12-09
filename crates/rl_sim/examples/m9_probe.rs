//! M9 probe: how many steps are quiet, and where a campaign's time goes.
//! `cargo run --release -p rl_sim --example m9_probe -- SEED SIZE HOURS DIVS`
use rl_sim::campaign::{HOUR, Path};
use rl_sim::scenario;
use rl_world::{World, WorldParams};
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let num = |i: usize, d: i64| a.get(i).and_then(|s| s.parse().ok()).unwrap_or(d);
    let t = Instant::now();
    let world = Arc::new(World::generate(WorldParams { seed: num(1, 7) as u64, size_m: num(2, 12_288), spacing_m: 16 }));
    println!("world {:.1} s", t.elapsed().as_secs_f64());
    let t = Instant::now();
    let mut sim = scenario::campaign(world, [Path::Fire, Path::Guns], num(4, 1) as u32);
    println!("setup {:.1} s, {} bns", t.elapsed().as_secs_f64(), sim.bns.len());
    let end = sim.tick + num(3, 24) as u64 * HOUR;
    let (mut steps, mut quiet) = (0u64, 0u64);
    let t = Instant::now();
    let mut hour = 0;
    let mut th = Instant::now();
    let mut why: std::collections::BTreeMap<String, u32> = Default::default();
    while sim.tick < end {
        if sim.quiet() {
            quiet += 1;
        } else if sim.tick % 240 == 0 && std::env::var("WHY").is_ok() {
            *why.entry(sim.not_quiet_why().unwrap_or_default()).or_default() += 1;
        }
        sim.step();
        steps += 1;
        if sim.tick / HOUR != hour {
            hour = sim.tick / HOUR;
            let res = sim.bns.iter().filter(|b| b.alive > 0 && !b.aggregated).count();
            println!("h {hour:3} {:.2} s  steps {steps} quiet {quiet}  resolved {res}", th.elapsed().as_secs_f64());
            th = Instant::now();
            if !why.is_empty() {
                println!("  {why:?}");
                why.clear();
            }
            if std::env::var("WHYB").is_ok() && res > 0 {
                for (i, b) in sim.bns.iter().enumerate().filter(|(_, b)| b.alive > 0) {
                    let age = if b.volley_tick <= sim.tick { (sim.tick - b.volley_tick) / 4 } else { 999_999 };
                    println!("  {i:2} {:?} agg {} dest {} road {} arrive {} chg {} {:?} near {:.0} m fired {age} s ago",
                        b.side, b.aggregated, b.dest.is_some(), b.road.is_some(), b.arrive.is_some(), b.changing.is_some(), b.morale,
                        sim.nearest_enemy(i).to_num::<f64>());
                }
            }
        }
    }
    if let Ok(u) = std::env::var("TRACE") {
        let u: usize = u.parse().unwrap();
        for _ in 0..24 {
            for _ in 0..40 {
                sim.step();
            }
            let b = &sim.bns[u];
            println!("  t {} pos {:.1},{:.1} dest {:?} facing {:.2},{:.2} form {:?} coh {:.2}", sim.tick, b.pos.x.to_num::<f64>(), b.pos.y.to_num::<f64>(),
                b.dest.map(|d| (d.x.to_num::<f64>() as i64, d.y.to_num::<f64>() as i64)), b.facing.x.to_num::<f64>(), b.facing.y.to_num::<f64>(), b.formation, b.cohesion.to_num::<f64>());
        }
    }
    println!("{steps} steps, {quiet} quiet, {:.1} s; hash {:016x}", t.elapsed().as_secs_f64(), sim.hash());
}
