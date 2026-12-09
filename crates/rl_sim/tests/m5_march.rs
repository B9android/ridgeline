//! M5 exit tests: road columns, the sim's level of detail, deployment from
//! the march, and battles that start when columns meet.

use rl_core::{ZERO, fxi};
use rl_sim::{SoldierState, scenario};
use rl_world::{World, WorldParams};
use std::sync::{Arc, OnceLock};

fn world() -> Arc<World> {
    static W: OnceLock<Arc<World>> = OnceLock::new();
    W.get_or_init(|| Arc::new(World::generate(WorldParams { seed: 1809, size_m: 12_288, spacing_m: 16 }))).clone()
}

/// Exit criterion (REDESIGN 2.1): a corps column on one road is about 15 to
/// 25 km long and takes hours to deploy.
#[test]
fn a_corps_deploys_from_road_column_in_realistic_hours() {
    let mut cm = scenario::corps_march(world(), 4);
    let men = cm.sim.soldiers.len() as f64;
    let per_25k = cm.column_m.to_num::<f64>() / 1000.0 * 25_000.0 / men;
    assert!((15.0..=25.0).contains(&per_25k), "column {per_25k:.1} km per 25,000 men");
    let (head, all) = scenario::run_corps_march(&mut cm, 16);
    let (head, all) = (head.expect("the head arrives"), all.expect("the corps deploys"));
    let deploy = all - head;
    assert!((2.0..=6.0).contains(&deploy), "deploying took {deploy:.1} h after the head arrived");
}

/// Columns take road space: no column marches through another.
#[test]
fn columns_queue_and_never_overlap_on_the_road() {
    let mut cm = scenario::corps_march(world(), 2);
    let mut checked = 0;
    for _ in 0..3 * 3600 * 4 {
        cm.sim.step();
        if !cm.sim.tick.is_multiple_of(240) {
            continue;
        }
        // Every column follows the same road, so heads and tails compare directly.
        let mut spans: Vec<(f64, f64)> = cm
            .sim
            .bns
            .iter()
            .filter_map(|b| b.road.as_ref())
            .filter(|r| r.head > ZERO && r.head < r.route.length())
            .map(|r| (r.tail().to_num::<f64>(), r.head.to_num::<f64>()))
            .collect();
        spans.sort_by(|a, b| b.1.total_cmp(&a.1));
        for w in spans.windows(2) {
            // The one behind keeps its head off the tail of the one in front,
            // to within one stretch of road between junction points.
            assert!(w[1].1 < w[0].0 + 100.0, "head at {:.0} m runs into a tail at {:.0} m", w[1].1, w[0].0);
            checked += 1;
        }
    }
    assert!(checked > 50, "too few columns on the road together: {checked}");
}

/// Aggregation is decided by sim state alone, so twin runs agree, and an
/// aggregate's men are not stepped.
#[test]
fn level_of_detail_is_deterministic_and_aggregates_are_not_stepped() {
    let run = || {
        let mut cm = scenario::corps_march(world(), 1);
        for _ in 0..3600 * 4 {
            cm.sim.step();
        }
        cm.sim
    };
    let (a, b) = (run(), run());
    assert_eq!(a.hash(), b.hash());
    let fresh = scenario::corps_march(world(), 1).sim;
    for (i, bn) in a.bns.iter().enumerate() {
        assert!(bn.aggregated, "{} should still be an aggregate far from any enemy", bn.name);
        let k = bn.first as usize;
        assert_eq!(a.soldiers.pos[k], fresh.soldiers.pos[k], "men of unit {i} moved while aggregated");
    }
}

/// A meeting engagement: columns resolve into men when the enemy comes
/// within 3 km, and their men stand on the road behind the head.
#[test]
fn columns_resolve_into_men_when_the_enemy_is_near() {
    let mut sim = scenario::meeting(world(), 2);
    assert!(sim.bns.iter().all(|b| b.aggregated && b.road.is_some()), "both corps start as road columns");
    let mut resolved_at = None;
    for _ in 0..3 * 3600 * 4 {
        sim.step();
        if sim.bns.iter().any(|b| !b.aggregated) {
            resolved_at = Some(sim.tick);
            break;
        }
    }
    let t = resolved_at.expect("the advance guards meet within 3 hours");
    // Whoever resolved is within 3 km of an enemy, and his men are near him.
    for (i, b) in sim.bns.iter().enumerate().filter(|(_, b)| !b.aggregated) {
        assert!(sim.nearest_enemy(i) < fxi(rl_sim::march::RESOLVE_M), "{} resolved too far out", b.name);
        let far = (b.first..b.first + b.men)
            .map(|k| k as usize)
            .filter(|&k| sim.soldiers.state[k] == SoldierState::Ok)
            .map(|k| sim.soldiers.pos[k].dist(b.pos))
            .max()
            .unwrap();
        // Strung back along the road no further than the column was long.
        let length = rl_sim::march::column_length(b.kind, b.men, b.slots.companies);
        assert!(far < length + fxi(50), "{}'s men strung out {} m from the head", b.name, far);
    }
    assert!(t > 3600 * 4, "contact came implausibly soon, at tick {t}");
}

/// The meeting engagement grows into a fight on both sides. Slow: run with
/// `--ignored`.
#[test]
#[ignore]
fn a_meeting_engagement_becomes_a_battle() {
    let mut sim = scenario::meeting(world(), 2);
    for _ in 0..4 * 3600 * 4 {
        sim.step();
    }
    assert!(sim.shots[0] > 0 && sim.shots[1] > 0, "both sides fire: {:?}", sim.shots);
    assert!(sim.bns.iter().all(|b| b.road.is_none()), "every column has arrived");
}
