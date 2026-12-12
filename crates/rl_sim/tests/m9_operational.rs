//! M9 exit tests: the operational step on quiet days, and the 60 km island.

use rl_core::{V2, fxi};
use rl_sim::campaign::{HOUR, Path};
use rl_sim::operational::OP_TICKS;
use rl_sim::{Command, Side, Sim, scenario};
use rl_world::{World, WorldParams};
use std::sync::Arc;
use std::time::Instant;

/// A campaign with no marshals: the armies only march where they are told.
fn drill(size_m: i64, seed: u64) -> Sim {
    drill_corps(size_m, seed, 1)
}

fn drill_corps(size_m: i64, seed: u64, corps: u32) -> Sim {
    let world = Arc::new(World::generate(WorldParams {
        seed,
        size_m,
        spacing_m: 16,
    }));
    let mut sim = scenario::campaign_corps(
        world,
        [Path::Fire, Path::Guns],
        if corps > 1 { 2 } else { 1 },
        corps,
    );
    sim.campaign.as_mut().unwrap().marshals.clear();
    sim
}

/// Each day at 07:00 every unit marches by road to one of its own side's
/// towns, the next one round each day: weeks of marching that never meet.
fn day_orders(sim: &mut Sim, day: u64) {
    for side in Side::BOTH {
        let c = sim.campaign.as_ref().unwrap();
        let towns: Vec<V2> = c.towns.iter().filter(|t| t.owner == Some(side)).map(|t| t.pos).collect();
        if towns.is_empty() {
            continue;
        }
        let to = towns[day as usize % towns.len()];
        let ids: Vec<u32> = sim.bns.iter().filter(|b| b.side == side && b.alive > 0).map(|b| b.id).collect();
        for (k, bn) in ids.into_iter().enumerate() {
            let spot = to + V2::new(fxi(60 * (k as i64 % 5) - 120), fxi(60 * (k as i64 / 5) - 60));
            let _ = sim.apply(Command::RoadMarch { bn, to, spot, facing: V2::new(fxi(1), fxi(0)) });
        }
    }
}

/// Run `days` of drill marches; returns (steps, quiet steps).
fn run(sim: &mut Sim, days: u64) -> (u64, u64) {
    let end = sim.tick + days * 24 * HOUR;
    let (mut steps, mut quiet) = (0, 0);
    let mut day = u64::MAX;
    while sim.tick < end {
        let d = (sim.tick + 23 * HOUR) / (24 * HOUR); // orders at 07:00 (the clock starts at 06:00)
        if d != day && sim.tick.is_multiple_of(OP_TICKS) {
            day = d;
            day_orders(sim, d);
        }
        let q = sim.quiet();
        quiet += q as u64;
        if !q && std::env::var("WHY").is_ok() && sim.tick.is_multiple_of(OP_TICKS) {
            eprintln!("{} {:?}", sim.tick / HOUR, sim.not_quiet_why());
        }
        sim.step();
        steps += 1;
    }
    (steps, quiet)
}

/// On quiet days a step is a minute; commands, the economy and the columns
/// go on, and a replay from the command log reaches the same state.
#[test]
fn quiet_days_step_by_the_minute_and_replay_exactly() {
    let mut sim = drill(12_288, 1809);
    let start = drill(12_288, 1809);
    let (steps, quiet) = run(&mut sim, 2);
    assert!(quiet * 10 > steps, "{quiet} quiet of {steps} steps");
    let ticks = 2 * 24 * HOUR;
    // Most of the time ran in quiet minutes.
    assert!(quiet * OP_TICKS > ticks * 6 / 10, "only {} of {} ticks quiet", quiet * OP_TICKS, ticks);
    assert!(sim.will.history.is_empty() && sim.will.battle.is_none(), "no battle was fought");
    // The columns did march: someone is far from where they began.
    let moved = sim.bns.iter().zip(&start.bns).any(|(a, b)| a.pos.dist(b.pos) > fxi(1_000));
    assert!(moved, "no one marched");
    let again = Sim::replay(start, &sim.log, sim.tick);
    assert_eq!(again.hash(), sim.hash(), "replay of a quiet campaign diverged");
}

/// A column marches the road about as fast in quiet minutes as tick by tick.
#[test]
fn quiet_minutes_march_at_the_same_pace() {
    let mut a = drill(12_288, 1809);
    let mut b = drill(12_288, 1809);
    a.op_step = false; // tick by tick
    day_orders(&mut a, 1);
    day_orders(&mut b, 1);
    let end = a.tick + HOUR;
    while a.tick < end {
        a.step();
    }
    while b.tick < end {
        b.step();
    }
    let mut compared = 0;
    for (x, y) in a.bns.iter().zip(&b.bns) {
        let (rx, ry) = (a.road_left(x.id as usize), b.road_left(y.id as usize));
        if let (Some(rx), Some(ry)) = (rx, ry) {
            compared += 1;
            let diff = (rx - ry).abs();
            assert!(diff < fxi(150), "{}: {:?} m left tick by tick, {:?} m by minutes", x.name, rx, ry);
        }
    }
    assert!(compared > 0, "no column still on the road to compare");
}

/// M9 exit: a 30-day campaign on the 60 km island, three corps a side,
/// runs headless in under a minute when no battle is fought.
#[test]
#[ignore = "builds the 60 km island (about 30 s); run with --release -- --ignored"]
fn thirty_quiet_days_on_the_60km_island_in_under_a_minute() {
    let t = Instant::now();
    let mut sim = drill_corps(61_440, 7, 3);
    assert_eq!(
        sim.officers.len(),
        6,
        "three corps a side, each with its commander"
    );
    println!("world and setup {:.1} s", t.elapsed().as_secs_f64());
    let t = Instant::now();
    let (steps, quiet) = run(&mut sim, 30);
    let secs = t.elapsed().as_secs_f64();
    println!("30 days: {steps} steps, {quiet} quiet, {secs:.1} s, hash {:016x}", sim.hash());
    assert!(sim.will.history.is_empty() && sim.will.battle.is_none(), "no battle was fought");
    assert!(secs < 60.0, "30 quiet days took {secs:.1} s");
    assert!(
        quiet * OP_TICKS * 10 > 30 * 24 * HOUR * 9,
        "most of the month ran in quiet minutes"
    );
}

/// Columns re-route round a jam: when the head of the march stands still on
/// the road for ten minutes, the columns stuck behind it take another road
/// if one is not much longer.
#[test]
fn columns_go_round_a_jam() {
    // Seed 7: since the road hierarchy (PR 13), seed 1809's march road has no
    // other way round within the detour limit, so nothing there could reroute.
    // Seeds 7 and 42 both have one.
    let mut cm = scenario::corps_march(Arc::new(World::generate(WorldParams { seed: 7, size_m: 12_288, spacing_m: 16 })), 2);
    let sim = &mut cm.sim;
    // Let the column get onto the road, then the head breaks down.
    for _ in 0..40 * 60 * 4 {
        sim.step();
    }
    let lead = sim
        .bns
        .iter()
        .filter(|b| b.road.is_some())
        .max_by_key(|b| b.road.as_ref().unwrap().head)
        .map(|b| b.id as usize)
        .expect("columns on the road");
    let stuck = sim.bns[lead].road.as_ref().unwrap().head;
    let left0: Vec<Option<rl_core::Fx>> = (0..sim.bns.len()).map(|i| sim.road_left(i)).collect();
    for _ in 0..60 * 60 * 4 {
        if let Some(r) = sim.bns[lead].road.as_mut() {
            r.head = stuck;
        }
        sim.step();
    }
    println!("rerouted {}", sim.rerouted);
    assert!(sim.rerouted > 0, "no column went round the broken-down head");
    // Some column behind the jam got on: it finished its march or has
    // under its old distance left (a detour adds road, so this is real way made).
    let got_on = (0..sim.bns.len()).filter(|&i| i != lead).any(|i| match (left0[i], sim.road_left(i)) {
        (Some(_), None) => true,
        (Some(a), Some(b)) => b + fxi(500) < a,
        _ => false,
    });
    assert!(got_on, "the columns behind the jam are still stuck");
}

/// Several corps a side: each has its own commander, battalions and train,
/// and each marshal moves only his own corps.
#[test]
fn several_corps_a_side_march_under_their_own_marshals() {
    let world = Arc::new(World::generate(WorldParams {
        seed: 1809,
        size_m: 12_288,
        spacing_m: 16,
    }));
    let mut sim = scenario::campaign_corps(world.clone(), [Path::Fire, Path::Guns], 1, 3);
    let c = sim.campaign.as_ref().unwrap();
    assert_eq!(c.marshals.len(), 6);
    assert_eq!(sim.logistics.trains.len(), 6, "a train per corps");
    for m in &c.marshals {
        let units = &sim.officers[m.officer as usize].units;
        assert!(!units.is_empty());
        assert!(
            units.iter().all(
                |&u| sim.bns[u as usize].corps == m.corps && sim.bns[u as usize].side == m.side
            )
        );
    }
    let end = 3 * HOUR;
    while sim.tick < end {
        sim.step();
    }
    // Each corps has gone somewhere of its own: their centres are apart.
    let a = sim.corps_centre(Side::French, 0).unwrap();
    let b = sim.corps_centre(Side::French, 2).unwrap();
    assert!(a.dist(b) > fxi(500), "two corps on one spot");
    // The scenario, with its corps, rebuilds and replays by name.
    let start = scenario::by_name(
        world,
        "campaign",
        &["fire".into(), "guns".into(), "1".into(), "corps=3".into()],
    )
    .unwrap();
    let again = Sim::replay(start, &sim.log, sim.tick);
    assert_eq!(again.hash(), sim.hash());
}
