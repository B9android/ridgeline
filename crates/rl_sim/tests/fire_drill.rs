//! Fire control, the musket drill, closing the ranks, and where shot strikes.

use rl_sim::drill::Stage;
use rl_sim::{Command, Drill, FireMode, Formation, ImpactKind, SoldierState, scenario};
use rl_world::{World, WorldParams};
use std::sync::{Arc, OnceLock};

fn world() -> Arc<World> {
    static W: OnceLock<Arc<World>> = OnceLock::new();
    W.get_or_init(|| Arc::new(World::generate(WorldParams { seed: 1809, size_m: 6_144, spacing_m: 16 }))).clone()
}

/// Ticks on which battalion `bn` fired, over `secs` seconds, and the men
/// that fired on each.
fn firing_ticks(sim: &mut rl_sim::Sim, bn: usize, secs: u64) -> Vec<(u64, usize)> {
    let mut out = Vec::new();
    for _ in 0..secs * 4 {
        let t = sim.tick;
        sim.step();
        let b = &sim.bns[bn];
        let n = (b.first..b.first + b.men).filter(|&k| sim.soldiers.fired[k as usize] == t).count();
        if n > 0 {
            out.push((t, n));
        }
    }
    out
}

#[test]
fn a_volley_goes_off_together_and_at_will_does_not() {
    // At will: after the opening discharge the fire spreads out over the ticks.
    let mut sim = scenario::duel(world(), 3, Formation::Line, Formation::Line, 120, false);
    let at_will = firing_ticks(&mut sim, 0, 60);
    assert!(at_will.len() > 40, "fire at will is ragged: {} ticks with fire", at_will.len());

    // By volley: a few big discharges, every one on the word of command.
    let mut sim = scenario::duel(world(), 3, Formation::Line, Formation::Line, 120, false);
    sim.apply(Command::SetFire { bn: 0, mode: FireMode::Volley }).expect("valid");
    let volleys = firing_ticks(&mut sim, 0, 60);
    assert!((2..=8).contains(&volleys.len()), "volleys: {volleys:?}");
    let firing_men = {
        let b = &sim.bns[0];
        (b.first..b.first + b.men).filter(|&k| b.slots.can_fire(b.formation, sim.soldiers.slot[k as usize])).count()
    };
    for &(_, n) in &volleys[1..] {
        assert!(n * 100 >= firing_men * 60, "a volley of {n} from {firing_men} in the firing ranks");
    }
}

#[test]
fn by_rank_the_ranks_take_turns() {
    let mut sim = scenario::duel(world(), 5, Formation::Line, Formation::Line, 120, false);
    sim.apply(Command::SetFire { bn: 0, mode: FireMode::ByRank }).expect("valid");
    let mut ranks = Vec::new();
    for _ in 0..90 * 4 {
        let t = sim.tick;
        // Ranks as they stood when the word was given (they close up after).
        let before: Vec<u32> = (0..sim.soldiers.len()).map(|k| sim.rank_of(k)).collect();
        sim.step();
        let b = &sim.bns[0];
        let fired: Vec<u32> = (b.first..b.first + b.men).filter(|&k| sim.soldiers.fired[k as usize] == t).map(|k| before[k as usize]).collect();
        if fired.len() > 5 {
            let r = fired[0];
            assert!(fired.iter().all(|&x| x == r), "one rank at a time");
            ranks.push(r);
        }
    }
    assert!(ranks.len() >= 4, "rank volleys: {ranks:?}");
    // Turn and turn about, except that a rank which loads first goes first.
    assert!(ranks.contains(&0) && ranks.contains(&1), "both ranks fire: {ranks:?}");
}

#[test]
fn the_drill_walks_through_the_manual() {
    let mut sim = scenario::duel(world(), 9, Formation::Line, Formation::Line, 120, false);
    sim.apply(Command::SetFire { bn: 0, mode: FireMode::Volley }).expect("valid");
    let mut seen = std::collections::BTreeSet::new();
    let mut stages = std::collections::BTreeSet::new();
    for _ in 0..60 * 4 {
        sim.step();
        let b = &sim.bns[0];
        stages.insert(b.fire.stage as u8);
        for k in (b.first..b.first + b.men).step_by(7) {
            seen.insert(sim.drill(k as usize, 0.5).step_name());
        }
    }
    for step in ["present", "make ready", "half-cock and prime", "cast about and load", "draw rammer and ram", "return rammer"] {
        assert!(seen.contains(step), "no man seen at '{step}': {seen:?}");
    }
    assert_eq!(stages.len(), 3, "loading, make ready and present all seen");
    assert_eq!(Stage::Loading as u8, 0);
    // Cavalry and the fallen are never in the drill.
    let k = (0..sim.soldiers.len()).find(|&k| sim.soldiers.state[k] == SoldierState::Down).expect("someone fell");
    assert_eq!(sim.drill(k, 0.0), Drill::Shoulder);
}

#[test]
fn ranks_close_over_the_fallen() {
    let mut sim = scenario::duel(world(), 11, Formation::Line, Formation::Line, 100, false);
    for _ in 0..40 * 4 {
        sim.step();
    }
    for b in sim.bns.clone() {
        let lost = b.men - b.alive;
        assert!(lost > 5, "{} lost only {lost}", b.name);
        // Every living man in a distinct slot, the front rank full.
        let live: Vec<usize> = (b.first..b.first + b.men).map(|k| k as usize).filter(|&k| sim.soldiers.state[k] == SoldierState::Ok).collect();
        let mut slots: Vec<u32> = live.iter().map(|&k| sim.soldiers.slot[k]).collect();
        slots.sort_unstable();
        slots.dedup();
        assert_eq!(slots.len(), live.len(), "slots distinct");
        let front = live.iter().filter(|&&k| sim.rank_of(k) == 0).count();
        let files = (b.slots.companies * b.slots.per_company.div_ceil(b.slots.ranks)) as usize;
        // Ranks close every two seconds; allow for men fallen since.
        assert!(front + 8 >= files.min(live.len().div_ceil(2)), "{}: {front} in the front rank of {files} files, {} standing", b.name, live.len());
    }
}

#[test]
fn shot_leaves_impacts() {
    let mut sim = scenario::guns_vs(world(), 2, Formation::Column, 600);
    let mut kinds = std::collections::BTreeSet::new();
    for _ in 0..90 * 4 {
        sim.step();
        for m in &sim.impacts {
            kinds.insert(format!("{:?}", m.kind));
        }
        assert!(sim.impacts.iter().all(|m| sim.tick - m.tick <= rl_sim::IMPACT_TTL + 1));
    }
    assert!(kinds.contains(&format!("{:?}", ImpactKind::Graze)), "{kinds:?}");
}

#[test]
fn fire_orders_save_and_replay() {
    let mut sim = scenario::duel(world(), 4, Formation::Line, Formation::Line, 120, false);
    let start = sim.clone();
    sim.apply(Command::SetFire { bn: 1, mode: FireMode::ByRank }).expect("valid");
    for _ in 0..30 * 4 {
        sim.step();
    }
    let again = rl_sim::Sim::replay(start, &sim.log, sim.tick);
    assert_eq!(again.hash(), sim.hash());
    assert_eq!(again.bns[1].fire.mode, FireMode::ByRank);
}
