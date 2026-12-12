//! M11: the full doctrine tree. Every doctrine states a change to a physical
//! number or a new capability; these tests hold each one to its word, first
//! as numbers in the rules, then in the sim for the mechanics M11 added
//! (skirmish screens, rifles, horse artillery, the corps system, cavalry
//! weight, re-forming and lances, staff time, the semaphore, wagons and
//! powder). The older numbers' effects on the battle are covered by the
//! M1 to M9 tests that introduced them.

use rl_core::{Fx, V2, fx, fxi};
use rl_rules::{DOCTRINES, Loadout, Rules, Unlock, WorkKind};
use rl_sim::campaign::{HOUR, Path};
use rl_sim::{Arm, Command, Formation, Intent, Side, Sim, scenario};
use rl_world::{World, WorldParams};
use std::sync::Arc;

fn world() -> Arc<World> {
    Arc::new(World::generate(WorldParams::default()))
}

/// The baseline rules with one doctrine (and what it needs) added.
fn with(id: &str) -> Rules {
    let mut ids: Vec<&str> = Vec::new();
    fn need<'a>(id: &'a str, ids: &mut Vec<&'a str>) {
        for r in rl_rules::doctrine(id).expect("doctrine").requires {
            need(r, ids);
        }
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    need(id, &mut ids);
    Loadout::new(&ids, 99).expect("loadout").rules()
}

/// The prerequisites of `id` alone: the rules the doctrine is applied to.
fn before(id: &str) -> Rules {
    let d = rl_rules::doctrine(id).expect("doctrine");
    let mut l = Loadout::new(&[], 0).unwrap();
    fn need(id: &str, l: &mut Loadout) {
        for r in rl_rules::doctrine(id).unwrap().requires {
            need(r, l);
        }
        let _ = l.adopt(id);
    }
    for r in d.requires {
        need(r, &mut l);
    }
    l.rules()
}

/// Give a side these doctrines.
fn arm(sim: &mut Sim, side: Side, ids: &[&str]) {
    let l = Loadout::new(ids, 99).expect("loadout");
    sim.armies[side.idx()].rules = l.rules();
    sim.armies[side.idx()].loadout = l;
}

#[test]
fn every_doctrine_states_its_change_in_the_rules() {
    let f = |v: Fx| v.to_num::<f64>();
    for d in DOCTRINES {
        let (a, b) = (before(d.id), with(d.id));
        let ok = match d.id {
            "drill_quickstep" => (f(b.pace_column) / f(a.pace_column) - 1.12).abs() < 0.01 && b.change_line_column_s == 72,
            "drill_two_rank" => a.ranks == 3 && b.ranks == 2,
            "drill_square" => a.change_to_square_s == 45 && b.change_to_square_s == 29,
            "drill_musketry" => b.musket_sigma_v_mrad == 88 && b.musket_sigma_h_mrad == 16,
            "drill_veterans" => b.stress_pct == 80,
            "light_screen" => !a.has(Unlock::SkirmishScreen) && b.has(Unlock::SkirmishScreen),
            "light_rifles" => !a.has(Unlock::Riflemen) && b.has(Unlock::Riflemen),
            "art_horse" => b.has(Unlock::HorseArtillery),
            "art_emplacements" => !a.can_build(WorkKind::Battery) && b.can_build(WorkKind::Battery),
            "staff_corps" => b.has(Unlock::CorpsSystem) && (f(b.courier_speed) - 5.75).abs() < 0.01,
            "eng_sappers" => b.man_hours(WorkKind::Redoubt) == 1_680,
            "eng_redoubts" => !a.can_build(WorkKind::Redoubt) && b.can_build(WorkKind::Redoubt),
            "log_bakeries" => (f(b.cohesion_recovery) / f(a.cohesion_recovery) - 1.25).abs() < 0.01,
            "wpn_better_locks" => b.misfire_pct == 9,
            "wpn_cartridges" => (f(b.reload_s) - 25.0 * 0.85).abs() < 0.01,
            "drill_bayonet" => b.shock_pct == 130,
            "art_grand_battery" => b.gun_reload_pct == 75,
            "art_heavy_canister" => b.canister_pct == 140,
            "log_depots" => b.supply_range_m == 9_000,
            "log_forage" => b.forage_pct == 200,
            "drill_camps" => b.drill_pct == 200,
            "cav_rally" => a.cav_reform_s == 30 && b.cav_reform_s == 15,
            "cav_cuirassiers" => b.cav_shock_pct == 200,
            "cav_lancers" => b.cav_refusal_pct == 50,
            "cav_trot" => a.cav_approach_pct == 100 && b.cav_approach_pct == 160,
            "light_open_order" => a.screen_pct == 100 && b.screen_pct == 200,
            "staff_chief" => b.staff_pct == 60,
            "staff_semaphore" => b.dispatch_pct == 200,
            "log_wagons" => b.train_pct == 150,
            "eng_pioneers" => b.man_hours(WorkKind::Redoubt) == 1_344 && b.can_build(WorkKind::Battery),
            "wpn_powder" => b.musket_range == fxi(230) && b.smoke_pct == 75,
            other => panic!("doctrine {other} has no stated change in this test: add it"),
        };
        assert!(ok, "{}: the rules do not show the stated change", d.id);
    }
}

#[test]
fn every_branch_has_doctrines_and_every_doctrine_shows_its_physical_effect() {
    use rl_rules::Branch::*;
    for b in [InfantryDrill, LightTroops, Cavalry, Artillery, Staff, Logistics, Engineering, Weapons] {
        assert!(DOCTRINES.iter().filter(|d| d.branch == b).count() >= 2, "{b:?} needs at least two doctrines");
    }
    let base = Rules::baseline();
    for d in DOCTRINES {
        assert!(d.implemented(), "{} does nothing", d.id);
        let lines = before(d.id).effect_lines(d);
        assert_eq!(lines.len(), d.effects.len(), "{}", d.id);
        for l in &lines {
            if let Some((from, to)) = l.split_once(" -> ") {
                assert_ne!(from.rsplit(": ").next(), Some(to), "{}: {l} shows no change", d.id);
            }
        }
    }
    assert_eq!(base.effect_lines(rl_rules::doctrine("drill_square").unwrap()), vec!["Form square: 45 s -> 29 s".to_string()]);
}

/// Two lines standing `gap` metres apart; the French with these doctrines.
fn standoff(gap: i64, french: &[&str]) -> Sim {
    let mut sim = scenario::duel(world(), 3, Formation::Line, Formation::Line, gap, false);
    arm(&mut sim, Side::French, french);
    sim
}

fn run_s(sim: &mut Sim, s: i64) {
    for _ in 0..s * rl_sim::TICKS_PER_SEC {
        sim.step();
    }
}

#[test]
fn a_skirmish_screen_hits_beyond_musket_range() {
    // 230 m: beyond the musket's 200, inside the screen's 250.
    let mut plain = standoff(230, &[]);
    run_s(&mut plain, 120);
    assert_eq!(plain.shots, [0, 0], "no one fires at 230 m without a screen");
    let mut screened = standoff(230, &["light_screen"]);
    run_s(&mut screened, 120);
    assert!(screened.tally.screen_hits[0] > 0, "the screen hits nothing at 230 m");
    assert_eq!(screened.shots[1], 0, "the Allies, unscreened, cannot answer");
    // Only the light company fires: a sixth of the battalion.
    let fr = screened.bns.iter().position(|b| b.side == Side::French).unwrap();
    assert_eq!(screened.screen_men(fr), 100);
    // In square there is no screen.
    let mut sq = scenario::duel(world(), 3, Formation::Square, Formation::Line, 230, false);
    arm(&mut sq, Side::French, &["light_screen"]);
    run_s(&mut sq, 60);
    assert_eq!(sq.shots[0], 0);
}

#[test]
fn open_order_doubles_the_screen() {
    let one = standoff(230, &["light_screen"]);
    let two = standoff(230, &["light_screen", "light_open_order"]);
    let fr = one.bns.iter().position(|b| b.side == Side::French).unwrap();
    assert_eq!(two.screen_men(fr), 2 * one.screen_men(fr));
}

#[test]
fn rifles_reach_three_hundred_metres() {
    // 280 m: beyond the screen's 250, inside the rifle's 300.
    let mut muskets = standoff(280, &["light_screen"]);
    run_s(&mut muskets, 150);
    assert_eq!(muskets.shots[0], 0, "a musket screen does not reach 280 m");
    let mut rifles = standoff(280, &["light_screen", "light_rifles"]);
    run_s(&mut rifles, 150);
    assert!(rifles.shots[0] > 0 && rifles.tally.screen_hits[0] > 0, "rifles reach 280 m");
    assert_eq!(rifles.screen_range(Side::French), fxi(rl_rules::RIFLE_RANGE_M));
}

#[test]
fn horse_artillery_moves_at_a_trot() {
    let dist = |ids: &[&str]| {
        let mut sim = scenario::duel(world(), 3, Formation::Line, Formation::Line, 600, false);
        arm(&mut sim, Side::French, ids);
        let fr = sim.bns.iter().find(|b| b.side == Side::French).unwrap();
        let (at, back) = (fr.pos - fr.facing.scale(fxi(60)), -fr.facing);
        let g = sim.add_unit(Side::French, Arm::Artillery, "Battery", at, back, Formation::Line, 6, 8);
        sim.apply(Command::MoveTo { bn: g, to: at + back.scale(fxi(400)) }).unwrap();
        run_s(&mut sim, 60);
        sim.bns[g as usize].pos.dist(at).to_num::<f64>()
    };
    let (foot, horse) = (dist(&[]), dist(&["art_horse"]));
    assert!(horse > foot * 3.0, "horse guns {horse:.0} m in a minute, foot guns {foot:.0} m");
}

/// A squadron right in front of a French battalion in `f`.
fn charge_at(f: Formation, horse: &[&str]) -> Fx {
    let mut sim = scenario::cavalry_vs(world(), 1, f);
    arm(&mut sim, Side::Allied, horse);
    let inf = sim.bns.iter().position(|b| b.kind == Arm::Infantry).unwrap();
    let cav = sim.bns.iter().position(|b| b.kind == Arm::Cavalry).unwrap();
    let (p, face) = (sim.bns[inf].pos, sim.bns[inf].facing);
    sim.bns[cav].pos = p + face.scale(fxi(40));
    sim.bns[cav].facing = -face;
    sim.charge_odds(cav, inf)
}

#[test]
fn cuirassiers_and_lancers_change_the_odds_of_a_charge() {
    let base = charge_at(Formation::Line, &[]);
    let cuir = charge_at(Formation::Line, &["cav_cuirassiers"]);
    assert!(cuir > base, "cuirassiers {cuir} vs {base}");
    // Against a square, the bayonets turn horses away; lances less so.
    let sq = charge_at(Formation::Square, &[]);
    let lance = charge_at(Formation::Square, &["cav_rally", "cav_lancers"]);
    assert!(lance > sq, "lancers {lance} vs {sq}");
}

#[test]
fn a_squadron_that_rallies_on_the_trumpet_reforms_in_fifteen_seconds() {
    let reform = |ids: &[&str]| -> Option<u64> {
        for seed in 0..20 {
            let mut sim = scenario::cavalry_vs(world(), seed, Formation::Line);
            arm(&mut sim, Side::Allied, ids);
            let cav = sim.bns.iter().position(|b| b.kind == Arm::Cavalry).unwrap();
            for _ in 0..240 * rl_sim::TICKS_PER_SEC {
                let before = sim.tally.routs_shock[1];
                sim.step();
                if sim.tally.routs_shock[1] > before {
                    return Some(sim.bns[cav].shock_ready + 1 - sim.tick);
                }
            }
        }
        None
    };
    let tps = rl_sim::TICKS_PER_SEC as u64;
    assert_eq!(reform(&[]), Some(30 * tps));
    assert_eq!(reform(&["cav_rally"]), Some(15 * tps));
}

#[test]
fn a_chief_of_staff_turns_orders_around_sooner() {
    let wait = |ids: &[&str]| {
        let mut sim = scenario::duel(world(), 3, Formation::Line, Formation::Line, 600, false);
        arm(&mut sim, Side::French, ids);
        let fr = sim.bns.iter().find(|b| b.side == Side::French).unwrap();
        let (pos, id) = (fr.pos, fr.id);
        let o = sim.add_officer(Side::French, "Gen.", pos, vec![id], fx(5, 10), fx(5, 10), 100);
        sim.apply(Command::SetIntent { officer: o, intent: Intent::Hold { at: pos, facing: V2::from_int(0, 1), dig: false } }).unwrap();
        sim.step();
        (sim.officers[o as usize].next_think - sim.tick) / rl_sim::TICKS_PER_SEC as u64
    };
    assert_eq!(wait(&[]), 99);
    assert_eq!(wait(&["staff_chief"]), 59);
}

fn corps_campaign() -> Sim {
    let args: Vec<String> = ["shock", "guns", "1", "corps=2"].iter().map(|s| s.to_string()).collect();
    scenario::by_name(world(), "campaign", &args).expect("campaign")
}

#[test]
fn the_semaphore_doubles_dispatch_speed() {
    let ridden = |ids: &[&str]| {
        let mut sim = corps_campaign();
        arm(&mut sim, Side::French, ids);
        sim.enable_dispatches(1);
        sim.dispatch.riding.clear();
        let bn = sim.bns.iter().find(|b| b.side == Side::French).unwrap();
        let (id, at) = (bn.id, bn.pos);
        let hq = at + V2::from_int(4_000, 0);
        assert!(sim.marshal_order(Side::French, hq, Command::Halt { bn: id }));
        let order = sim.dispatch.riding.last().expect("a rider").order;
        // Quiet steps may each be a minute: count ticks, not steps.
        let end = sim.tick + 60 * rl_sim::TICKS_PER_SEC as u64;
        while sim.tick < end {
            sim.step();
        }
        let d = sim.dispatch.riding.iter().find(|d| d.order == order).expect("still riding");
        d.pos.dist(hq).to_num::<f64>()
    };
    let (plain, fast) = (ridden(&[]), ridden(&["staff_chief", "staff_semaphore"]));
    assert!((fast / plain - 2.0).abs() < 0.05, "semaphore {fast:.0} m vs {plain:.0} m in a minute");
}

#[test]
fn the_corps_system_lets_each_corps_send_its_own_orders() {
    let mut sim = corps_campaign();
    let bn = sim.bns.iter().find(|b| b.side == Side::French && b.corps == 1).expect("second corps").id;
    let cmd = Command::Halt { bn };
    let corps_hq = sim.officers[sim.corps_officer(Side::French, 1).unwrap() as usize].pos;
    let army_hq = sim.marshal_hq(Side::French);
    assert!(corps_hq.dist(army_hq) > fxi(500), "the corps stand apart: {corps_hq:?} {army_hq:?}");
    assert_eq!(sim.order_hq(Side::French, &cmd), army_hq, "without the corps system, orders ride from the army HQ");
    arm(&mut sim, Side::French, &["staff_corps"]);
    assert_eq!(sim.order_hq(Side::French, &cmd), corps_hq, "with it, from the corps commander");
}

#[test]
fn larger_wagons_carry_half_as_much_again() {
    let mut sim = corps_campaign();
    arm(&mut sim, Side::French, &["log_depots", "log_wagons"]);
    for t in sim.logistics.trains.iter_mut().filter(|t| t.side == Side::French) {
        t.bread = 0;
    }
    let end = sim.tick + 2 * HOUR;
    while sim.tick < end {
        sim.step();
    }
    let full = rl_sim::logistics::Train::FULL_BREAD * 3 / 2;
    let filled = sim.logistics.trains.iter().filter(|t| t.side == Side::French).map(|t| t.bread).max().unwrap();
    assert!(filled > rl_sim::logistics::Train::FULL_BREAD && filled <= full, "a train at its depot filled to {filled}");
}

#[test]
fn improved_powder_makes_less_smoke() {
    let smoke = |ids: &[&str]| {
        let mut sim = scenario::duel(world(), 3, Formation::Line, Formation::Line, 120, false);
        arm(&mut sim, Side::French, ids);
        arm(&mut sim, Side::Allied, ids);
        let mut emitted = 0u64;
        for _ in 0..30 * rl_sim::TICKS_PER_SEC {
            sim.step();
            emitted = emitted.max(sim.smoke.total());
        }
        (emitted, (sim.shots[0] + sim.shots[1]) as u64)
    };
    let (s0, n0) = smoke(&[]);
    let (s1, n1) = smoke(&["wpn_powder"]);
    let per = |s: u64, n: u64| s as f64 / n.max(1) as f64;
    assert!(per(s1, n1) < per(s0, n0) * 0.9, "powder smoke per shot {:.1} vs {:.1}", per(s1, n1), per(s0, n0));
}

#[test]
fn five_paths_each_take_their_own_doctrines() {
    assert_eq!(Path::ALL.len(), 5);
    for p in Path::ALL {
        let l = scenario::path_loadout(p, scenario::DUEL_BUDGET);
        assert!(!l.picked.is_empty(), "{} affords nothing", p.name());
        assert_eq!(Path::parse(p.name()), Some(p));
    }
    let light = scenario::path_loadout(Path::Light, scenario::DUEL_BUDGET).rules();
    assert!(light.has(Unlock::SkirmishScreen) && light.has(Unlock::Riflemen));
    let horse = scenario::path_loadout(Path::Horse, scenario::DUEL_BUDGET).rules();
    assert!(horse.cav_shock_pct > 100 && horse.cav_refusal_pct < 100);
}

/// M11 exit: every path against every other, 50 seeds a pairing. Each wins
/// 40-60% of its decided duels against the field and leads on its own
/// measure: fire the musket's share of kills, shock the share of breaks by
/// the charge, guns the gun kills per duel, light the hits from beyond
/// musket range, horse the battalions broken by cavalry per duel.
#[test]
#[ignore = "500 duels to dusk (about an hour on 4 cores): run with --release -- --ignored"]
fn five_doctrine_paths_balance_and_each_leads_its_measure() {
    let stats = scenario::path_round_robin_of(world(), &Path::ALL, 50, 12 * 3600);
    for p in Path::ALL {
        let s = &stats[p as usize];
        println!(
            "{:<6} won {:>3} lost {:>3} ({:.0}%) musket {:.0}% shock {:.0}% guns/g {:.0} screen {:.1}% horse/g {:.2}",
            p.name(),
            s.won,
            s.lost,
            100.0 * s.win_share(),
            100.0 * s.musket_share(),
            100.0 * s.shock_share(),
            s.guns as f64 / s.games as f64,
            100.0 * s.screen_share(),
            s.horse_per_game()
        );
    }
    for (a, b, wa, wb, n) in scenario::pairings(&stats) {
        println!("  {a} vs {b}: {wa}-{wb} ({} drawn)", n - wa - wb);
    }
    for p in Path::ALL {
        let w = stats[p as usize].win_share();
        assert!((0.4..=0.6).contains(&w), "{} wins {:.0}% against the field", p.name(), 100.0 * w);
    }
    let lead = |p: Path, f: &dyn Fn(&scenario::PathStats) -> f64| {
        let me = f(&stats[p as usize]);
        for q in Path::ALL.into_iter().filter(|&q| q != p) {
            assert!(me > f(&stats[q as usize]), "{} should lead {} on its measure", p.name(), q.name());
        }
    };
    lead(Path::Fire, &|s| s.musket_share());
    lead(Path::Shock, &|s| s.shock_share());
    lead(Path::Guns, &|s| s.guns as f64 / s.games.max(1) as f64);
    lead(Path::Light, &|s| s.screen_share());
    lead(Path::Horse, &|s| s.horse_per_game());
}

