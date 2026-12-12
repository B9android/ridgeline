//! M14 (first slice): national will, war aims, standing, demands and
//! patrons' missions. See `politics.rs`.

use rl_sim::campaign::HOUR;
use rl_sim::politics::{DAY, Interest, Reply, TaskState, Terms, WILL_SUES};
use rl_sim::save::Save;
use rl_sim::{Command, Rejection, Side, Sim, scenario};
use rl_world::{World, WorldParams};
use std::sync::Arc;

fn world() -> Arc<World> {
    Arc::new(World::generate(WorldParams::default()))
}

fn play(w: Arc<World>) -> Sim {
    let args: Vec<String> = ["shock", "guns", "1", "play"].iter().map(|s| s.to_string()).collect();
    scenario::by_name(w, "campaign", &args).expect("campaign")
}

fn run_to(sim: &mut Sim, tick: u64) {
    while sim.tick < tick {
        sim.step();
    }
}

#[test]
#[ignore]
fn explore() {
    let mut sim = play(world());
    let p = sim.campaign.as_ref().unwrap().politics.as_ref().unwrap();
    for s in Side::BOTH {
        let g = p.gov(s);
        println!("{s:?}: {:?} aims {:?}", g.kind, g.aims);
    }
    println!("patrons {}", p.patrons.len());
    for d in 1..=6 {
        run_to(&mut sim, d * DAY + HOUR);
        let p = sim.campaign.as_ref().unwrap().politics.as_ref().unwrap();
        println!("day {d}: will {:?} standing {:?} tasks {}", p.govs.iter().map(|g| g.will).collect::<Vec<_>>(), p.govs.iter().map(|g| g.standing).collect::<Vec<_>>(), p.tasks.len());
        for t in &p.tasks {
            println!("  #{} {:?} {:?} {:?}: {}", t.id, t.side, t.state, t.interest, t.text);
        }
    }
    let p = sim.campaign.as_ref().unwrap().politics.as_ref().unwrap();
    for e in &p.ledger { println!("{e:?}"); }
}
