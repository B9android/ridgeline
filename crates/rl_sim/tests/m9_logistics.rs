//! M9 logistics: baggage trains, bread in the packs, shoes, forced marches,
//! stragglers who come back, the baggage temptation and gun teams.

use rl_core::{Fx, V2, ZERO, fx, fxi};
use rl_sim::campaign::{HOUR, Path};
use rl_sim::{Arm, Command, Formation, Side, Sim, scenario};
use rl_world::{World, WorldParams};
use std::sync::{Arc, OnceLock};

fn world() -> Arc<World> {
    static W: OnceLock<Arc<World>> = OnceLock::new();
    W.get_or_init(|| Arc::new(World::generate(WorldParams { seed: 1809, size_m: 12_288, spacing_m: 16 }))).clone()
}

/// A campaign with no marshals and no depots or towns anyone holds: the
/// only supply is a train.
fn bare() -> Sim {
    let mut sim = scenario::campaign(world(), [Path::Fire, Path::Guns], 1);
    let c = sim.campaign.as_mut().unwrap();
    c.marshals.clear();
    for t in &mut c.towns {
        t.owner = None;
    }
    sim
}

fn hours(sim: &mut Sim, h: u64) {
    let end = sim.tick + h * HOUR;
    while sim.tick < end {
        sim.step();
    }
}

/// A French battalion, alone, on open land with poor forage, as far from
/// the enemy and every train as the island allows. history: the island's
/// towns and roads moved, so take the loneliest spot rather than the first.
fn lonely(sim: &mut Sim) -> u32 {
    let others: Vec<V2> = sim
        .bns
        .iter()
        .filter(|b| b.side == Side::Allied)
        .map(|b| b.pos)
        .chain(sim.logistics.trains.iter().map(|t| t.pos))
        .collect();
    let n = sim.world.size_m();
    let mut best: Option<(Fx, V2)> = None;
    for y in (1..24).map(|k| n * k / 24) {
        for x in (1..24).map(|k| n * k / 24) {
            let p = V2::from_int(x, y);
            let land = sim.world.height_at(p) > fxi(2) && sim.world.forage_percent(p) < 60 && sim.world.going_percent(p) >= 80;
            let gap = others.iter().map(|e| e.dist(p)).min().unwrap_or(fxi(n));
            if land && gap > fxi(5_000) && best.is_none_or(|b| gap > b.0) {
                best = Some((gap, p));
            }
        }
    }
    let p = best.expect("no lonely spot").1;
    sim.add_unit(Side::French, Arm::Infantry, "Lonely", p, V2::new(ZERO, fxi(1)), Formation::Line, 6, 100)
}

/// Four days' bread: the packs feed a battalion out of supply for a day by
/// default, four when issued, before hunger starts.
#[test]
fn bread_in_the_packs_holds_off_hunger() {
    let mut sim = bare();
    let a = lonely(&mut sim);
    hours(&mut sim, 20);
    assert_eq!(sim.bns[a as usize].hunger, ZERO, "a day's bread in the packs");
    hours(&mut sim, 16);
    assert!(sim.bns[a as usize].hunger > ZERO, "the packs are empty after a day");

    // Issued four days' bread at its train first.
    let mut sim = bare();
    let a = lonely(&mut sim);
    let t = sim.logistics.trains[0].pos;
    sim.bns[a as usize].pos = t;
    hours(&mut sim, 1);
    assert!(sim.apply(Command::IssueBread { bn: a }).is_ok(), "issued at the train");
    sim.bns[a as usize].pos = t + V2::new(fxi(4_000), ZERO);
    sim.logistics.trains[0].officer = 0; // the train stays with its corps
    hours(&mut sim, 72);
    assert_eq!(sim.bns[a as usize].hunger, ZERO, "four days' bread still feeding at 72 h");
}

/// A train feeds the battalions about it and follows its corps by road.
#[test]
fn a_train_feeds_and_follows_its_corps() {
    let mut sim = bare();
    let t0 = sim.logistics.trains[0].clone();
    let foot: Vec<u32> = sim.bns.iter().filter(|b| b.side == t0.side && b.pos.dist(t0.pos) < fxi(2_000)).map(|b| b.id).collect();
    assert!(!foot.is_empty());
    hours(&mut sim, 3);
    assert!(sim.logistics.trains[0].bread < t0.bread, "the bread came off the wagons");
    hours(&mut sim, 45);
    for &b in &foot {
        assert_eq!(sim.bns[b as usize].hunger, ZERO, "{} fed from the train", sim.bns[b as usize].name);
    }
    // The corps marches off; the train follows.
    let off = sim.logistics.trains[0].officer as usize;
    let far = sim.officers[off].pos + V2::new(fxi(3_000), fxi(0));
    for &b in &foot {
        let _ = sim.apply(Command::RoadMarch { bn: b, to: far, spot: far, facing: V2::new(fxi(1), ZERO) });
    }
    hours(&mut sim, 8);
    let gap = sim.logistics.trains[0].pos.dist(sim.officers[off].pos);
    assert!(gap < fxi(3_000), "train {gap} m behind its corps");
}

/// The forced march: faster, but men fall out; fed and left alone, most
/// come back over a day or two.
#[test]
fn a_forced_march_is_faster_and_its_stragglers_come_back() {
    let run = |forced: bool| {
        let mut sim = bare();
        let a = lonely(&mut sim);
        let from = sim.bns[a as usize].pos;
        // history: march the way the island gives the longest open going,
        // toward nowhere, so neither run reaches the coast.
        let way = (0..8i64)
            .map(|k| V2::new(fx([0, 7, 10, 7, 0, -7, -10, -7][k as usize], 10), fx([10, 7, 0, -7, -10, -7, 0, 7][k as usize], 10)))
            .max_by_key(|d| (1..=30i64).map(|i| sim.world.going_percent(from + d.scale(fxi(i * 400)))).sum::<i64>())
            .unwrap();
        let to = from + way.scale(fxi(30_000)); // nowhere: keep marching
        let _ = sim.apply(Command::IssueBread { bn: a });
        sim.logistics.bread[a as usize] = fxi(4);
        let _ = sim.apply(Command::ForcedMarch { bn: a, on: forced });
        let _ = sim.apply(Command::MoveTo { bn: a, to });
        hours(&mut sim, 4);
        let went = sim.bns[a as usize].pos.dist(from);
        (sim, a, went)
    };
    let (_, _, normal) = run(false);
    let (mut sim, a, forced) = run(true);
    assert!(forced > normal * fx(13, 10), "forced {forced} m vs {normal} m");
    let fell = sim.logistics.fallen[a as usize];
    assert!(fell > 0, "men fell out on the forced march");
    let alive = sim.bns[a as usize].alive;
    let _ = sim.apply(Command::Halt { bn: a });
    let _ = sim.apply(Command::ForcedMarch { bn: a, on: false });
    hours(&mut sim, 36);
    assert!(sim.bns[a as usize].alive > alive, "stragglers came back");
    assert!(sim.logistics.came_back[0] > 0);
}

/// Shoes wear out with the road; barefoot battalions march slower, and a
/// train with shoes puts them right.
#[test]
fn shoes_wear_out_and_bare_feet_are_slow() {
    let mut sim = bare();
    let a = lonely(&mut sim) as usize;
    hours(&mut sim, 1);
    sim.logistics.shoes[a] = fx(1, 10);
    let slow = sim.march_k(a);
    assert!(slow < fxi(1), "barefoot pace factor {slow}");
    // Wear: march 10 km.
    sim.logistics.shoes[a] = fxi(1);
    let to = sim.bns[a].pos + V2::new(fxi(0), fxi(10_000));
    let _ = sim.apply(Command::MoveTo { bn: a as u32, to });
    hours(&mut sim, 6);
    assert!(sim.logistics.shoes[a] < fxi(1), "shoes wore on the march");
    // The train's cobblers.
    sim.logistics.shoes[a] = fx(1, 10);
    let t = sim.logistics.trains[0].pos;
    sim.bns[a].dest = None;
    sim.bns[a].pos = t;
    hours(&mut sim, 2);
    assert_eq!(sim.logistics.shoes[a], fxi(1), "new shoes from the train");
}

/// The baggage temptation: an enemy battalion reaching an unguarded train
/// takes it and falls to plunder, unless an officer is with it.
#[test]
fn an_unguarded_train_is_taken_and_plundered() {
    let mut sim = bare();
    // Just before the hour (when trains are taken), the Allied train is
    // caught alone on the road and hussars ride up.
    while sim.tick + 240 < HOUR {
        sim.step();
    }
    let spot = lonely(&mut sim);
    let t = sim.bns[spot as usize].pos;
    sim.bns[spot as usize].alive = 0;
    sim.logistics.trains[1].pos = t;
    sim.logistics.trains[1].route = None;
    let raider = sim.add_unit(Side::French, Arm::Cavalry, "Hussars", t + V2::new(fxi(100), ZERO), V2::new(fxi(-1), ZERO), Formation::Line, 2, 60);
    sim.bns[raider as usize].quality = fx(7, 10);
    while sim.tick <= HOUR {
        sim.step();
    }
    let tr = &sim.logistics.trains[1];
    let near: Vec<(String, f64)> = sim.bns.iter().filter(|b| b.alive > 0).map(|b| (b.name.clone(), b.pos.dist(tr.pos).to_num::<f64>())).filter(|x| x.1 < 1000.0).collect();
    assert!(sim.logistics.trains[1].taken, "the train is taken; near it: {near:?}");
    assert_eq!(sim.logistics.trains_taken[0], 1);
    assert!(sim.logistics.plunder_until[raider as usize] > sim.tick, "the hussars plunder");
    assert_eq!(sim.march_k(raider as usize), ZERO, "plunderers do not march");
}

/// Horses make the battery: unfed teams die, and a battery without enough
/// horses stands where it is.
#[test]
fn starving_teams_fix_the_guns() {
    let mut sim = bare();
    let p = {
        let a = lonely(&mut sim);
        let p = sim.bns[a as usize].pos;
        sim.bns[a as usize].alive = 0;
        p
    };
    let g = sim.add_unit(Side::French, Arm::Artillery, "Foot battery", p, V2::new(ZERO, fxi(1)), Formation::Line, 6, 15) as usize;
    hours(&mut sim, 1);
    let full = sim.logistics.teams[g];
    assert_eq!(full, 6 * rl_sim::logistics::HORSES_PER_GUN);
    sim.logistics.teams[g] = 6 * rl_sim::logistics::HORSES_TO_MOVE - 1;
    assert_eq!(sim.march_k(g), ZERO, "too few horses to move the guns");
    sim.logistics.teams[g] = full;
    // Snow buries the forage: the horses starve.
    sim.enable_weather(Some(rl_sim::weather::Sky::Snow));
    hours(&mut sim, 48);
    assert!(sim.logistics.teams[g] < full, "horses died: {} of {full}", sim.logistics.teams[g]);
}

/// Logistics commands replay to the same hash.
#[test]
fn logistics_replay_exactly() {
    let mut sim = bare();
    let start = bare();
    let a = sim.bns.iter().find(|b| b.side == Side::French && b.kind == Arm::Infantry).unwrap().id;
    sim.apply(Command::IssueBread { bn: a }).unwrap();
    sim.apply(Command::ForcedMarch { bn: a, on: true }).unwrap();
    sim.apply(Command::CutFollowers { side: Side::French, train: 0 }).unwrap();
    let to = sim.bns[a as usize].pos + V2::new(fxi(2_000), fxi(0));
    sim.apply(Command::MoveTo { bn: a, to }).unwrap();
    hours(&mut sim, 12);
    let again = Sim::replay(start, &sim.log, sim.tick);
    assert_eq!(again.hash(), sim.hash());
}


