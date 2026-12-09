//! Survey the road network: settlements and road distances between them.
use rl_sim::roads::RoadNet;
use rl_world::{World, WorldParams};

fn main() {
    let size: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(12_288);
    let seed: u64 = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(1809);
    let w = World::generate(WorldParams { seed, size_m: size, spacing_m: 16 });
    let net = RoadNet::build(&w);
    println!("{} nodes, {:.1} km of road", net.nodes.len(), net.total_m() as f64 / 1000.0);
    for (i, a) in w.settlements.iter().enumerate() {
        for (j, b) in w.settlements.iter().enumerate().skip(i + 1) {
            if let Some(r) = net.route(a.pos, b.pos) {
                println!("{i} {} -> {j} {}: {:.1} km by road, {:.1} km straight", a.name, b.name, r.length().to_num::<f64>() / 1000.0, a.pos.dist(b.pos).to_num::<f64>() / 1000.0);
            }
        }
    }
}
