//! The training ground (`docs/TRAINING.md`): each drill's pass criteria.
//!
//! A drill that exposes a mechanic not yet working is kept here with its
//! criteria, marked `#[ignore = "known broken: ..."]`, so the programme shows
//! what is left to fix. Fixing the mechanic means removing the `ignore`.

use rl_core::{fx, fxi};
use rl_sim::training::{self, Drill, men_in_deep_water, men_off_slots, men_overlapping, range_card};
use rl_sim::{Formation, Morale, Side, Sim, TICKS_PER_SEC, scenario, testkit};

fn drill(d: Drill) -> Sim {
    let mut sim = training::drill(training::ground(), d).unwrap_or_else(|| panic!("the training ground has ground for {}", d.name()));
    training::standard_orders(&mut sim);
    sim
}

#[test]
fn every_drill_builds_and_loads_by_name() {
    for d in Drill::ALL {
        let sim = scenario::by_name(training::ground(), "training", &[d.name().to_string()]);
        assert!(sim.is_some(), "drill {} builds on the training ground", d.name());
        // The drills still build on a generated island too.
        assert!(training::drill(testkit::world(1809, 12_288), d).is_some(), "drill {} builds on island 1809", d.name());
        assert_eq!(Drill::parse(d.name()), Some(d));
    }
}

/// Stage 1: a battalion marches 300 m in column, halts, and is dressed.
#[test]
fn parade_march_and_halt_dressed() {
    let mut sim = drill(Drill::Parade);
    let goal = sim.training.as_ref().and_then(|t| t.goal).expect("a marker");
    let arrived = training::run_until(&mut sim, 600, |s| s.bns[0].dest.is_none()).expect("arrives within ten minutes");
    // 300 m at the column's 1.25 m/s is four minutes; allow wheeling and ground.
    assert!(arrived < 360, "took {arrived} s to march 300 m");
    assert!(sim.bns[0].pos.dist(goal) < fxi(3), "halted on the marker");
    // Half a minute after the halt every man is in his place.
    training::run_until(&mut sim, 30, |_| false);
    let off = men_off_slots(&sim, 0, fxi(2));
    assert_eq!(off, 0, "{off} men not dressed in their ranks 30 s after the halt");
}

/// Stage 2: line to square in the drill-book time, then back to line.
#[test]
fn formations_square_and_back() {
    let mut sim = drill(Drill::Formations);
    let secs = sim.rules(Side::French).change_to_square_s;
    let formed = training::run_until(&mut sim, 300, |s| s.bns[0].formation == Formation::Square && s.bns[0].changing.is_none())
        .expect("forms square");
    assert!(formed <= secs + 1, "square took {formed} s, the drill book says {secs}");
    training::run_until(&mut sim, 30, |_| false);
    let off = men_off_slots(&sim, 0, fxi(2));
    assert!(off <= 6, "{off} men not in the square's faces 30 s after forming");
    sim.apply(rl_sim::Command::SetFormation { bn: 0, formation: Formation::Line }).expect("line");
    training::run_until(&mut sim, 300, |s| s.bns[0].formation == Formation::Line && s.bns[0].changing.is_none()).expect("forms line");
    training::run_until(&mut sim, 45, |_| false);
    let off = men_off_slots(&sim, 0, fxi(2));
    assert!(off <= 6, "{off} men not in line 45 s after forming");
}

/// Stage 3: the firing range. The dummies take hits and never fall, the
/// battalion fires and reloads at the drill book's rate, and keeps its nerve.
#[test]
fn range_dummies_take_hits_and_never_fall() {
    let mut sim = drill(Drill::Range);
    let men = sim.bns[1].men;
    training::run_until(&mut sim, 180, |_| false);
    let card = range_card(&sim, 0);
    assert_eq!(sim.bns[1].alive, men, "a dummy fell");
    assert_eq!(sim.bns[1].morale, Morale::Steady, "a dummy wavered");
    assert!(card.hits > 0, "no ball struck the dummies in three minutes: {card:?}");
    // The two firing ranks of 600 men in line: 400 muskets. A 25 s reload
    // (plus up to 8 s fumbling) gives 5 to 7 rounds each in three minutes.
    let firing = 400;
    let per_man = card.rounds as f64 / firing as f64;
    assert!((4.5..=7.5).contains(&per_man), "{per_man:.1} rounds a musket in three minutes: {card:?}");
    // At 100 m a battalion at drill hits with a few balls in a hundred.
    assert!((1.0..=15.0).contains(&card.hit_pct()), "hit rate {:.1}%: {card:?}", card.hit_pct());
    // Nobody shot back: the battalion is as steady as it started.
    assert_eq!(sim.bns[0].morale, Morale::Steady);
    assert_eq!(sim.bns[0].alive, sim.bns[0].men);
}

/// Stage 3b: by battalion volley, the muskets go off together on the word.
#[test]
fn range_volleys_go_off_together() {
    let mut sim = drill(Drill::Range);
    sim.apply(rl_sim::Command::SetFire { bn: 0, mode: rl_sim::FireMode::Volley }).expect("volley");
    let mut bursts = Vec::new();
    for _ in 0..180 * TICKS_PER_SEC {
        sim.step();
        let t = sim.tick - 1;
        let b = &sim.bns[0];
        let n = (b.first..b.first + b.men).filter(|&k| sim.soldiers.fired[k as usize] == t).count();
        if n > 0 {
            bursts.push(n);
        }
    }
    assert!(bursts.len() >= 4, "only {} volleys in three minutes", bursts.len());
    let big = bursts.iter().filter(|&&n| n >= 150).count();
    assert!(big * 2 >= bursts.len(), "volleys should be most of the firing ranks at once: {bursts:?}");
}

/// Stage 4: round the pond. No man may wade into a lake.
#[test]

fn pond_no_man_wades_a_lake() {
    let mut sim = drill(Drill::Pond);
    let mut worst = 0;
    let arrived = training::run_until(&mut sim, 1800, |s| {
        worst = worst.max(men_in_deep_water(s, 0));
        s.bns[0].dest.is_none()
    });
    assert_eq!(worst, 0, "{worst} men stood in the lake at once");
    assert!(arrived.is_some(), "never reached the far side");
}

/// Stage 5: over the bridge. No man may wade a deep river.
#[test]

fn river_crossed_by_the_bridge() {
    let mut sim = drill(Drill::River);
    let mut worst = 0;
    let arrived = training::run_until(&mut sim, 1800, |s| {
        worst = worst.max(men_in_deep_water(s, 0));
        s.bns[0].dest.is_none()
    });
    assert_eq!(worst, 0, "{worst} men stood in deep water at once");
    assert!(arrived.is_some(), "never reached the far bank");
}

/// Stage 6: two battalions swap places head-on without marching through
/// each other.
#[test]
fn passing_ranks_never_interpenetrate() {
    let mut sim = drill(Drill::Passing);
    let mut worst = 0;
    let done = training::run_until(&mut sim, 900, |s| {
        if s.tick.is_multiple_of(8) {
            worst = worst.max(men_overlapping(s, 0, 1, fx(6, 10)));
        }
        s.bns[0].dest.is_none() && s.bns[1].dest.is_none()
    });
    assert!(done.is_some(), "the battalions never reached each other's places");
    assert!(worst <= 10, "{worst} men stood inside the other battalion's ranks at once");
}

/// Stage 6, the other half: a battalion sent past a halted friend goes round
/// it, and one sent onto the friend's own ground halts short of it.
#[test]
fn a_halted_friend_is_gone_round_not_through() {
    use rl_sim::Command;
    let mut sim = drill(Drill::Passing);
    let (a, b) = (sim.bns[0].pos, sim.bns[1].pos);
    let beyond = b + (b - a).norm().scale(fxi(150));
    sim.apply(Command::MoveTo { bn: 0, to: beyond }).expect("move");
    let mut worst = 0;
    let done = training::run_until(&mut sim, 900, |s| {
        if s.tick.is_multiple_of(8) {
            worst = worst.max(men_overlapping(s, 0, 1, fx(6, 10)));
        }
        s.bns[0].dest.is_none()
    });
    assert!(done.is_some(), "never got past the halted battalion");
    assert!(worst <= 10, "{worst} men marched through the halted battalion's ranks");
    assert!(sim.bns[0].pos.dist(beyond) < fxi(5), "stopped {} m short of the far marker", sim.bns[0].pos.dist(beyond));
    // Now onto the friend's own ground: it halts short, it does not barge in.
    sim.apply(Command::MoveTo { bn: 0, to: sim.bns[1].pos }).expect("move");
    let mut worst = 0;
    let done = training::run_until(&mut sim, 900, |s| {
        if s.tick.is_multiple_of(8) {
            worst = worst.max(men_overlapping(s, 0, 1, fx(6, 10)));
        }
        s.bns[0].dest.is_none()
    });
    assert!(done.is_some(), "never halted");
    assert!(worst <= 10, "{worst} men pushed into the halted battalion's ranks");
}

/// Stage 7: the musket duel. Two lines by volley at 150 m reach a decision
/// within twenty minutes, and the loser loses by fire, not by luck alone.
#[test]
fn volley_duel_reaches_a_decision() {
    let mut sim = drill(Drill::Volley);
    let men = sim.bns[0].men;
    let decided = training::run_until(&mut sim, 1200, |s| s.bns.iter().any(|b| b.morale == Morale::Routing));
    assert!(decided.is_some(), "neither line broke in twenty minutes");
    let fallen = (men - sim.bns[0].alive) + (men - sim.bns[1].alive);
    assert!(fallen >= 20, "a line broke after only {fallen} men fell between them");
}


/// The practice tools: spawn units and dummies, set the hour and the sky,
/// refill and remove; logged, so a save replays them; refused in a battle.
#[test]
fn practice_tools_work_save_and_are_refused_outside_training() {
    use rl_sim::training::Practice;
    use rl_sim::{Arm, Command, Rejection};
    let mut sim = drill(Drill::Parade);
    let start = sim.clone();
    let at = sim.bns[0].pos + rl_core::V2::from_int(0, 300);
    let facing = rl_core::V2::from_int(0, -1);
    for kind in [Arm::Infantry, Arm::Cavalry, Arm::Artillery] {
        sim.apply(Command::Practice(Practice::Spawn { side: Side::Allied, kind, at, facing })).expect("spawn");
    }
    sim.apply(Command::Practice(Practice::Dummy { at: at + rl_core::V2::from_int(300, 0), facing })).expect("dummy");
    assert_eq!(sim.bns.len(), 5);
    assert!(sim.is_dummy(4));
    sim.apply(Command::Practice(Practice::Hour { hour: 19 })).expect("hour");
    assert_eq!(sim.time_of_day_s() / 3600 % 24, 19);
    sim.apply(Command::Practice(Practice::Sky { sky: 3 })).expect("rain");
    training::run_until(&mut sim, 120, |_| false);
    // A spawned foe fights: the French take fire; refilling makes them whole.
    sim.apply(Command::Practice(Practice::Remove { bn: 2 })).expect("remove the guns");
    assert_eq!(sim.bns[2].alive, 0);
    training::run_until(&mut sim, 60, |_| false);
    sim.apply(Command::Practice(Practice::Refill { bn: 0 })).expect("refill");
    assert_eq!(sim.bns[0].alive, sim.bns[0].men);
    assert_eq!(sim.bns[0].morale, Morale::Steady);
    training::run_until(&mut sim, 5, |_| false);
    // Saved and loaded, the log rebuilds the same state.
    let save = rl_sim::save::Save {
        scenario: "training".into(),
        args: vec!["parade".into()],
        world_seed: 1,
        world_size_m: rl_world::training::SIZE_M,
        tick: sim.tick,
        hash: sim.hash(),
        log: sim.log.clone(),
    };
    let text = save.to_text();
    let back = rl_sim::save::Save::from_text(&text).expect("parses");
    assert_eq!(back.log, sim.log);
    let replayed = Sim::replay(start, &back.log, back.tick);
    assert_eq!(replayed.hash(), sim.hash(), "a drill with practice tools replays exactly");
    // In a battle the tools are refused.
    let mut battle = scenario::duel(testkit::world(1809, 12_288), 1, Formation::Line, Formation::Line, 150, false);
    assert_eq!(battle.apply(Command::Practice(Practice::Hour { hour: 5 })), Err(Rejection::NotTraining));
}

/// Stages 4 and 5 on a generated island too: the routes round water are
/// not a property of the hand-laid map.
#[test]
fn water_drills_hold_on_island_1809() {
    for d in [Drill::Pond, Drill::River] {
        let mut sim = training::drill(testkit::world(1809, 12_288), d).expect("island 1809 has the ground");
        training::standard_orders(&mut sim);
        let mut worst = 0;
        let arrived = training::run_until(&mut sim, 1800, |s| {
            worst = worst.max(men_in_deep_water(s, 0));
            s.bns[0].dest.is_none()
        });
        assert_eq!(worst, 0, "{}: {worst} men stood in deep water at once", d.name());
        assert!(arrived.is_some(), "{}: never arrived", d.name());
    }
}
