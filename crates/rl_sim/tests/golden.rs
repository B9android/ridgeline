//! Golden hash trajectories: short runs whose state hash at each checkpoint
//! must match `tests/golden/<name>.txt`. They pin the sim's behaviour, so
//!
//! - a refactor or a speed-up proves it changed nothing in seconds, and
//! - a determinism break (or a platform difference) shows up at once, at the
//!   first checkpoint where it happens, instead of after an hour-long twin run.
//!
//! A change that is meant to alter the sim re-blesses the files:
//! `RIDGELINE_BLESS=1 cargo test --release -p rl_sim --test golden`, and the
//! PR says why the hashes moved. See docs/TESTING.md.

use rl_sim::campaign::{HOUR, Path};
use rl_sim::testkit::{golden, run_to, world};
use rl_sim::{Formation, Sim, TICKS_PER_SEC, scenario};

fn trace(sim: &mut Sim, every: u64, until: u64) -> Vec<(String, u64)> {
    let mut out = vec![(format!("t{}", sim.tick), sim.hash())];
    let mut next = sim.tick + every;
    while next <= until {
        run_to(sim, next);
        out.push((format!("t{}", sim.tick), sim.hash()));
        next += every;
    }
    out
}

/// M1 tactics: a column assaults a line. Every 10 s for 4 minutes.
#[test]
fn golden_line_against_column() {
    let mut sim = scenario::duel(world(1809, 6_144), 3, Formation::Line, Formation::Column, 100, true);
    let s = 10 * TICKS_PER_SEC as u64;
    golden::check("line_against_column", &trace(&mut sim, s, 24 * s));
}

/// M6/S2: a doctrine duel, every 30 s for 10 minutes of battle.
#[test]
fn golden_doctrine_duel() {
    let mut sim = scenario::doctrine_duel(world(1809, 6_144), 2, [Path::Fire, Path::Guns]);
    let s = 30 * TICKS_PER_SEC as u64;
    golden::check("doctrine_duel", &trace(&mut sim, s, 20 * s));
}

/// The campaign: quiet minute-steps, columns resolving near the enemy, and
/// the first hours of the first battle (seed 1809, 12 km, shock against
/// guns). Hourly to hour 8, then every 10 minutes to hour 9.
#[test]
fn golden_campaign_to_the_first_battle() {
    let mut sim = scenario::campaign(world(1809, 12_288), [Path::Shock, Path::Guns], 1);
    let mut points = trace(&mut sim, HOUR, 8 * HOUR);
    points.extend(trace(&mut sim, HOUR / 6, 9 * HOUR).into_iter().skip(1));
    golden::check("campaign_1809", &points);
}
