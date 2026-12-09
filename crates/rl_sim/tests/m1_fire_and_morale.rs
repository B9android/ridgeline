//! M1 exit tests: geometric musketry, suppression, cohesion, resolve, shock.

use rl_sim::{Formation, Morale, Side, scenario};
use rl_world::{World, WorldParams};
use std::sync::{Arc, OnceLock};

fn world() -> Arc<World> {
    static W: OnceLock<Arc<World>> = OnceLock::new();
    W.get_or_init(|| Arc::new(World::generate(WorldParams { seed: 1809, size_m: 6_144, spacing_m: 16 }))).clone()
}

/// Exit criterion: a line beats an attacking column of equal size, from 100 m,
/// in 70 to 90% of seeds.
#[test]
fn line_beats_attacking_column_in_70_to_90_percent() {
    let mut line = 0;
    for seed in 0..100 {
        let mut sim = scenario::duel(world(), seed, Formation::Line, Formation::Column, 100, true);
        if scenario::fight(&mut sim, 1800) == Some(Side::French) {
            line += 1;
        }
    }
    assert!((70..=90).contains(&line), "line won {line} of 100");
}

/// Calibration (REDESIGN 2.1): about 2 to 5% of balls strike at 100 to 200 m.
#[test]
fn musket_hit_rate_is_in_the_historical_band() {
    for gap in [100, 150, 200] {
        let mut sim = scenario::duel(world(), 7, Formation::Line, Formation::Line, gap, false);
        for _ in 0..90 * 4 {
            sim.step();
        }
        let (s, h) = (sim.shots.iter().sum::<u64>(), sim.hits.iter().sum::<u64>());
        let pct = 100.0 * h as f64 / s.max(1) as f64;
        assert!(s > 500, "only {s} shots at {gap} m");
        assert!((1.5..=8.0).contains(&pct), "{pct:.1}% at {gap} m");
    }
}

/// Fire mostly shakes: a unit breaks long before it is destroyed.
#[test]
fn units_break_long_before_they_die() {
    let mut losses = 0;
    for seed in 0..20 {
        let mut sim = scenario::duel(world(), seed, Formation::Line, Formation::Line, 100, false);
        scenario::fight(&mut sim, 1800);
        let broken = sim.bns.iter().find(|b| b.morale == Morale::Routing).expect("someone broke");
        losses += broken.men - broken.alive;
    }
    let mean = losses as f64 / 20.0;
    assert!(mean < 600.0 * 0.3, "mean loss at breaking {mean:.0} of 600");
}

/// A mirror match is fair: neither side gains from being first in the list.
#[test]
fn mirror_match_is_fair() {
    let mut french = 0;
    for seed in 0..60 {
        let mut sim = scenario::duel(world(), seed, Formation::Line, Formation::Line, 100, false);
        if scenario::fight(&mut sim, 1800) == Some(Side::French) {
            french += 1;
        }
    }
    assert!((18..=42).contains(&french), "French won {french} of 60");
}

/// More muskets win a static firefight: a line out-shoots a column.
#[test]
fn line_outshoots_column_standing_still() {
    let mut sim = scenario::duel(world(), 3, Formation::Line, Formation::Column, 100, false);
    for _ in 0..60 * 4 {
        sim.step();
    }
    assert!(sim.shots[0] > sim.shots[1] * 2, "line {} vs column {} balls", sim.shots[0], sim.shots[1]);
}

/// Combat is deterministic, too.
#[test]
fn firefight_replays_exactly() {
    let run = || {
        let mut sim = scenario::duel(world(), 11, Formation::Line, Formation::Column, 100, true);
        scenario::fight(&mut sim, 600);
        sim.hash()
    };
    assert_eq!(run(), run());
}
