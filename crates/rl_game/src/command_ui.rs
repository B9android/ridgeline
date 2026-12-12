//! Player command: which units are selected, what they were told, what just
//! happened, and whether the battle or campaign is over.
//!
//! - Left-click a French unit to select it, Shift+click to add or remove one,
//!   click open ground to clear. Tab selects the whole army. Orders (1/2/3, H,
//!   right-click, K, G) go to the selection, or to the whole army when
//!   nothing is selected.
//! - Selected units get a ring on the ground and a line to where they are
//!   going.
//! - Events (towns taken, units breaking, couriers taken, first contact) are
//!   kept for the HUD. First contact drops the speed to x4 so a battle is
//!   not over before you look.
//! - A battle ends when one army is broken; a campaign when a side loses its
//!   home town. The result and the tally are shown and the game pauses.
//! - Y opens the doctrine sheet, P the works of the town nearest the
//!   cursor (both drawn by `hud::doctrine`): number keys pick, Esc closes.

use crate::{
    AppState, GameSet, Origin, to3,
    camera::cursor_ground,
    input::PLAYER,
    sim_bridge::{Order, SimRes},
    works::Blueprint,
};
use bevy::prelude::*;
use rl_sim::campaign::Building;
use rl_sim::{Arm, Command, Morale, Rejection, Side};
use std::collections::VecDeque;

pub struct CommandUiPlugin;

impl Plugin for CommandUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Selection>()
            .init_resource::<EventLog>()
            .init_resource::<Menu>()
            .init_resource::<Outcome>()
            .add_systems(OnEnter(AppState::Battle), remember_homes)
            .add_systems(Update, (menus, select_units).chain().in_set(GameSet::Input))
            .add_systems(Update, (watch_events, check_outcome).chain().in_set(GameSet::Sync))
            .add_systems(Update, draw_orders.in_set(GameSet::Present));
    }
}

/// The units the player has picked out. Empty means "the whole army".
#[derive(Resource, Default)]
pub struct Selection {
    pub units: Vec<u32>,
}

/// Recent events for the HUD: (sim time of day in seconds, text).
#[derive(Resource, Default)]
pub struct EventLog {
    pub lines: VecDeque<(i64, String)>,
    morale: Vec<Morale>,
    towns: usize,
    captured: u64,
    in_contact: bool,
}

impl EventLog {
    fn push(&mut self, t: i64, text: String) {
        self.lines.push_back((t, text));
        while self.lines.len() > 10 {
            self.lines.pop_front();
        }
    }
}

/// A numbered menu the number keys pick from while it is open.
#[derive(Resource, Default, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    #[default]
    None,
    Doctrine,
    Build(u32),
}

/// The end of the game, once there is one: who won and why (the HUD shows
/// it with the tally), and the same as plain text.
#[derive(Resource, Default)]
pub struct Outcome {
    pub text: Option<String>,
    pub winner: Option<Side>,
    pub why: String,
    homes: [Option<usize>; 2],
}

/// Plain words for a refused order.
pub fn rejection_text(r: Rejection) -> &'static str {
    match r {
        Rejection::NoSuchUnit => "no such unit",
        Rejection::NoSuchWork => "no such work",
        Rejection::Locked => "your doctrines do not allow that yet",
        Rejection::BadGround => "works cannot go in water or marsh",
        Rejection::NotYours => "that is not yours to command",
        Rejection::CannotCharge => "only cavalry charge, and only at the enemy",
        Rejection::NoSuchOfficer => "no such officer",
        Rejection::NoCampaign => "only on campaign",
        Rejection::NoSuchTown => "no such town",
        Rejection::CannotAfford => "not enough money, recruits or doctrine points",
        Rejection::Busy => "already built, building or adopted",
        Rejection::TooFar => "too far from your troops: works are laid out by men on the spot",
        Rejection::NoSuchTask => "no such letter",
    }
}

/// The units an order goes to: the selection's units of these arms, or,
/// with nothing selected, every unit of the first arm listed (the army's
/// foot for most orders).
pub fn ordered_units(s: &SimRes, sel: &Selection, arms: &[Arm]) -> Vec<u32> {
    let live = |id: &u32| s.sim.bns.get(*id as usize).is_some_and(|b| b.alive > 0 && b.side == PLAYER && arms.contains(&b.kind));
    if sel.units.is_empty() {
        s.sim.bns.iter().filter(|b| b.side == PLAYER && b.alive > 0 && b.kind == arms[0]).map(|b| b.id).collect()
    } else {
        sel.units.iter().copied().filter(live).collect()
    }
}

/// The French unit under the cursor: its block, or within 40 m of its centre.
fn unit_at(s: &SimRes, x: f32, y: f32) -> Option<u32> {
    let p = Vec2::new(x, y);
    s.sim
        .bns
        .iter()
        .filter(|b| b.side == PLAYER && b.alive > 0)
        .map(|b| {
            let c = Vec2::from(b.pos.to_f32());
            let reach = (b.slots.line_frontage().to_num::<f32>() / 2.0).max(40.0);
            (b.id, c.distance(p), reach)
        })
        .filter(|&(_, d, reach)| d < reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, ..)| id)
}

fn select_units(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    origin: Res<Origin>,
    s: Res<SimRes>,
    bp: Res<Blueprint>,
    hud: Res<crate::hud::HudPointer>,
    mut sel: ResMut<Selection>,
) {
    if keys.just_pressed(KeyCode::Tab) {
        sel.units = s.sim.bns.iter().filter(|b| b.side == PLAYER && b.alive > 0).map(|b| b.id).collect();
    }
    sel.units.retain(|&id| s.sim.bns[id as usize].alive > 0);
    // Left-click places blueprints in build mode; otherwise it selects.
    // A click on the HUD is the HUD's.
    if bp.kind.is_some() || !mouse.just_pressed(MouseButton::Left) || hud.block_left {
        return;
    }
    let Some((x, y)) = cursor_ground(&windows, &cams, &s.sim.world, &origin) else { return };
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    match (unit_at(&s, x, y), shift) {
        (Some(id), true) => {
            if let Some(i) = sel.units.iter().position(|&u| u == id) {
                sel.units.remove(i);
            } else {
                sel.units.push(id);
            }
        }
        (Some(id), false) => sel.units = vec![id],
        (None, false) => sel.units.clear(),
        (None, true) => {}
    }
}

/// Rings under the selected units, and a line from each to where it is
/// marching (or the courier riding to it, when its order is still on the way).
fn draw_orders(s: Res<SimRes>, sel: Res<Selection>, origin: Res<Origin>, mut gizmos: Gizmos) {
    let world = &s.sim.world;
    let at = |x: f32, y: f32| to3(&origin, x, y, world.height_f32(x, y).max(0.0) + 1.5);
    let ring = Color::srgb(1.0, 0.85, 0.3);
    let path = Color::srgba(1.0, 0.85, 0.3, 0.7);
    for &id in &sel.units {
        let b = &s.sim.bns[id as usize];
        let (x, y) = b.pos.to_f32();
        let r = (b.slots.line_frontage().to_num::<f32>() / 2.0).max(25.0) + 8.0;
        gizmos.circle(Isometry3d::new(at(x, y), Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)), r, ring);
        let goal = b.road.as_ref().map(|r| r.spot).or(b.dest);
        if let Some(d) = goal {
            let (dx, dy) = d.to_f32();
            gizmos.line(at(x, y), at(dx, dy), path);
            gizmos.circle(Isometry3d::new(at(dx, dy), Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)), 6.0, path);
        }
    }
    // Orders still riding: a thin line from the courier to the unit.
    for c in s.sim.couriers.iter().filter(|c| c.side == PLAYER) {
        let (cx, cy) = c.pos.to_f32();
        let (bx, by) = s.sim.bns[c.to as usize].pos.to_f32();
        gizmos.line(at(cx, cy), at(bx, by), Color::srgba(0.85, 0.9, 1.0, 0.5));
    }
}

/// Towns taken, units breaking, couriers lost and first contact.
fn watch_events(mut s: ResMut<SimRes>, mut log: ResMut<EventLog>) {
    let t = s.sim.time_of_day_s();
    let sim = &s.sim;
    let mut new = Vec::new();
    if log.morale.len() < sim.bns.len() {
        let missing = sim.bns[log.morale.len()..].iter().map(|b| b.morale).collect::<Vec<_>>();
        log.morale.extend(missing);
    }
    for b in &sim.bns {
        let was = log.morale[b.id as usize];
        if b.morale == Morale::Routing && was != Morale::Routing && b.alive > 0 {
            let whose = if b.side == PLAYER { "Ours" } else { "Theirs" };
            new.push(format!("{whose}: {} breaks and runs", b.name));
        }
        if was == Morale::Routing && b.morale == Morale::Wavering {
            new.push(format!("{} rallies", b.name));
        }
        log.morale[b.id as usize] = b.morale;
    }
    if let Some(c) = &sim.campaign {
        for &(_, town, side) in c.events.iter().skip(log.towns) {
            let who = if side == PLAYER { "We take" } else { "The enemy takes" };
            new.push(format!("{who} {}", c.towns[town as usize].name));
        }
        log.towns = c.events.len();
        for t in &c.towns {
            if t.owner == Some(PLAYER) && t.siege.is_some_and(|(w, h)| w != PLAYER && h == 1) {
                new.push(format!("{} is under siege", t.name));
            }
        }
    }
    if sim.captured > log.captured {
        new.push("A courier was taken: his order never arrived".into());
        log.captured = sim.captured;
    }
    // First contact: men are on the ground within reach of each other.
    let contact = sim.bns.iter().any(|b| b.target.is_some() || b.charge.is_some());
    let first = contact && !log.in_contact;
    log.in_contact = contact;
    for line in new {
        log.push(t, line);
    }
    if first {
        log.push(t, "Contact: the armies are engaged".into());
        if s.speed > 4.0 {
            s.speed = 4.0;
        }
    }
}

fn remember_homes(s: Res<SimRes>, mut out: ResMut<Outcome>) {
    if let Some(c) = &s.sim.campaign {
        for side in Side::BOTH {
            out.homes[side.idx()] = c.towns.iter().position(|t| t.owner == Some(side) && t.has(Building::Barracks));
        }
    }
}

/// A battle is over when an army is broken; a campaign when a side has lost
/// its home town. The game pauses and shows the result and the tally.
fn check_outcome(mut s: ResMut<SimRes>, mut out: ResMut<Outcome>) {
    if out.text.is_some() || !s.sim.tick.is_multiple_of(4) {
        return;
    }
    let sim = &s.sim;
    let verdict = if let Some(c) = &sim.campaign {
        Side::BOTH.into_iter().find_map(|side| {
            let home = out.homes[side.idx()]?;
            (c.towns[home].owner == Some(side.foe())).then(|| (side.foe(), format!("{} has fallen", c.towns[home].name)))
        })
    } else {
        match (rl_sim::scenario::army_broken(sim, Side::French), rl_sim::scenario::army_broken(sim, Side::Allied)) {
            (true, false) => Some((Side::Allied, "the French army is broken".to_string())),
            (false, true) => Some((Side::French, "the Allied army is broken".to_string())),
            _ => None,
        }
    };
    let Some((winner, why)) = verdict else { return };
    let headline = if winner == PLAYER { "VICTORY" } else { "DEFEAT" };
    let tl = &sim.tally;
    let mut text = format!("{headline}: {why}.\n");
    for side in Side::BOTH {
        let i = side.idx();
        let lost: u32 = sim.bns.iter().filter(|b| b.side == side).map(|b| b.men - b.alive).sum();
        text += &format!(
            "\n{}: lost {lost} men. Killed {} with the musket, {} with the guns. Broke {} units by the charge, {} by fire.",
            ["French", "Allied"][i],
            tl.kills[i][Arm::Infantry as usize],
            tl.kills[i][Arm::Artillery as usize],
            tl.routs_shock[i],
            tl.routs_fire[i],
        );
    }
    text += "\n\nSpace to keep watching.";
    out.text = Some(text);
    out.winner = Some(winner);
    out.why = why;
    s.paused = true;
}

/// Y: doctrine menu. P: building menu of our town nearest the cursor.
/// Number keys pick from an open menu; Esc or the same key closes it.
fn menus(
    keys: Res<ButtonInput<KeyCode>>,
    windows: Query<&Window>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    origin: Res<Origin>,
    s: Res<SimRes>,
    mut menu: ResMut<Menu>,
    mut orders: MessageWriter<Order>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        *menu = Menu::None;
    }
    // The doctrine sheet opens in a battle too, to read; adopting is for
    // campaigns.
    if keys.just_pressed(KeyCode::KeyY) {
        *menu = if *menu == Menu::Doctrine { Menu::None } else { Menu::Doctrine };
        return;
    }
    let Some(c) = &s.sim.campaign else { return };
    if keys.just_pressed(KeyCode::KeyP) {
        if matches!(*menu, Menu::Build(_)) {
            *menu = Menu::None;
            return;
        }
        let at = cursor_ground(&windows, &cams, &s.sim.world, &origin)
            .map(|(x, y)| rl_core::V2::new(rl_core::Fx::from_num(x), rl_core::Fx::from_num(y)))
            .or_else(|| s.sim.army_centre(PLAYER));
        if let Some(at) = at
            && let Some((t, _)) = c.towns.iter().enumerate().filter(|(_, t)| t.owner == Some(PLAYER)).min_by_key(|(_, t)| t.pos.dist(at))
        {
            *menu = Menu::Build(t as u32);
        }
        return;
    }
    let digits = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    let Some(n) = digits.iter().position(|&k| keys.just_pressed(k)) else { return };
    match *menu {
        Menu::None => {}
        Menu::Doctrine => {
            let open = s.sim.armies[PLAYER.idx()].loadout.available();
            if let Some(d) = open.get(n)
                && let Some(ix) = rl_rules::DOCTRINES.iter().position(|x| x.id == d.id)
            {
                orders.write(Order::Sim(Command::Adopt { side: PLAYER, doctrine: ix as u8 }));
                *menu = Menu::None;
            }
        }
        Menu::Build(town) => {
            if let Some(&b) = Building::ALL.get(n) {
                orders.write(Order::Sim(Command::Build { side: PLAYER, town, building: b }));
                *menu = Menu::None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rl_world::{World, WorldParams};
    use std::sync::Arc;

    fn res() -> SimRes {
        let world = Arc::new(World::generate(WorldParams::default()));
        SimRes::new(rl_sim::scenario::battle(world, false))
    }

    #[test]
    fn with_nothing_selected_orders_go_to_the_whole_arm() {
        let s = res();
        let foot: Vec<u32> = s.sim.bns.iter().filter(|b| b.side == PLAYER && b.kind == Arm::Infantry).map(|b| b.id).collect();
        assert_eq!(ordered_units(&s, &Selection::default(), &[Arm::Infantry]), foot);
    }

    #[test]
    fn orders_go_to_the_selected_units_of_the_right_arm() {
        let s = res();
        let foot = s.sim.bns.iter().find(|b| b.side == PLAYER && b.kind == Arm::Infantry).unwrap().id;
        let horse = s.sim.bns.iter().find(|b| b.side == PLAYER && b.kind == Arm::Cavalry).unwrap().id;
        let enemy = s.sim.bns.iter().find(|b| b.side != PLAYER).unwrap().id;
        let sel = Selection { units: vec![foot, horse, enemy] };
        assert_eq!(ordered_units(&s, &sel, &[Arm::Infantry]), vec![foot], "formations go to the foot only");
        assert_eq!(ordered_units(&s, &sel, &[Arm::Cavalry]), vec![horse]);
        assert_eq!(
            ordered_units(&s, &sel, &[Arm::Infantry, Arm::Cavalry, Arm::Artillery]),
            vec![foot, horse],
            "never the enemy's units"
        );
    }

    #[test]
    fn a_click_on_a_block_finds_its_unit() {
        let s = res();
        let b = s.sim.bns.iter().find(|b| b.side == PLAYER).unwrap();
        let (x, y) = b.pos.to_f32();
        assert_eq!(unit_at(&s, x + 5.0, y), Some(b.id));
        assert_eq!(unit_at(&s, x + 5000.0, y), None);
    }
}
