//! Fixes from the M1-M6 mechanics review: ammunition resupply, sieges and
//! raids, drafts and the drill cap, belief that forgets, side checks on
//! commands, and doctrines that do nothing kept off the menu.

use rl_core::{V2, fx, fxi};
use rl_sim::campaign::{HOUR, drill_cap};
use rl_sim::command::{BELIEF_TICKS, Contact};
use rl_sim::{Arm, Command, Formation, Rejection, Side, Sim, SoldierState, scenario};
use rl_world::{World, WorldParams};
use std::sync::Arc;

fn world() -> Arc<World> {
    Arc::new(World::generate(WorldParams::default()))
}

/// A campaign with the French in the player's hands (no French marshal).
fn campaign() -> Sim {
    let args: Vec<String> = ["shock", "guns", "1", "play"].iter().map(|s| s.to_string()).collect();
    scenario::by_name(world(), "campaign", &args).expect("campaign")
}

fn french_foot(sim: &Sim) -> usize {
    sim.bns.iter().position(|b| b.side == Side::French && b.kind == Arm::Infantry).unwrap()
}

fn hold_still(sim: &mut Sim, b: usize, hours: u64) {
    let pos = sim.bns[b].pos;
    let end = sim.tick + hours * HOUR;
    while sim.tick <= end {
        sim.bns[b].pos = pos;
        sim.bns[b].dest = None;
        sim.bns[b].road = None;
        sim.step();
    }
}

#[test]
fn ammunition_is_refilled_in_supply_out_of_contact() {
    let mut sim = campaign();
    let b = french_foot(&sim);
    let (first, men) = (sim.bns[b].first as usize, sim.bns[b].men as usize);
    sim.soldiers.ammo[first..first + men].fill(0);
    hold_still(&mut sim, b, 1);
    assert!(sim.bns[b].supplied, "a battalion at its home town is supplied");
    let full = sim.rules(Side::French).cartridges as u16;
    assert!((first..first + men).filter(|&k| sim.soldiers.state[k] == SoldierState::Ok).all(|k| sim.soldiers.ammo[k] == full));
}

#[test]
#[cfg_attr(not(feature = "slow-tests"), ignore = "slow tier, about a minute: run with cargo test-slow")]
fn horse_alone_raids_a_town_but_cannot_take_it() {
    let mut sim = campaign();
    // The Allied town furthest from any Allied unit.
    let c = sim.campaign.as_ref().unwrap();
    let (t, pos) = c
        .towns
        .iter()
        .enumerate()
        .filter(|(_, t)| t.owner == Some(Side::Allied))
        .max_by_key(|(_, t)| sim.bns.iter().filter(|b| b.side == Side::Allied).map(|b| b.pos.dist(t.pos)).min().unwrap())
        .map(|(i, t)| (i, t.pos))
        .expect("an Allied town");
    let horse = sim.bns.iter().position(|b| b.side == Side::French && b.kind == Arm::Cavalry).unwrap();
    sim.bns[horse].pos = pos;
    hold_still(&mut sim, horse, 8);
    let town = &sim.campaign.as_ref().unwrap().towns[t];
    assert_eq!(town.owner, Some(Side::Allied), "horse cannot take a town");
    assert!(town.raided > 0, "but it cuts the town off");
    assert!(town.siege.is_none());
}

#[test]
#[cfg_attr(not(feature = "slow-tests"), ignore = "slow tier, about a minute: run with cargo test-slow")]
fn foot_weaker_than_the_garrison_cannot_take_a_town() {
    let mut sim = campaign();
    let c = sim.campaign.as_ref().unwrap();
    let (t, pos, garrison) =
        c.towns.iter().enumerate().find(|(_, t)| t.owner.is_none()).map(|(i, t)| (i, t.pos, t.garrison)).expect("a neutral town");
    let b = french_foot(&sim);
    // Thin the battalion below the garrison.
    let (first, men) = (sim.bns[b].first as usize, sim.bns[b].men as usize);
    let mut alive = sim.bns[b].alive;
    for state in &mut sim.soldiers.state[first..first + men] {
        if alive < garrison {
            break;
        }
        *state = SoldierState::Gone;
        alive -= 1;
    }
    sim.bns[b].alive = alive;
    sim.bns[b].pos = pos;
    hold_still(&mut sim, b, 8);
    assert_eq!(sim.campaign.as_ref().unwrap().towns[t].owner, None);
}

#[test]
fn drafts_refill_a_depleted_battalion_with_raw_men() {
    let mut sim = campaign();
    let b = french_foot(&sim);
    let first = sim.bns[b].first as usize;
    sim.soldiers.state[first..first + 100].fill(SoldierState::Down);
    sim.bns[b].alive -= 100;
    sim.bns[b].quality = fx(12, 10);
    let (alive, recruits) = (sim.bns[b].alive, sim.campaign.as_ref().unwrap().purse[0].recruits);
    hold_still(&mut sim, b, 2);
    let gained = sim.bns[b].alive - alive;
    assert!(gained > 0, "drafts arrive");
    assert!(sim.campaign.as_ref().unwrap().purse[0].recruits < recruits + 100, "drafts are paid for in recruits");
    assert!(sim.bns[b].quality < fx(12, 10), "raw men dilute a veteran battalion");
}

#[test]
fn camp_drill_stops_at_the_cap() {
    let mut sim = campaign();
    let b = french_foot(&sim);
    sim.bns[b].quality = fx(995, 1000);
    hold_still(&mut sim, b, 8);
    let cap = drill_cap(sim.rules(Side::French).drill_pct);
    assert_eq!(cap, fxi(1));
    assert!(sim.bns[b].quality > fx(995, 1000), "drill still improves the men");
    assert!(sim.bns[b].quality <= cap, "but stops at the line standard");
}

#[test]
fn headquarters_forgets_old_contacts() {
    let mut sim = scenario::battle(world(), false);
    // A ghost: horse reported long ago, next to a French battalion.
    let horse = sim.bns.iter().position(|b| b.side == Side::Allied && b.kind == Arm::Cavalry).unwrap() as u32;
    let b = french_foot(&sim);
    let ghost = Contact { bn: horse, kind: Arm::Cavalry, pos: sim.bns[b].pos + V2::from_int(0, 50), strength: 200, seen: 0, routing: false, formation: rl_sim::Formation::Line, shaken: false };
    sim.belief[Side::French.idx()].retain(|c| c.bn != horse);
    sim.belief[Side::French.idx()].push(ghost);
    for _ in 0..BELIEF_TICKS + 100 {
        sim.step();
    }
    assert!(sim.belief.iter().flatten().all(|c| sim.tick - c.seen < BELIEF_TICKS + 100));
    assert!(!sim.belief[Side::French.idx()].iter().any(|c| c.bn == horse && c.seen == 0), "the ghost is gone");
}

#[test]
fn players_cannot_order_the_other_side() {
    let mut sim = scenario::battle(world(), false);
    let theirs = sim.bns.iter().position(|b| b.side == Side::Allied).unwrap() as u32;
    let ours = french_foot(&sim) as u32;
    assert_eq!(sim.apply_as(Side::French, Command::Halt { bn: theirs }), Err(Rejection::NotYours));
    assert_eq!(sim.apply_as(Side::French, Command::SetFormation { bn: theirs, formation: Formation::Square }), Err(Rejection::NotYours));
    assert_eq!(sim.apply_as(Side::French, Command::Halt { bn: ours }), Ok(()));
    let len = sim.log.len();
    let _ = sim.apply_as(Side::French, Command::Halt { bn: theirs });
    assert_eq!(sim.log.len(), len, "refused commands are not logged");
}

#[test]
fn works_must_be_laid_out_near_the_side_s_troops() {
    let mut sim = scenario::battle(world(), false);
    let near = sim.bns[french_foot(&sim)].pos + V2::from_int(30, 0);
    let far = sim.bns.iter().filter(|b| b.side == Side::Allied).map(|b| b.pos).next().unwrap();
    let facing = V2::from_int(0, 1);
    let kind = rl_rules::WorkKind::Trench;
    assert_eq!(sim.apply(Command::PlaceWork { side: Side::French, kind, pos: near, facing }), Ok(()));
    // Far from every French unit (the Allied line is 800 m off; go past it).
    let beyond = far + (far - near).norm().scale(fxi(1500));
    assert_eq!(sim.apply(Command::PlaceWork { side: Side::French, kind, pos: beyond, facing }), Err(Rejection::TooFar));
}

#[test]
fn doctrines_that_do_nothing_are_not_offered() {
    // M11 made the last placeholders (screen, rifles, horse guns, corps)
    // real: every doctrine is offered now, and adopting one works.
    let l = rl_rules::Loadout::new(&[], 0).unwrap();
    for id in ["art_horse", "light_screen", "staff_corps"] {
        assert!(rl_rules::doctrine(id).unwrap().implemented());
        assert!(l.available().iter().any(|d| d.id == id));
    }
    let mut sim = campaign();
    sim.campaign.as_mut().unwrap().purse[0].points = 10;
    let ix = rl_rules::DOCTRINES.iter().position(|d| d.id == "art_horse").unwrap() as u8;
    assert_eq!(sim.apply(Command::Adopt { side: Side::French, doctrine: ix }), Ok(()));
    assert!(sim.rules(Side::French).has(rl_rules::Unlock::HorseArtillery));
}
