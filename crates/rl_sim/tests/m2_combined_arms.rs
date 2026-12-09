//! M2 exit tests: round shot with ricochet, canister, cavalry shock.
//! "Square beats cavalry and loses to guns, measured over 100 seeds, with no
//! lookup table": both come from geometry (bayonets facing the charge; balls
//! passing through rank after rank of a dense block).

use rl_core::{V2, fxi};
use rl_sim::{Formation, Side, scenario};
use rl_world::{World, WorldParams};
use std::sync::{Arc, OnceLock};

fn world() -> Arc<World> {
    static W: OnceLock<Arc<World>> = OnceLock::new();
    W.get_or_init(|| Arc::new(World::generate(WorldParams { seed: 1809, size_m: 6_144, spacing_m: 16 }))).clone()
}

fn holds_against_cavalry(f: Formation, seeds: u64) -> u32 {
    (0..seeds)
        .filter(|&seed| {
            let mut sim = scenario::cavalry_vs(world(), seed, f);
            scenario::fight(&mut sim, 600) != Some(Side::Allied)
        })
        .count() as u32
}

/// (seeds in which the infantry routed, men lost, balls fired)
fn under_guns(f: Formation, seeds: u64) -> (u32, u32, u64) {
    let mut out = (0, 0, 0);
    for seed in 0..seeds {
        let mut sim = scenario::guns_vs(world(), seed, f, 500);
        scenario::fight(&mut sim, 900);
        out.0 += sim.side_broken(Side::French) as u32;
        out.1 += 600 - sim.standing(Side::French);
        out.2 += sim.shots[Side::Allied.idx()];
    }
    out
}

#[test]
fn square_beats_cavalry() {
    let held = holds_against_cavalry(Formation::Square, 100);
    assert!(held >= 90, "square held in {held} of 100");
}

#[test]
fn line_caught_by_cavalry_on_its_flank_breaks() {
    let held = holds_against_cavalry(Formation::Line, 50);
    assert!(held <= 15, "line held in {held} of 50");
}

#[test]
fn square_loses_to_guns() {
    let (routed, lost, balls) = under_guns(Formation::Square, 100);
    assert!(routed >= 70, "square routed in only {routed} of 100");
    let (_, line_lost, line_balls) = under_guns(Formation::Line, 20);
    let per_ball = lost as f64 / balls as f64;
    let line_per_ball = line_lost as f64 / line_balls as f64;
    // On hard, level ground a ricocheting ball takes about two men from a
    // three-deep line and three or four from a square. (The old 0.45 for a
    // line came from one lucky stretch of ground: on the other hard ground
    // of the old island the same code gave 2.1 to 2.3.)
    assert!(per_ball > 1.5 * line_per_ball, "square {per_ball:.2} vs line {line_per_ball:.2} men per ball");
}

#[test]
fn round_shot_ricochets_on_hard_ground_and_buries_in_soft() {
    let w = world();
    let sim = scenario::guns_vs(w.clone(), 0, Formation::Line, 500);
    // The hardest open stretch (no ploughland on it at all).
    let (_, dir) = scenario::open_ground(&w, 600);
    let site = scenario::open_ground_ranked(&w, 600).iter().find(|c| c.0 == 0).expect("hard open ground").3;
    let from = site + dir.scale(fxi(600));
    let z0 = w.height_at(from) + fxi(1);
    // Fired back along the open grass: first graze at 200 m, then hops.
    let path = sim.ball_path(from, -dir, z0, fxi(200));
    assert!(path.len() > 400, "ball stopped at {} m on grass", path.len());
    // Some hop must rise clear of the ground after the first graze.
    let hop = (210..path.len()).any(|d| path[d] - w.height_at(from - dir.scale(fxi(d as i64))) > fxi(1));
    assert!(hop, "no ricochet hop");
    // Into ploughland or marsh, if the island has some: the ball buries at its graze.
    let soft = (0..w.size_m()).step_by(97).find_map(|y| {
        (0..w.size_m()).step_by(89).map(|x| V2::from_int(x, y)).find(|p| {
            matches!(w.ground_at(*p), rl_world::Ground::Field | rl_world::Ground::Marsh) && w.height_at(*p) > fxi(1)
        })
    });
    if let Some(p) = soft {
        let start = p - dir.scale(fxi(150));
        let z = w.height_at(start) + fxi(30);
        let buried = sim.ball_path(start, dir, z, fxi(150));
        assert!(buried.len() < 200, "ball ran {} m on soft ground", buried.len());
    }
}

#[test]
fn guns_and_cavalry_replay_exactly() {
    let run = |cav: bool| {
        let mut sim = if cav { scenario::cavalry_vs(world(), 5, Formation::Line) } else { scenario::guns_vs(world(), 5, Formation::Column, 300) };
        scenario::fight(&mut sim, 600);
        sim.hash()
    };
    assert_eq!(run(true), run(true));
    assert_eq!(run(false), run(false));
}
