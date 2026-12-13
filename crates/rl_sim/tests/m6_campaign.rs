//! M6 exit tests: campaign and progression.
//!
//! The headline test (`doctrine_paths_win_in_different_ways`, 150 duels) is
//! ignored by default for time; run it with `cargo test --release -- --ignored`
//! or `ridgeline paths`.

use rl_core::{V2, fx, fxi};
use rl_sim::campaign::{Building, HOUR, Path, raise_cost};
use rl_sim::save::Save;
use rl_sim::{Arm, Command, Rejection, Side, Sim, SoldierState, scenario};
use rl_world::{World, WorldParams};
use std::sync::Arc;

fn world() -> Arc<World> {
    Arc::new(World::generate(WorldParams::default()))
}

fn campaign(play: bool) -> Sim {
    let mut args = vec!["shock".to_string(), "guns".to_string(), "1".to_string()];
    if play {
        args.push("play".into());
    }
    scenario::by_name(world(), "campaign", &args).expect("campaign")
}

fn doctrine_ix(id: &str) -> u8 {
    rl_rules::DOCTRINES.iter().position(|d| d.id == id).expect("doctrine") as u8
}

fn home(sim: &Sim, side: Side) -> u32 {
    let c = sim.campaign.as_ref().unwrap();
    c.towns.iter().position(|t| t.owner == Some(side) && t.has(Building::Barracks)).expect("home town") as u32
}

#[test]
fn doctrine_adopted_mid_campaign_reforms_the_regiments_already_raised() {
    let mut sim = campaign(true);
    let foot = sim.bns.iter().find(|b| b.side == Side::French && b.kind == Arm::Infantry).unwrap().id as usize;
    assert_eq!(sim.bns[foot].slots.ranks, 3);
    // Two-rank line needs the quick step first, and points for both.
    assert_eq!(sim.apply(Command::Adopt { side: Side::French, doctrine: doctrine_ix("drill_two_rank") }), Err(Rejection::Locked));
    sim.apply(Command::Adopt { side: Side::French, doctrine: doctrine_ix("drill_quickstep") }).expect("quick step");
    assert_eq!(sim.apply(Command::Adopt { side: Side::French, doctrine: doctrine_ix("drill_two_rank") }), Err(Rejection::CannotAfford));
    sim.campaign.as_mut().unwrap().purse[0].points += 2;
    sim.apply(Command::Adopt { side: Side::French, doctrine: doctrine_ix("drill_two_rank") }).expect("two rank");
    assert_eq!(sim.rules(Side::French).ranks, 2);
    assert_eq!(sim.bns[foot].slots.ranks, 2, "a battalion raised before the doctrine re-forms in two ranks");
    // 2 to start, less 1 and 2, plus the 2 given.
    assert_eq!(sim.campaign.as_ref().unwrap().purse[0].points, 1);
}

#[test]
fn raising_a_regiment_puts_raw_men_on_the_map_and_costs_the_purse() {
    let mut sim = campaign(true);
    let (bns, men) = (sim.bns.len(), sim.soldiers.len());
    let t = home(&sim, Side::French);
    let before = sim.campaign.as_ref().unwrap().purse[0];
    sim.apply(Command::Raise { side: Side::French, town: t, kind: Arm::Infantry }).expect("raise");
    let (r, m, companies, per) = raise_cost(Arm::Infantry);
    assert_eq!(sim.bns.len(), bns + 1);
    assert_eq!(sim.soldiers.len(), men + (companies * per) as usize);
    let new = sim.bns.last().unwrap();
    assert_eq!(new.quality, fx(6, 10), "raw recruits");
    assert!(new.pos.dist(sim.campaign.as_ref().unwrap().towns[t as usize].pos) < fxi(1));
    let after = sim.campaign.as_ref().unwrap().purse[0];
    assert_eq!((after.recruits, after.money), (before.recruits - r, before.money - m));
    // Broke: the next is refused.
    sim.campaign.as_mut().unwrap().purse[0].money = 0;
    assert_eq!(sim.apply(Command::Raise { side: Side::French, town: t, kind: Arm::Cavalry }), Err(Rejection::CannotAfford));
    // Not at an enemy town.
    let theirs = home(&sim, Side::Allied);
    assert_eq!(sim.apply(Command::Raise { side: Side::French, town: theirs, kind: Arm::Infantry }), Err(Rejection::NotYours));
}

#[test]
fn towns_change_hands_and_yield_their_holders() {
    let mut sim = campaign(true);
    // Siege mechanics only: no Allied marshal sending horse or detachments
    // to the same town.
    sim.campaign.as_mut().unwrap().marshals.clear();
    let c = sim.campaign.as_ref().unwrap();
    // A French battalion, stronger than the garrison, invests a neutral town
    // (not a walled one, which would need more men) for its capture hours.
    let b = sim.bns.iter().position(|b| b.side == Side::French && b.kind == Arm::Infantry).unwrap();
    let (t, pos) = c
        .towns
        .iter()
        .enumerate()
        .find(|(_, t)| t.owner.is_none() && t.garrison < sim.bns[b].alive)
        .map(|(i, t)| (i, t.pos))
        .expect("a neutral town");
    assert!(sim.bns[b].alive > c.towns[t].garrison, "the battalion outnumbers the garrison");
    let hours = c.towns[t].capture_hours() as u64;
    let recruits = c.purse[0].recruits;
    sim.bns[b].pos = pos;
    sim.bns[b].dest = None;
    sim.bns[b].road = None;
    while sim.tick < HOUR * (hours - 1) + 1 {
        sim.bns[b].pos = pos;
        sim.step();
    }
    let c = sim.campaign.as_ref().unwrap();
    assert_eq!(c.towns[t].owner, None, "an hour short of the siege, the town holds");
    assert!(c.towns[t].siege.is_some());
    while sim.tick <= HOUR * hours {
        sim.bns[b].pos = pos;
        sim.step();
    }
    let c = sim.campaign.as_ref().unwrap();
    assert_eq!(c.towns[t].owner, Some(Side::French));
    assert!(c.events.iter().any(|&(_, town, side)| town as usize == t && side == Side::French));
    assert!(c.purse[0].recruits > recruits, "towns yield recruits every hour");
}

#[test]
fn starving_men_straggle_and_vanish_from_the_field() {
    let mut sim = campaign(true);
    let b = sim.bns.iter().position(|b| b.side == Side::French && b.kind == Arm::Infantry).unwrap();
    // Cut off: no depots anywhere, and the battalion stands on land more
    // than 2 km from any town. Already hungry.
    let towns: Vec<V2> = sim.campaign.as_ref().unwrap().towns.iter().map(|t| t.pos).collect();
    for t in &mut sim.campaign.as_mut().unwrap().towns {
        t.built = [false; 3];
    }
    let size = sim.world.size_m();
    let spot = (0..size / 200)
        .flat_map(|i| (0..size / 200).map(move |j| V2::from_int(i * 200, j * 200)))
        .find(|&p| sim.world.going_percent(p) >= 45 && towns.iter().all(|t| t.dist(p) > fxi(2_200)))
        .expect("open country far from towns");
    sim.bns[b].pos = spot;
    sim.bns[b].aggregated = true;
    sim.bns[b].hunger = fx(9, 10);
    let alive = sim.bns[b].alive;
    while sim.tick <= HOUR {
        sim.step();
    }
    let bn = &sim.bns[b];
    assert!(!bn.supplied);
    assert!(bn.alive < alive, "hungry men fall out");
    let gone = (bn.first..bn.first + bn.men).filter(|&k| sim.soldiers.state[k as usize] == SoldierState::Gone).count() as u32;
    assert_eq!(gone, alive - bn.alive);
    assert_eq!(sim.campaign.as_ref().unwrap().stragglers[0], gone);
}

#[test]
fn a_saved_campaign_loads_to_the_same_state() {
    let w = world();
    let args: Vec<String> = ["shock", "guns", "1", "play"].iter().map(|s| s.to_string()).collect();
    let mut sim = scenario::by_name(w.clone(), "campaign", &args).unwrap();
    let t = home(&sim, Side::French);
    let ticks = HOUR + 40;
    while sim.tick < ticks {
        match sim.tick {
            10 => sim.apply(Command::Raise { side: Side::French, town: t, kind: Arm::Infantry }).unwrap(),
            20 => sim.apply(Command::Adopt { side: Side::French, doctrine: doctrine_ix("drill_quickstep") }).unwrap(),
            30 => {
                let to = sim.campaign.as_ref().unwrap().towns[t as usize].pos;
                sim.apply(Command::RoadMarch { bn: 1, to, spot: to, facing: V2::from_int(0, 1) }).unwrap()
            }
            _ => {}
        }
        sim.step();
    }
    let save = Save {
        sim: rl_sim::save::SIM_VERSION,
        scenario: "campaign".into(),
        args,
        world_seed: w.params.seed,
        world_size_m: w.params.size_m,
        tick: sim.tick,
        hash: sim.hash(),
        log: sim.log.clone(),
    };
    let text = save.to_text();
    let back = Save::from_text(&text).expect("parse");
    let loaded = scenario::load(w, &back).expect("load");
    assert_eq!(loaded.tick, sim.tick);
    assert_eq!(loaded.hash(), save.hash, "replaying the log reproduces the game");
    assert_eq!(loaded.bns.len(), sim.bns.len());
}

#[test]
fn a_doctrine_duel_is_deterministic() {
    let w = world();
    let a = scenario::run_duel(w.clone(), 7, [Path::Fire, Path::Guns], 8 * 60);
    let b = scenario::run_duel(w, 7, [Path::Fire, Path::Guns], 8 * 60);
    assert_eq!(a, b);
}

/// M6 and S2 exit test: 150 duels, 50 a pairing, each fought to a decision
/// or to dusk (S2). Under 10% end undecided; in every pairing neither path
/// wins more than 60% of the decisive duels; and each path still wins its
/// own way: the fire path does the most of its killing with the musket, the
/// shock path breaks the most of its enemies with the charge, the guns path
/// kills the most with artillery.
#[test]
#[ignore = "150 duels to dusk (about 15 minutes on 4 cores): run with --release -- --ignored"]
fn doctrine_paths_win_in_different_ways() {
    let stats = scenario::path_round_robin(world(), 50, 12 * 3600);
    let [fire, shock, guns, ..] = &stats;
    for (p, s) in Path::CLASSIC.iter().zip(&stats) {
        println!(
            "{:<6} won {:>3}/{:<3} musket {:>4.0}% guns {:>4.0}% shock routs {:>4.0}%  guns/game {:.0}",
            p.name(),
            s.won,
            s.games,
            100.0 * s.musket_share(),
            100.0 * s.gun_share(),
            100.0 * s.shock_share(),
            s.guns as f64 / s.games as f64
        );
    }
    let games: u32 = stats.iter().map(|s| s.games).sum::<u32>() / 2;
    let decided: u32 = stats.iter().map(|s| s.won).sum();
    assert!((games - decided) * 10 < games, "{} of {games} duels undecided: S2 wants under 10%", games - decided);
    for (a, b, wa, wb, _) in scenario::pairings(&stats) {
        println!("{a} vs {b}: {wa}-{wb}");
        let n = (wa + wb).max(1);
        assert!(wa * 100 <= n * 60 && wb * 100 <= n * 60, "{a} vs {b}: {wa}-{wb}; S2 wants neither above 60%");
    }
    assert!(fire.musket_share() > shock.musket_share() && fire.musket_share() > guns.musket_share());
    assert!(shock.shock_share() > fire.shock_share() && shock.shock_share() > guns.shock_share());
    let per = |s: &scenario::PathStats| s.guns as f64 / s.games as f64;
    assert!(per(guns) > per(fire) && per(guns) > per(shock));
}
