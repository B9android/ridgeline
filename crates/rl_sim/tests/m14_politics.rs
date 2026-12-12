//! M14 (first slice): national will, war aims, standing, demands and
//! patrons' missions. See `politics.rs`.
//!
//! Most tests run a quiet campaign: the player's side, and no marshal on
//! the other, so no battle slows the clock.

use rl_sim::campaign::HOUR;
use rl_sim::politics::{DAY, GovKind, Interest, Reply, Stakes, Task, TaskState, Terms, WILL_FULL};
use rl_sim::{Command, Rejection, Side, Sim, scenario};
use rl_world::{World, WorldParams};
use std::sync::Arc;

fn world() -> Arc<World> {
    Arc::new(World::generate(WorldParams::default()))
}

fn play(w: Arc<World>) -> Sim {
    let args: Vec<String> = ["shock", "guns", "1", "play"].iter().map(|s| s.to_string()).collect();
    scenario::by_name(w, "campaign", &args).expect("campaign")
}

/// The player's campaign with the enemy's marshal sent home: no battles.
fn quiet(w: Arc<World>) -> Sim {
    let mut sim = play(w);
    sim.campaign.as_mut().unwrap().marshals.clear();
    sim
}

fn run_to(sim: &mut Sim, tick: u64) {
    while sim.tick < tick {
        sim.step();
    }
}

fn pol(sim: &Sim) -> &rl_sim::politics::Politics {
    sim.campaign.as_ref().unwrap().politics.as_ref().unwrap()
}

fn pol_mut(sim: &mut Sim) -> &mut rl_sim::politics::Politics {
    sim.campaign.as_mut().unwrap().politics.as_mut().unwrap()
}

fn home(sim: &Sim, side: Side) -> u32 {
    sim.campaign.as_ref().unwrap().homes[side.idx()].unwrap()
}

fn task(id: u32, patron: Option<u32>, interest: Interest, deadline: u64) -> Task {
    Task {
        id,
        side: Side::French,
        patron,
        interest,
        suggestion: None,
        issued: 0,
        deadline,
        reward: Stakes { recruits: 77, standing: 3, ..Stakes::default() },
        penalty: Stakes { standing: -6, ..Stakes::default() },
        reply: None,
        state: TaskState::Open,
        base: 0,
        progress: 0,
        halved: false,
        text: String::new(),
    }
}

#[test]
fn politics_are_drawn_from_the_seed_and_the_island() {
    let w = world();
    let (a, b) = (play(w.clone()), play(w));
    let (pa, pb) = (pol(&a), pol(&b));
    assert_eq!(pa.govs, pb.govs, "the same seed draws the same governments and aims");
    assert_eq!(pa.patrons, pb.patrons);
    assert_eq!(a.hash(), b.hash());
    for s in Side::BOTH {
        let g = pa.gov(s);
        assert_eq!(g.will, WILL_FULL);
        assert!(!g.aims.is_empty(), "{s:?} goes to war for something");
    }
    assert!(!pa.patrons.is_empty(), "the towns have people in them");
    assert_eq!(pa.writes_to, [true, false], "letters go to the player, not to a marshal");
}

#[test]
fn the_capital_writes_to_the_player_after_the_first_days() {
    let mut sim = quiet(world());
    run_to(&mut sim, DAY + HOUR);
    assert!(pol(&sim).tasks.is_empty(), "nothing is asked on the first day");
    run_to(&mut sim, 4 * DAY + HOUR);
    let p = pol(&sim);
    assert!(p.tasks.iter().any(|t| t.patron.is_none() && t.side == Side::French), "a demand from the capital");
    assert!(p.tasks.iter().all(|t| t.side == Side::French), "none to the marshal's side");
    assert!(p.open_tasks(Side::French).filter(|t| t.patron.is_none()).count() <= 1, "one demand at a time");
    for t in &p.tasks {
        assert!(!t.text.is_empty() && t.deadline > t.issued, "every letter says what and by when");
    }
}

#[test]
fn a_result_that_passes_the_test_meets_the_task_answered_or_not() {
    let mut sim = quiet(world());
    let h = home(&sim, Side::French);
    // The army stands at home: a garrison of two hours there is met in two.
    pol_mut(&mut sim).tasks.push(task(0, Some(0), Interest::Garrison { town: h, hours: 2 }, 3 * DAY));
    let before = sim.campaign.as_ref().unwrap().purse[0].recruits;
    run_to(&mut sim, 3 * HOUR + 1);
    let t = &pol(&sim).tasks[0];
    assert_eq!(t.state, TaskState::Met, "met without an answer");
    assert!(sim.campaign.as_ref().unwrap().purse[0].recruits >= before + 77, "the reward is paid");
    assert!(pol(&sim).ledger.iter().any(|e| e.cause == rl_sim::politics::Cause::TaskMet(0) && e.standing == 3));
}

#[test]
fn declining_costs_no_more_than_the_letter_said() {
    let mut sim = quiet(world());
    let far = home(&sim, Side::Allied);
    pol_mut(&mut sim).tasks.push(task(0, None, Interest::Hold { town: far }, 5 * DAY));
    pol_mut(&mut sim).tasks.push(task(1, Some(0), Interest::Reach { town: far }, 5 * DAY));
    let before = pol(&sim).gov(Side::French).standing;
    sim.apply(Command::Answer { side: Side::French, task: 1, reply: Reply::Decline }).expect("decline a patron");
    assert_eq!(pol(&sim).gov(Side::French).standing, before, "declining a patron costs nothing at home");
    sim.apply(Command::Answer { side: Side::French, task: 0, reply: Reply::Decline }).expect("decline the capital");
    let drop = before - pol(&sim).gov(Side::French).standing;
    assert!(drop == 6 || drop == 3, "the stated cost, or half with a good reason: {drop}");
    assert_eq!(pol(&sim).tasks[0].state, TaskState::Declined);
    assert_eq!(
        sim.apply(Command::Answer { side: Side::French, task: 0, reply: Reply::Accept }),
        Err(Rejection::Busy),
        "a letter is answered once"
    );
    assert_eq!(sim.apply(Command::Answer { side: Side::French, task: 9, reply: Reply::Accept }), Err(Rejection::NoSuchTask));
    assert_eq!(
        sim.apply_as(Side::Allied, Command::Answer { side: Side::French, task: 0, reply: Reply::Accept }),
        Err(Rejection::NotYours)
    );
}

#[test]
fn another_town_may_serve_a_need_for_a_place() {
    let mut sim = quiet(world());
    let (h, far) = (home(&sim, Side::French), home(&sim, Side::Allied));
    let other = (0..sim.campaign.as_ref().unwrap().towns.len() as u32)
        .find(|&t| t != far && sim.campaign.as_ref().unwrap().towns[t as usize].owner != Some(Side::French))
        .unwrap();
    pol_mut(&mut sim).tasks.push(task(0, None, Interest::Hold { town: far }, 5 * DAY));
    pol_mut(&mut sim).tasks.push(task(1, Some(0), Interest::Reach { town: far }, 5 * DAY));
    assert_eq!(
        sim.apply(Command::Answer { side: Side::French, task: 1, reply: Reply::Instead { town: other } }),
        Err(Rejection::Locked),
        "a patron wants what they asked for"
    );
    assert_eq!(
        sim.apply(Command::Answer { side: Side::French, task: 0, reply: Reply::Instead { town: h } }),
        Err(Rejection::Locked),
        "a town already ours is no answer"
    );
    sim.apply(Command::Answer { side: Side::French, task: 0, reply: Reply::Instead { town: other } }).expect("instead");
    let t = &pol(&sim).tasks[0];
    assert_eq!(t.interest, Interest::Hold { town: other });
    assert!(!t.halved, "a general in favour is taken at their word");
}

#[test]
fn a_spent_nation_sues_for_peace() {
    let mut sim = quiet(world());
    pol_mut(&mut sim).govs[1].will = 240;
    run_to(&mut sim, DAY + HOUR);
    let peace = pol(&sim).peace.expect("peace");
    assert_eq!(peace.sues, Side::Allied);
    assert_eq!(peace.terms, Terms::Dictated, "a wide gap in will: the winner names the terms");
    assert_eq!(peace.winner(), Some(Side::French));
}

#[test]
fn the_fall_of_a_capital_breaks_the_will_and_ends_in_capitulation() {
    let mut sim = quiet(world());
    let cap = home(&sim, Side::Allied);
    pol_mut(&mut sim).govs[1].will = 500;
    // Taken in the night: the town is ours at dawn.
    run_to(&mut sim, DAY - 2 * HOUR);
    sim.campaign.as_mut().unwrap().towns[cap as usize].owner = Some(Side::French);
    run_to(&mut sim, DAY + HOUR);
    let p = pol(&sim);
    assert!(p.gov(Side::Allied).capital_lost);
    assert!(p.gov(Side::Allied).will <= 200, "the capital costs 300: {}", p.gov(Side::Allied).will);
    assert_eq!(p.peace.map(|x| x.terms), Some(Terms::Capitulation));
}

#[test]
fn three_battles_lost_running_bring_a_recall() {
    let mut sim = quiet(world());
    pol_mut(&mut sim).govs[0].losing_streak = 3;
    run_to(&mut sim, DAY + HOUR);
    let p = pol(&sim);
    assert!(p.gov(Side::French).recalled);
    assert!(p.ledger.iter().any(|e| e.cause == rl_sim::politics::Cause::Recalled));
}

#[test]
fn an_assembly_counts_the_dead_dearer_than_an_emperor() {
    let mut sim = quiet(world());
    pol_mut(&mut sim).govs[0].kind = GovKind::Assembly;
    pol_mut(&mut sim).govs[1].kind = GovKind::Emperor;
    // The same losses on each side.
    for side in Side::BOTH {
        let mut left = 1200u32;
        for b in sim.bns.iter_mut().filter(|b| b.side == side) {
            let n = left.min(b.alive / 2);
            b.alive -= n;
            left -= n;
        }
        assert_eq!(left, 0);
    }
    run_to(&mut sim, DAY + HOUR);
    let p = pol(&sim);
    let (a, e) = (p.gov(Side::French).will, p.gov(Side::Allied).will);
    assert!(a < e, "assembly {a}, emperor {e}");
}

#[test]
fn standing_moves_only_for_logged_causes_and_a_campaign_with_answers_replays() {
    let w = world();
    let mut sim = quiet(w.clone());
    run_to(&mut sim, 3 * DAY + HOUR);
    let open: Vec<u32> = pol(&sim).open_tasks(Side::French).map(|t| t.id).collect();
    assert!(!open.is_empty(), "letters by day three");
    sim.apply(Command::Answer { side: Side::French, task: open[0], reply: Reply::Accept }).expect("accept");
    run_to(&mut sim, 6 * DAY + HOUR);
    // Standing: the start plus every logged change.
    let p = pol(&sim);
    for s in Side::BOTH {
        let logged: i32 = p.ledger.iter().filter(|e| e.side == s).map(|e| e.standing).sum();
        assert_eq!(p.gov(s).standing, rl_sim::politics::STANDING_START + logged, "{s:?}");
        let will: i32 = p.ledger.iter().filter(|e| e.side == s).map(|e| e.will).sum();
        assert_eq!(p.gov(s).will, WILL_FULL + will, "{s:?}");
    }
    let replayed = Sim::replay(quiet(w), &sim.log, sim.tick);
    assert_eq!(replayed.hash(), sim.hash());
}
