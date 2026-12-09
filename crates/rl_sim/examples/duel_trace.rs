//! Trace one doctrine duel minute by minute: `duel_trace <french> <allied> [seed] [minutes]`.
use rl_sim::campaign::Path;
use rl_sim::{Side, scenario};
use rl_world::{World, WorldParams};
use std::sync::Arc;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fr = Path::parse(a.get(1).map_or("fire", |s| s)).expect("path");
    let al = Path::parse(a.get(2).map_or("shock", |s| s)).expect("path");
    let seed = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(1000);
    let minutes: u64 = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(60);
    let world = Arc::new(World::generate(WorldParams::default()));
    let mut sim = scenario::doctrine_duel(world, seed, [fr, al]);
    for m in 0..minutes {
        for _ in 0..240 {
            sim.step();
        }
        if m % 3 == 2 {
            print!("{:>3} min ", m + 1);
            for s in Side::BOTH {
                print!("| {:?}: ", s);
                for b in sim.bns.iter().filter(|b| b.side == s) {
                    let st = &sim.bns.iter().find(|o| o.side != s).unwrap().pos;
                    print!("{}{}{:>4}/{:.0}m{} ", ["I", "C", "A"][b.kind as usize], ["s", "k", "w", "R"][b.morale as usize], b.alive, b.pos.dist(*st).to_num::<f64>(), if b.dest.is_some() { ">" } else { "" });
                }
            }
            println!(" kills {:?} shock {:?} fire {:?}", sim.tally.kills, sim.tally.routs_shock, sim.tally.routs_fire);
        }
        if sim.side_broken(Side::French) || sim.side_broken(Side::Allied) {
            println!("broken at {} min", m + 1);
            break;
        }
    }
}
