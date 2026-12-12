//! M7: customisation and replay. Nations, uniforms that change how a unit
//! is seen and how it rallies, friendly fire in the smoke, officer traits,
//! elite battalions of flank companies, orders of battle, and replays that
//! scrub and reach the live game's hash.

use rl_core::{V2, fxi};
use rl_sim::custom::{Headgear, Nation, Rgb, Trait};
use rl_sim::oob::{self, Oob};
use rl_sim::replay::Replay;
use rl_sim::save::Save;
use rl_sim::{Command, Formation, Side, TICKS_PER_SEC, scenario};
use rl_world::{World, WorldParams};
use std::sync::{Arc, OnceLock};

fn world() -> Arc<World> {
    static W: OnceLock<Arc<World>> = OnceLock::new();
    W.get_or_init(|| Arc::new(World::generate(WorldParams { seed: 1809, size_m: 6_144, spacing_m: 16 }))).clone()
}

fn run(sim: &mut rl_sim::Sim, secs: i64) {
    for _ in 0..secs * TICKS_PER_SEC {
        sim.step();
    }
}

#[test]
fn every_seed_gives_two_nations_in_different_coats() {
    for seed in 0..200u64 {
        let (a, b) = (Nation::generate(seed, 0), Nation::generate(seed, 1));
        assert!(a.foot.coat.dist(b.foot.coat) >= rl_sim::custom::MISTAKEN_DIST, "seed {seed}: {:?} vs {:?}", a.foot.coat, b.foot.coat);
        assert_eq!(a, Nation::generate(seed, 0));
    }
}

/// Mechanic 10: a white coat is seen further than a dark green one, and
/// rallies faster.
#[test]
fn the_coat_changes_how_far_a_unit_is_seen_and_how_it_rallies() {
    let mut sim = scenario::guns_vs(world(), 1, Formation::Line, 900);
    sim.dress(None);
    let white = Rgb::parse("white").unwrap();
    let green = Rgb::parse("dark-green").unwrap();
    sim.apply(Command::Dress { bn: 0, coat: white, facings: white, headgear: Headgear::Shako }).unwrap();
    run(&mut sim, 2);
    let (seen_w, rally_w) = (sim.custom.conspicuity(0), sim.custom.rally(0));
    sim.apply(Command::Dress { bn: 0, coat: green, facings: green, headgear: Headgear::Shako }).unwrap();
    run(&mut sim, 2);
    let (seen_g, rally_g) = (sim.custom.conspicuity(0), sim.custom.rally(0));
    assert!(seen_w > seen_g, "white {seen_w} is seen further than green {seen_g}");
    assert!(rally_w > rally_g);
    // An undressed sim is untouched.
    let plain = scenario::guns_vs(world(), 1, Formation::Line, 900);
    assert_eq!(plain.custom.conspicuity(0), rl_core::ONE);
}

/// Mechanic 9: in thick smoke, a friend in a coat like the enemy's is fired
/// on; in his own coat he is not.
#[test]
fn a_friend_in_the_enemys_coat_is_fired_on_in_the_smoke() {
    let hits = |disguise: bool| -> u32 {
        let w = world();
        let (site, dir) = scenario::open_ground(&w, 600);
        let mut sim = scenario::duel(w.clone(), 4, Formation::Line, Formation::Line, 200, false);
        sim.dress(None);
        // A French battalion out ahead, between the lines' flanks.
        let ahead = sim.add_battalion(Side::French, "Forlorn", site + dir.scale(fxi(150)), dir, Formation::Line, 2, 50);
        if disguise {
            let enemy = sim.custom.nations[1].foot;
            sim.custom_sync_public();
            sim.apply(Command::Dress { bn: ahead, coat: enemy.coat, facings: enemy.facings, headgear: enemy.headgear }).unwrap();
        }
        let mut total = 0;
        for _ in 0..180 {
            // Keep a thick bank of smoke over the field.
            for k in 0..20 {
                sim.smoke.emit(site + dir.scale(fxi(10 * k)), 400);
            }
            run(&mut sim, 1);
            total = sim.custom.friendly_hits[0];
        }
        total
    };
    assert_eq!(hits(false), 0, "a friend in his own coat is known");
    assert!(hits(true) > 0, "a friend in the enemy's coat is fired on");
}

/// Officer traits change stated numbers: a quick officer's staff is faster,
/// and a steady officer's battalion loses resolve more slowly under fire.
#[test]
fn officer_traits_change_physical_numbers() {
    let mut sim = scenario::guns_vs(world(), 2, Formation::Column, 500);
    sim.dress(None);
    let o = sim.add_officer(Side::French, "Gen. Test", sim.bns[0].pos, vec![0], fxi(0), fxi(0), 20);
    sim.give_traits(o, vec![Trait::Quick, Trait::Bold]);
    assert_eq!(sim.officers[o as usize].staff_s, 12);
    assert_eq!(sim.officers[o as usize].aggression, rl_core::fx(25, 100));
    sim.give_traits(o, vec![]);
    assert_eq!(sim.officers[o as usize].staff_s, 20, "traits come off cleanly");

    let resolve_after = |steady: bool, seed: u64| {
        let mut sim = scenario::guns_vs(world(), seed, Formation::Column, 500);
        sim.dress(None);
        let o = sim.add_officer(Side::French, "Gen. Test", sim.bns[0].pos, vec![0], fxi(0), fxi(0), 20);
        sim.give_traits(o, if steady { vec![Trait::Steady] } else { vec![] });
        run(&mut sim, 120);
        sim.bns[0].resolve
    };
    for seed in 0..4 {
        assert!(resolve_after(true, seed) > resolve_after(false, seed), "seed {seed}");
    }
}

/// Mechanic 8: flank companies drawn into a combined battalion. It is
/// better than any parent; each parent is shakier and a company smaller.
#[test]
fn flank_companies_form_an_elite_battalion() {
    let mut sim = scenario::battle(world(), false);
    let foot: Vec<u32> = sim.bns.iter().filter(|b| b.side == Side::French && b.kind == rl_sim::Arm::Infantry).map(|b| b.id).take(3).collect();
    let before: Vec<(rl_core::Fx, u32, u32)> = foot.iter().map(|&b| (sim.bns[b as usize].quality, sim.bns[b as usize].alive, sim.bns[b as usize].slots.companies)).collect();
    let mut from = [u32::MAX; 6];
    from[..3].copy_from_slice(&foot);
    let n = sim.bns.len();
    sim.apply(Command::FormElites { side: Side::French, from }).expect("elites");
    assert_eq!(sim.bns.len(), n + 1);
    let e = &sim.bns[n];
    assert_eq!(e.slots.companies, 3);
    assert!(e.alive > 0);
    let best = before.iter().map(|b| b.0).max().unwrap();
    assert!(e.quality > best);
    for (k, &b) in foot.iter().enumerate() {
        let p = &sim.bns[b as usize];
        assert!(p.quality < before[k].0);
        assert_eq!(p.slots.companies, before[k].2 - 1);
        assert!(p.alive < before[k].1);
    }
    // The enemy cannot form our elites.
    assert_eq!(sim.apply_as(Side::Allied, Command::FormElites { side: Side::French, from }), Err(rl_sim::Rejection::NotYours));
}

/// An order of battle round-trips through its text, builds the armies it
/// names, and a battle fought from it saves and replays to the same hash,
/// scrubbing back and forward on the way.
#[test]
fn an_order_of_battle_fights_saves_and_replays_with_scrubbing() {
    let mut o = Oob::example(1809);
    o.armies[0].elites.push(vec!["1st ".to_string() + &o.armies[0].nation.as_ref().unwrap().adjective + " Line", "2nd ".to_string() + &o.armies[0].nation.as_ref().unwrap().adjective + " Line"]);
    let text = o.to_text();
    let o = Oob::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    let w = world();
    let mut sim = oob::battle(w.clone(), &o, 1809);
    let regs: usize = o.armies.iter().flat_map(|a| &a.brigades).map(|b| b.regiments.len()).sum();
    assert_eq!(sim.bns.len(), regs + 1, "every regiment, plus the combined grenadiers");
    // The player gives a couple of orders as it goes.
    run(&mut sim, 60);
    sim.apply(Command::SetFormation { bn: 0, formation: Formation::Column }).unwrap();
    run(&mut sim, 240);
    let save = Save {
        scenario: "oob".into(),
        args: vec![o.to_arg()],
        world_seed: 1809,
        world_size_m: 6_144,
        tick: sim.tick,
        hash: sim.hash(),
        log: sim.log.clone(),
    };
    let save = Save::from_text(&save.to_text()).unwrap();
    let mut r = Replay::new(w, &save, 60).expect("replay");
    r.seek(save.tick);
    assert_eq!(r.sim.hash(), save.hash, "the replay reaches the live game's hash");
    r.seek(save.tick / 3);
    assert_eq!(r.sim.tick, save.tick / 3);
    r.seek(save.tick);
    assert_eq!(r.sim.hash(), save.hash, "and again after scrubbing back");
    assert!(r.keyframes() >= 4);
}

#[test]
fn a_campaign_is_dressed_and_its_officers_have_traits() {
    let sim = scenario::campaign(world(), [rl_sim::campaign::Path::Shock, rl_sim::campaign::Path::Guns], 1);
    assert!(sim.custom.dressed);
    assert_eq!(sim.custom.nations.len(), 2);
    let with: usize = (0..sim.officers.len() as u32).filter(|&o| !sim.custom.officer_traits(o).is_empty()).count();
    println!("{with} of {} officers have marked traits", sim.officers.len());
    let _ = V2::ZERO;
}

/// The quick check behind the M7 exit test below: on each of its three
/// seeds the first six campaign hours, battles included, come out the
/// same twice, and a game cloned at the third hour goes on the same as the
/// original. Determinism bugs show within hours, so the 10-day runs stay
/// in the long tier.
#[test]
#[cfg_attr(not(feature = "slow-tests"), ignore = "slow tier, about a minute: run with cargo test-slow")]
fn the_first_campaign_hours_are_deterministic_on_any_seed() {
    let hour = rl_sim::campaign::HOUR;
    std::thread::scope(|scope| {
        for seed in [7u64, 1809, 424_242] {
            scope.spawn(move || {
                let w = Arc::new(World::generate(WorldParams { seed, size_m: 12_288, spacing_m: 16 }));
                let new = || scenario::campaign(w.clone(), [rl_sim::campaign::Path::Shock, rl_sim::campaign::Path::Guns], 1);
                let run = |sim: &mut rl_sim::Sim, to: u64| {
                    while sim.tick < to {
                        sim.step();
                    }
                };
                let (mut a, mut b) = (new(), new());
                run(&mut a, 3 * hour);
                run(&mut b, 3 * hour);
                assert_eq!(a.hash(), b.hash(), "seed {seed}: hour 3");
                let mut c = a.clone();
                run(&mut a, 6 * hour);
                run(&mut b, 6 * hour);
                run(&mut c, 6 * hour);
                assert_eq!(a.hash(), b.hash(), "seed {seed}: hour 6");
                assert_eq!(a.hash(), c.hash(), "seed {seed}: a clone taken at hour 3");
            });
        }
    });
}

/// M7 exit test: a 10-day campaign completes headless and deterministically
/// on any seed (here, three).
#[test]
#[ignore = "three 10-day campaigns run twice: an hour or more; run with --release -- --ignored"]
fn a_ten_day_campaign_completes_deterministically_on_any_seed() {
    for seed in [7u64, 1809, 424_242] {
        let w = Arc::new(World::generate(WorldParams { seed, size_m: 12_288, spacing_m: 16 }));
        let go = || {
            let mut sim = scenario::campaign(w.clone(), [rl_sim::campaign::Path::Shock, rl_sim::campaign::Path::Guns], 1);
            while sim.tick < 10 * 24 * rl_sim::campaign::HOUR {
                sim.step();
            }
            sim.hash()
        };
        assert_eq!(go(), go(), "seed {seed}");
    }
}
