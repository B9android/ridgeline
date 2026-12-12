//! Territory: towns that fall to a siege, the reasons a town does not fall,
//! and provinces held by holding their seat and half their towns.

use rl_core::V2;
use rl_sim::campaign::{HOUR, Town};
use rl_sim::territory::{Province, TownState, town_state};
use rl_sim::{Command, Side, Sim, scenario};
use rl_world::{World, WorldParams};
use std::sync::Arc;

fn world() -> Arc<World> {
    Arc::new(World::generate(WorldParams::default()))
}

fn village() -> Town {
    Town::new("Testa".into(), V2::from_int(0, 0), 1)
}

#[test]
fn the_state_of_a_town_says_why_it_does_or_does_not_fall() {
    let t = village(); // garrison 150, 4 hours
    let fr = |foot, horse| -> [(u32, u32); 2] { [(foot, horse), (0, 0)] };
    assert_eq!(town_state(&t, [(0, 0), (0, 0)]), TownState::Quiet);
    assert_eq!(town_state(&t, fr(600, 0)), TownState::Siege { by: Side::French, hours: 0, of: 4 });
    assert_eq!(town_state(&t, fr(120, 0)), TownState::TooFew { by: Side::French, men: 120, garrison: 150 });
    assert_eq!(town_state(&t, fr(0, 120)), TownState::HorseOnly { by: Side::French });
    // Their foot near: contested.
    assert_eq!(town_state(&t, [(600, 0), (300, 0)]), TownState::Contested);
    // A few of their scouts do not stop our siege; horse as strong as our foot does.
    assert_eq!(town_state(&t, [(600, 0), (0, 60)]), TownState::Siege { by: Side::French, hours: 0, of: 4 });
    assert_eq!(town_state(&t, [(600, 0), (0, 600)]), TownState::Contested);
    // Hours held carry into the state.
    let mut t2 = village();
    t2.siege = Some((Side::French, 3));
    assert_eq!(town_state(&t2, fr(600, 0)), TownState::Siege { by: Side::French, hours: 3, of: 4 });
    let mut held = village();
    held.owner = Some(Side::French);
    assert_eq!(town_state(&held, fr(600, 0)), TownState::Holding);
    // Every state has words for the player.
    assert!(TownState::TooFew { by: Side::French, men: 120, garrison: 150 }.describe(|_| "French").contains("garrison of 150"));
}

#[test]
fn a_province_is_held_by_its_seat_and_half_its_towns() {
    let mut towns: Vec<Town> = (0..4).map(|_| village()).collect();
    let p = Province { name: "the County of Testa".into(), seat: 0, towns: vec![0, 1, 2, 3], centre: (0, 0), owner: None };
    assert_eq!(p.holder(&towns), None);
    // Three of four towns, but not the seat: not held.
    for k in 1..4 {
        towns[k].owner = Some(Side::French);
    }
    assert_eq!(p.holder(&towns), None);
    assert_eq!(p.wanting(&towns, Side::French), (true, 0));
    // The seat and one more (half): held.
    towns[0].owner = Some(Side::French);
    towns[2].owner = Some(Side::Allied);
    towns[3].owner = None;
    assert_eq!(p.holder(&towns), Some(Side::French));
    // The seat alone, of four: not yet.
    towns[1].owner = None;
    assert_eq!(p.holder(&towns), None);
    assert_eq!(p.wanting(&towns, Side::French), (false, 1));
}

#[test]
fn every_town_lies_in_one_province_and_each_seat_in_its_own() {
    let sim = scenario::campaign(world(), [rl_sim::campaign::Path::Shock, rl_sim::campaign::Path::Guns], 1);
    let c = sim.campaign.as_ref().unwrap();
    let seats = sim.world.settlements.iter().filter(|s| s.rank == 0).count();
    assert_eq!(c.provinces.len(), seats, "a province round each chartered town");
    for (i, _) in c.towns.iter().enumerate() {
        let n = c.provinces.iter().filter(|p| p.towns.contains(&(i as u32))).count();
        assert!(n <= 1, "town {i} in {n} provinces");
    }
    for p in &c.provinces {
        assert!(p.towns.contains(&p.seat), "{} holds its seat", p.name);
        assert_eq!(c.province_of(p.seat), c.provinces.iter().position(|q| q.seat == p.seat));
    }
    let placed: usize = c.provinces.iter().map(|p| p.towns.len()).sum();
    assert!(placed * 10 >= c.towns.len() * 9, "nearly every town is in a province: {placed} of {}", c.towns.len());
}

/// The sandbox's capture stage, played as a player would: order the
/// battalion into the village and wait.
#[test]
fn the_capture_drill_is_won_by_marching_in_and_waiting() {
    let mut sim: Sim = scenario::by_name(world(), "capture", &[]).expect("capture drill");
    let t = scenario::capture_drill_target(&sim);
    let pos = sim.campaign.as_ref().unwrap().towns[t as usize].pos;
    assert_eq!(sim.campaign.as_ref().unwrap().towns[t as usize].owner, None);
    // Horse alone: raid, not take.
    sim.apply(Command::MoveTo { bn: 1, to: pos }).unwrap();
    while sim.bns[1].pos.dist(pos) > rl_core::fxi(200) && sim.tick < 2 * HOUR {
        sim.step();
    }
    assert_eq!(sim.town_state(t), Some(TownState::HorseOnly { by: Side::French }));
    // Then the foot.
    sim.apply(Command::MoveTo { bn: 0, to: pos }).unwrap();
    let mut saw_siege = false;
    while sim.campaign.as_ref().unwrap().towns[t as usize].owner.is_none() && sim.tick < 12 * HOUR {
        sim.step();
        saw_siege |= matches!(sim.town_state(t), Some(TownState::Siege { hours: 1.., .. }));
    }
    let c = sim.campaign.as_ref().unwrap();
    assert_eq!(c.towns[t as usize].owner, Some(Side::French), "taken within 12 h ({:?})", sim.town_state(t));
    assert!(saw_siege, "the siege showed its progress on the way");
    assert!(c.events.iter().any(|&(_, town, s)| town == t && s == Side::French));
    // The same drill is the same every time.
    let again: Sim = scenario::by_name(world(), "capture", &[]).unwrap();
    assert_eq!(scenario::capture_drill_target(&again), t);
}

#[test]
fn taking_a_seat_and_half_its_province_wins_the_province() {
    let mut sim: Sim = scenario::by_name(world(), "capture", &[]).unwrap();
    // Find a province of at least two towns (its seat may be walled: up to
    // 12 h of siege) and give the French all but
    // the seat; then take the seat by siege.
    let c = sim.campaign.as_ref().unwrap();
    let k = c.provinces.iter().position(|p| p.towns.len() >= 2).expect("a province of two towns");
    let p = c.provinces[k].clone();
    let seat_pos = c.towns[p.seat as usize].pos;
    let c = sim.campaign.as_mut().unwrap();
    for &t in &p.towns {
        if t != p.seat {
            c.towns[t as usize].owner = Some(Side::French);
        }
    }
    c.towns[p.seat as usize].garrison = 10;
    while sim.tick < 20 * HOUR && sim.campaign.as_ref().unwrap().provinces[k].owner.is_none() {
        sim.bns[0].pos = seat_pos;
        sim.bns[0].dest = None;
        // Keep the Allied battalion away (it is not a test of the fight).
        sim.bns[2].pos = seat_pos + V2::from_int(5_000, 0);
        sim.bns[2].dest = None;
        sim.step();
    }
    let c = sim.campaign.as_ref().unwrap();
    assert_eq!(c.provinces[k].owner, Some(Side::French), "{} falls with its seat", p.name);
    assert!(c.province_events.iter().any(|&(_, pk, s)| pk as usize == k && s == Some(Side::French)));
    assert_eq!(c.provinces_held(Side::French), c.provinces.iter().filter(|p| p.owner == Some(Side::French)).count());
}
