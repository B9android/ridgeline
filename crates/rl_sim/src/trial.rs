//! Headless campaign trials: marshal against marshal, or a marshal against
//! a player who does nothing, to measure the AI. A campaign is won by
//! taking the enemy's capital (as in the game).

use crate::campaign::{Building, HOUR, Path};
use crate::marshal::Brain;
use crate::{Side, Sim, scenario};
use rl_world::{World, WorldParams};
use std::sync::Arc;

/// Who runs one side of a trial: a marshal with a brain, or nobody (a
/// player who gives no orders at all).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Player {
    Passive,
    Marshal(Brain),
}

impl Player {
    pub fn name(self) -> &'static str {
        match self {
            Player::Passive => "passive",
            Player::Marshal(b) => b.name(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct TrialResult {
    pub world_seed: u64,
    pub players: [&'static str; 2],
    pub paths: [&'static str; 2],
    /// The side that took the other's capital, if either did.
    pub winner: Option<Side>,
    /// Hours the campaign ran.
    pub hours: u64,
    pub towns: [usize; 2],
    pub men: [u32; 2],
    pub raised: [u32; 2],
    pub doctrines: [usize; 2],
    pub buildings: [usize; 2],
    pub retreats: [u32; 2],
    pub lost: [u32; 2],
    /// Hour of the first town each side took (u64::MAX: none).
    pub first_town_h: [u64; 2],
}

/// A campaign on the island of `world_seed` with these players and paths.
pub fn campaign_with(world: Arc<World>, paths: [Path; 2], players: [Player; 2], divisions: u32) -> Sim {
    let mut sim = scenario::campaign(world, paths, divisions);
    let c = sim.campaign.as_mut().expect("campaign");
    c.marshals.retain(|m| players[m.side.idx()] != Player::Passive);
    for m in &mut c.marshals {
        if let Player::Marshal(b) = players[m.side.idx()] {
            m.brain = b;
        }
    }
    sim
}

/// Run a campaign until a capital falls or `max_hours` pass.
pub fn run_trial(world_seed: u64, size_m: i64, paths: [Path; 2], players: [Player; 2], divisions: u32, max_hours: u64) -> TrialResult {
    let world = Arc::new(World::generate(WorldParams { seed: world_seed, size_m, spacing_m: 16 }));
    let mut sim = campaign_with(world, paths, players, divisions);
    let homes = sim.campaign.as_ref().expect("campaign").homes;
    let mut winner = None;
    let mut first = [u64::MAX; 2];
    let trace = std::env::var("RL_TRACE").is_ok();
    let wall = std::time::Instant::now();
    while sim.tick < max_hours * HOUR {
        let before = sim.tick;
        sim.step();
        // M9: a quiet step covers a whole minute, so test for an hour crossed.
        if sim.tick / HOUR > before / HOUR {
            let c = sim.campaign.as_ref().expect("campaign");
            if trace && (sim.tick / HOUR).is_multiple_of(3) {
                let mut s = format!("[{world_seed} h{} {:.0}s]", sim.tick / HOUR, wall.elapsed().as_secs_f64());
                for side in Side::BOTH {
                    let i = side.idx();
                    let men: u32 = sim.bns.iter().filter(|b| b.side == side).map(|b| b.alive).sum();
                    let resolved: u32 = sim.bns.iter().filter(|b| b.side == side && !b.aggregated).map(|b| b.alive).sum();
                    let p = c.purse[i];
                    s += &format!(" | {} men {men} ({resolved} resolved) towns {} raised {} purse {}r/{}m", ["Fr", "Al"][i], c.towns_held(side), c.raised[i], p.recruits, p.money);
                    if let Some(m) = c.marshals.iter().find(|m| m.side == side) {
                        let obj = m.objective.map(|t| c.towns[t as usize].name.as_str()).unwrap_or("-");
                        s += &format!(" obj {obj} fight {} roles {} intel {}", m.fighting, m.roles.len(), m.intel.len());
                        if let (Some(h), Some(cp)) = (c.homes[side.foe().idx()], sim.army_centre(side)) {
                            let t = &c.towns[h as usize];
                            let near = sim.bns.iter().filter(|b| b.side == side && b.alive > 0 && b.pos.dist(t.pos) < rl_core::fxi(800)).count();
                            let foes = sim.bns.iter().filter(|b| b.side != side && b.alive > 0 && b.pos.dist(t.pos) < rl_core::fxi(800)).count();
                            s += &format!(" foe-capital {} at {}m (ours within 800m {near}, theirs {foes})", t.name, t.pos.dist(cp).to_num::<i64>());
                        }
                    }
                }
                eprintln!("{s}");
            }
            for s in Side::BOTH {
                if first[s.idx()] == u64::MAX && c.taken[s.idx()] > 0 {
                    first[s.idx()] = sim.tick / HOUR;
                }
            }
            winner = Side::BOTH.into_iter().find(|&s| homes[s.foe().idx()].is_some_and(|h| c.towns[h as usize].owner == Some(s)));
            if winner.is_some() {
                break;
            }
        }
    }
    let c = sim.campaign.as_ref().expect("campaign");
    let mut r = TrialResult {
        world_seed,
        players: players.map(Player::name),
        paths: paths.map(Path::name),
        winner,
        hours: sim.tick / HOUR,
        first_town_h: first,
        ..TrialResult::default()
    };
    for s in Side::BOTH {
        let i = s.idx();
        r.towns[i] = c.towns_held(s);
        r.men[i] = sim.bns.iter().filter(|b| b.side == s).map(|b| b.alive).sum();
        r.lost[i] = sim.bns.iter().filter(|b| b.side == s).map(|b| b.men - b.alive).sum();
        r.raised[i] = c.raised[i];
        r.doctrines[i] = sim.armies[i].loadout.picked.len();
        r.buildings[i] = c
            .towns
            .iter()
            .filter(|t| t.owner == Some(s))
            .map(|t| Building::ALL.iter().filter(|&&b| t.has(b)).count())
            .sum();
        r.retreats[i] = c.retreats[i];
    }
    r
}

/// Many trials on all cores: `a` against `b`, sides alternating with the
/// seed, paths cycling. The result does not depend on how work is split.
pub fn series(seeds: &[u64], size_m: i64, a: Player, b: Player, divisions: u32, max_hours: u64) -> Vec<TrialResult> {
    let jobs: Vec<(u64, [Player; 2], [Path; 2])> = seeds
        .iter()
        .enumerate()
        .map(|(k, &seed)| {
            let pa = Path::ALL[k % 3];
            let pb = Path::ALL[(k / 3 + k) % 3];
            if k % 2 == 0 { (seed, [a, b], [pa, pb]) } else { (seed, [b, a], [pb, pa]) }
        })
        .collect();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(jobs.len().max(1));
    let mut out: Vec<(usize, TrialResult)> = std::thread::scope(|sc| {
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                let jobs = &jobs;
                sc.spawn(move || {
                    jobs.iter()
                        .enumerate()
                        .skip(t)
                        .step_by(threads)
                        .map(|(k, &(seed, players, paths))| {
                            let r = run_trial(seed, size_m, paths, players, divisions, max_hours);
                            eprintln!("  {}", line(&r));
                            (k, r)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().expect("trial thread")).collect()
    });
    out.sort_by_key(|r| r.0);
    out.into_iter().map(|r| r.1).collect()
}

/// One trial as a line of text.
pub fn line(r: &TrialResult) -> String {
    let who = |i: usize| format!("{} ({})", r.players[i], r.paths[i]);
    let result = match r.winner {
        Some(s) => format!("{} took the capital on day {:.1}", who(s.idx()), r.hours as f64 / 24.0),
        None => format!("no decision in {} days", r.hours / 24),
    };
    format!(
        "seed {:>5}: French {} vs Allied {}: {result} | towns {}-{} men {}-{} raised {}-{} doctrines {}-{} buildings {}-{} lost {}-{} retreats {}-{}",
        r.world_seed,
        who(0),
        who(1),
        r.towns[0],
        r.towns[1],
        r.men[0],
        r.men[1],
        r.raised[0],
        r.raised[1],
        r.doctrines[0],
        r.doctrines[1],
        r.buildings[0],
        r.buildings[1],
        r.lost[0],
        r.lost[1],
        r.retreats[0],
        r.retreats[1],
    )
}
