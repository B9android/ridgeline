//! M8 (marshal half): the grand marshal plays on belief alone, and plays
//! to win.
//!
//! The headline tests (a player who does nothing loses; the grand marshal
//! holds its own against the classic one that sees everything) take many
//! simulated weeks and are ignored by default: run them with
//! `cargo test --release -p rl_sim --test m8_marshal -- --ignored`, or
//! `ridgeline trial`.

use rl_core::V2;
use rl_sim::campaign::{HOUR, Path};
use rl_sim::marshal::{Brain, Role};
use rl_sim::trial::{Player, campaign_with, series};
use rl_sim::{Side, Sim};
use rl_world::{World, WorldParams};
use std::sync::Arc;

fn world() -> Arc<World> {
    let p = WorldParams::default();
    rl_sim::testkit::world(p.seed, p.size_m)
}

/// `vs_passive` after six hours, run once for every test in this file.
fn vs_passive_6h() -> Sim {
    rl_sim::testkit::snapshot("vs_passive_6h", || {
        let mut sim = vs_passive();
        run(&mut sim, 6);
        sim
    })
}

/// French run by the grand marshal, Allied by nobody.
fn vs_passive() -> Sim {
    campaign_with(world(), [Path::Fire, Path::Guns], [Player::Marshal(Brain::Grand), Player::Passive], 1)
}

fn run(sim: &mut Sim, hours: u64) {
    let end = sim.tick + hours * HOUR;
    while sim.tick < end {
        sim.step();
    }
}

/// The marshal's view of the enemy is what his men have reported: moving
/// the enemy army somewhere none of them can see changes nothing the
/// marshal does.
#[test]
fn the_marshal_does_not_see_what_his_men_cannot() {
    let mut a = vs_passive();
    let mut b = a.clone();
    // Shift the whole (unseen, far-off) Allied army 400 m in the second game.
    for bn in b.bns.iter_mut().filter(|x| x.side == Side::Allied) {
        bn.pos = bn.pos + V2::from_int(400, 0);
    }
    for k in 0..b.soldiers.len() {
        if b.bns[b.soldiers.bn[k] as usize].side == Side::Allied {
            b.soldiers.pos[k] = b.soldiers.pos[k] + V2::from_int(400, 0);
        }
    }
    run(&mut a, 2);
    run(&mut b, 2);
    assert!(a.belief[0].is_empty() && b.belief[0].is_empty(), "nothing of the enemy seen yet");
    let mine = |s: &Sim| -> Vec<(V2, Option<V2>, bool)> {
        s.bns.iter().filter(|x| x.side == Side::French).map(|x| (x.pos, x.dest, x.road.is_some())).collect()
    };
    assert_eq!(mine(&a), mine(&b), "French moves do not depend on unseen enemies");
    let (ca, cb) = (a.campaign.as_ref().unwrap(), b.campaign.as_ref().unwrap());
    assert_eq!(ca.marshals[0].objective, cb.marshals[0].objective);
    assert_eq!(ca.purse, cb.purse);
}

/// On the first day the marshal spends: it raises, builds, and sends men
/// out to take towns while the main army marches.
#[test]
#[cfg_attr(not(feature = "slow-tests"), ignore = "slow tier, about a minute: run with cargo test-slow")]
fn the_marshal_expands_and_spends_from_the_first_day() {
    let sim = vs_passive();
    let c = sim.campaign.as_ref().unwrap();
    let start = c.towns_held(Side::French);
    let built = |s: &Sim| -> usize {
        s.campaign.as_ref().unwrap().towns.iter().map(|t| t.built.iter().filter(|&&b| b).count() + t.works.is_some_and(|w| w.1 == Side::French) as usize).sum()
    };
    let before = built(&sim);
    let mut sim = vs_passive_6h();
    let m = &sim.campaign.as_ref().unwrap().marshals[0];
    assert!(m.roles.iter().any(|r| matches!(r.1, Role::Detached { .. } | Role::Raid { .. })), "detachments or raiders out");
    run(&mut sim, 18);
    let c = sim.campaign.as_ref().unwrap();
    assert!(c.raised[0] >= 1, "raised a regiment");
    assert!(c.raised[0] >= 2 || built(&sim) > before, "spent the rest on a second regiment or a building");
    assert!(c.towns_held(Side::French) > start, "towns taken in the first day");
}

/// A grand-marshal campaign replays: its orders are re-derived, its state
/// is hashed.
#[test]
#[cfg_attr(not(feature = "slow-tests"), ignore = "slow tier, about a minute: run with cargo test-slow")]
fn a_grand_campaign_is_deterministic() {
    let a = vs_passive_6h();
    let mut b = vs_passive();
    run(&mut b, 6);
    assert_eq!(a.hash(), b.hash());
}

/// What Elsie asked for: a player who does nothing at all loses. Over
/// eight islands, the grand marshal takes the passive side's capital in
/// at least seven within twenty days.
#[test]
#[ignore = "eight 20-day campaigns: run with --release -- --ignored"]
fn a_player_who_does_nothing_loses() {
    let seeds: Vec<u64> = (1..=8).collect();
    let results = series(&seeds, 12_288, Player::Marshal(Brain::Grand), Player::Passive, 2, 20 * 24);
    let won = results.iter().filter(|r| r.winner.is_some_and(|s| r.players[s.idx()] == "grand")).count();
    for r in &results {
        println!("{}", rl_sim::trial::line(r));
    }
    assert!(won >= 7, "the grand marshal won {won} of 8");
}

/// M8's exit test: a marshal acting on belief wins at least 40% of the
/// decided campaigns against the classic marshal, which sees everything.
#[test]
#[ignore = "eight 20-day campaigns: run with --release -- --ignored"]
fn the_grand_marshal_holds_its_own_against_one_that_sees_everything() {
    let seeds: Vec<u64> = (1..=8).collect();
    let results = series(&seeds, 12_288, Player::Marshal(Brain::Grand), Player::Marshal(Brain::Classic), 2, 20 * 24);
    let grand = results.iter().filter(|r| r.winner.is_some_and(|s| r.players[s.idx()] == "grand")).count();
    let classic = results.iter().filter(|r| r.winner.is_some_and(|s| r.players[s.idx()] == "classic")).count();
    for r in &results {
        println!("{}", rl_sim::trial::line(r));
    }
    assert!(grand * 10 >= (grand + classic) * 4, "grand {grand}, classic {classic}");
}
