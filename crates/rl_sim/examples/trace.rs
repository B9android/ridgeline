//! Print a scenario's timeline:
//! `cargo run --release -p rl_sim --example trace -- duel|assault|guns|cav line|column|square SEED`.
use rl_sim::{Formation, Side, scenario};
use rl_world::{World, WorldParams};
use std::sync::Arc;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let kind = a.get(1).map(String::as_str).unwrap_or("assault");
    let f = match a.get(2).map(String::as_str) {
        Some("column") => Formation::Column,
        Some("square") => Formation::Square,
        _ => Formation::Line,
    };
    let seed = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
    let w = Arc::new(World::generate(WorldParams { seed: 1809, size_m: 6_144, spacing_m: 16 }));
    let mut sim = match kind {
        "duel" => scenario::duel(w, seed, Formation::Line, f, 100, false),
        "guns" => scenario::guns_vs(w, seed, f, 500),
        "cav" => scenario::cavalry_vs(w, seed, f),
        "works" => scenario::assault_on_works(w, seed, true),
        "battle" => scenario::battle(w, true),
        "open" => scenario::assault_on_works(w, seed, false),
        _ => scenario::duel(w, seed, Formation::Line, f, 100, true),
    };
    for t in 0..1800 * 4 {
        sim.step();
        if t % 40 == 0 {
            let s: Vec<String> = sim
                .bns
                .iter()
                .map(|b| {
                    format!(
                        "{} {:>3} R{:.2} C{:.2} S{:.2} {} d{:.0} tgt{:?} dest{} ch{}",
                        b.name, b.alive, b.resolve.to_num::<f32>(), b.cohesion.to_num::<f32>(), b.suppression.to_num::<f32>(),
                        b.morale.name(), b.pos.dist(sim.bns[0].pos).to_num::<f32>(), b.target, b.dest.is_some(),
                        b.charge.map_or("-".into(), |c| format!("{}", c.galloping))
                    )
                })
                .collect();
            println!("{:>4}s shots{:?} hits{:?} couriers {} del {} cap {} belief {}/{}\n      {}", t / 4, sim.shots, sim.hits, sim.couriers.len(), sim.delivered, sim.captured, sim.belief[0].len(), sim.belief[1].len(), s.join("\n      "));
        }
        if sim.side_broken(Side::French) || sim.side_broken(Side::Allied) {
            println!("end {}s", t / 4);
            break;
        }
    }
}
