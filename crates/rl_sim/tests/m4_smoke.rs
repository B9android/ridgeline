//! M4 tests: the smoke field is sim state. It drifts downwind, thins, blinds
//! spotters and spoils aim, and it is deterministic.

use rl_core::{ONE, V2, ZERO, fx, fxi};
use rl_sim::smoke::{CELL_M, GUN_PUFF, SmokeField};
use rl_sim::{Formation, scenario};
use rl_world::{World, WorldParams};
use std::sync::{Arc, OnceLock};

fn world() -> Arc<World> {
    static W: OnceLock<Arc<World>> = OnceLock::new();
    W.get_or_init(|| Arc::new(World::generate(WorldParams { seed: 1809, size_m: 6_144, spacing_m: 16 }))).clone()
}

fn centroid(f: &SmokeField) -> (f32, f32) {
    let (mut sx, mut sy, mut sd) = (0.0, 0.0, 0.0);
    for (x, y, d) in f.densest(usize::MAX, 1) {
        let (cx, cy) = f.cell_centre(x, y);
        sx += cx * d as f32;
        sy += cy * d as f32;
        sd += d as f32;
    }
    (sx / sd, sy / sd)
}

#[test]
fn smoke_drifts_downwind_and_thins() {
    let centre = V2::from_int(3000, 3000);
    let mut f = SmokeField::new(centre, 42);
    for _ in 0..4 {
        f.emit(centre, GUN_PUFF);
    }
    let before = f.total();
    let (x0, y0) = centroid(&f);
    for t in 0..240 {
        f.step(t, 4);
    }
    let (x1, y1) = centroid(&f);
    let (wx, wy) = f.wind.to_f32();
    // A minute of wind moves the cloud the way the wind blows (to within a cell).
    let moved = (x1 - x0) * wx + (y1 - y0) * wy;
    let expect = (wx * wx + wy * wy) * 60.0;
    assert!(moved > expect - CELL_M as f32 * 2.0, "moved {moved} along the wind, expected about {expect}");
    assert!(f.total() < before, "smoke must thin: {} then {}", before, f.total());
}

#[test]
fn thick_smoke_blinds_and_clear_air_does_not() {
    let centre = V2::from_int(3000, 3000);
    let mut f = SmokeField::new(centre, 1);
    let (a, b) = (centre - V2::from_int(200, 0), centre + V2::from_int(200, 0));
    assert_eq!(f.obscuration(a, b), ZERO);
    // A bank of gun smoke across the line of sight.
    for k in -2..=2 {
        f.emit(centre + V2::new(fxi(k * CELL_M), ZERO), GUN_PUFF);
    }
    let o = f.obscuration(a, b);
    assert!(o >= fx(9, 10), "five cells of gun smoke should all but blind: {o}");
    assert!(o <= ONE);
}

#[test]
fn a_firefight_fills_the_field_and_replays_identically() {
    let run = || {
        let mut sim = scenario::duel(world(), 3, Formation::Line, Formation::Line, 120, false);
        for _ in 0..240 {
            sim.step();
        }
        (sim.smoke.total(), sim.hash())
    };
    let (total, hash) = run();
    assert!(total > 0, "a minute of volleys must leave smoke");
    assert_eq!(run(), (total, hash));
}
