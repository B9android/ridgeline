//! Player input -> orders. Nothing here touches sim state directly: orders go
//! out as [`Order`] messages and are applied at the next tick boundary.
//! Pause and time compression are client settings, not sim state.
//!
//! Orders to battalions go through headquarters: spoken within earshot of
//! the general, otherwise carried by a courier who has to ride there. In the
//! easier command modes (see `hud::settings::CommandMode`), hold Shift for
//! the "General's eye" (orders arrive at once).

use crate::{
    GameSet, Origin,
    camera::{CamRig, cursor_ground},
    command_ui::{Menu, Selection, ordered_units},
    sim_bridge::{Order, SimRes},
    works::{Blueprint, can_place},
};
use bevy::prelude::*;
use rl_core::{Fx, V2};
use rl_rules::WorkKind;
use rl_sim::{Arm, Command, Directive, Formation, Intent, Side};

/// The side the local player commands.
pub const PLAYER: Side = Side::French;

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (time_controls, formation_orders, march_orders, build_orders, intent_orders, campaign_orders).in_set(GameSet::Input),
        );
    }
}

fn v2(p: Vec2) -> V2 {
    V2::new(Fx::from_num(p.x), Fx::from_num(p.y))
}

const ALL_ARMS: [Arm; 3] = [Arm::Infantry, Arm::Cavalry, Arm::Artillery];

/// An order to one battalion: through headquarters, or at once with Shift
/// where the command mode allows the general's eye (`s.generals_eye`).
fn order(s: &SimRes, keys: &ButtonInput<KeyCode>, bn: u32, directive: Directive) -> Order {
    let direct = s.generals_eye && (keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight));
    if direct {
        Order::Sim(match directive {
            Directive::Move(to) => Command::MoveTo { bn, to },
            Directive::Halt => Command::Halt { bn },
            Directive::Form(formation) => Command::SetFormation { bn, formation },
            Directive::Charge(target) => Command::Charge { bn, target },
            Directive::Dig(work) => Command::Dig { bn, work },
        })
    } else {
        Order::Sim(Command::Send { side: PLAYER, bn, directive })
    }
}

fn time_controls(
    keys: Res<ButtonInput<KeyCode>>,
    mut s: ResMut<SimRes>,
    mut rig: ResMut<CamRig>,
    mut hp: ResMut<crate::hud::HudPointer>,
    mut hurry: ResMut<crate::command_ui::Hurry>,
) {
    if keys.just_pressed(KeyCode::Space) {
        s.paused = !s.paused;
    }
    // polish: "until news" (a top-bar button, no key): flat out until the
    // next dispatch; any other change to the pace ends it.
    if std::mem::take(&mut hp.hurry) {
        match hurry.back_to.take() {
            Some(back) => s.speed = back,
            None => {
                hurry.back_to = Some(s.speed);
                s.speed = 2048.0;
                s.paused = false;
            }
        }
    }
    if hurry.back_to.is_some()
        && (keys.any_just_pressed([KeyCode::Space, KeyCode::Equal, KeyCode::Minus, KeyCode::NumpadAdd, KeyCode::NumpadSubtract]))
    {
        if let Some(back) = hurry.back_to.take() {
            s.speed = back;
        }
    }
    if keys.just_pressed(KeyCode::Equal) || keys.just_pressed(KeyCode::NumpadAdd) {
        s.speed = (s.speed * 2.0).min(2048.0);
    }
    if keys.just_pressed(KeyCode::Minus) || keys.just_pressed(KeyCode::NumpadSubtract) {
        s.speed = (s.speed / 2.0).max(0.25);
    }
    if keys.just_pressed(KeyCode::KeyT) {
        rig.dof = !rig.dof;
    }
}

/// 1/2/3, V and H: to the selected units (the foot of the whole army when
/// nothing is selected). Formations are for the foot only.
fn formation_orders(keys: Res<ButtonInput<KeyCode>>, s: Res<SimRes>, sel: Res<Selection>, menu: Res<Menu>, mut orders: MessageWriter<Order>) {
    if *menu != Menu::None {
        return;
    }
    let own = ordered_units(&s, &sel, &[Arm::Infantry]);
    for (key, formation) in [(KeyCode::Digit1, Formation::Line), (KeyCode::Digit2, Formation::Column), (KeyCode::Digit3, Formation::Square)] {
        if keys.just_pressed(key) {
            orders.write_batch(own.iter().map(|&bn| order(&s, &keys, bn, Directive::Form(formation))));
        }
    }
    // V: the next way of firing, for all the selected foot together. The
    // colonel gives it himself: no courier needed.
    if keys.just_pressed(KeyCode::KeyV)
        && let Some(&first) = own.first()
    {
        let mode = s.sim.bns[first as usize].fire.mode.next();
        orders.write_batch(own.iter().map(|&bn| Order::Sim(Command::SetFire { bn, mode })));
    }
    if keys.just_pressed(KeyCode::KeyH) {
        let all = ordered_units(&s, &sel, &ALL_ARMS);
        orders.write_batch(all.iter().map(|&bn| order(&s, &keys, bn, Directive::Halt)));
    }
}

/// Right-click: march the selected units (the army's foot when nothing is
/// selected) so their centre lands on the clicked point, each keeping its
/// place relative to the others.
fn march_orders(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    origin: Res<Origin>,
    s: Res<SimRes>,
    sel: Res<Selection>,
    hud: Res<crate::hud::HudPointer>,
    mut orders: MessageWriter<Order>,
) {
    if !mouse.just_pressed(MouseButton::Right) || hud.block_right {
        return;
    }
    let Some((x, y)) = cursor_ground(&windows, &cams, &s.sim.world, &origin) else { return };
    let own = ordered_units(&s, &sel, &ALL_ARMS);
    // polish: right-click on an enemy unit: the horse among the ordered
    // units charge it, the rest march straight at it.
    if let Some(target) = crate::command_ui::enemy_at(&s, x, y) {
        let at = s.sim.bns[target as usize].pos;
        for &bn in &own {
            let d = if s.sim.bns[bn as usize].kind == Arm::Cavalry { Directive::Charge(target) } else { Directive::Move(at) };
            orders.write(order(&s, &keys, bn, d));
        }
        return;
    }
    let n = own.len().max(1) as f32;
    let centre = own.iter().fold(Vec2::ZERO, |a, &bn| a + Vec2::from(s.sim.bns[bn as usize].pos.to_f32()) / n);
    for &bn in &own {
        let p = Vec2::from(s.sim.bns[bn as usize].pos.to_f32());
        let to = Vec2::new(x, y) + p - centre;
        orders.write(order(&s, &keys, bn, Directive::Move(V2::from_int(to.x as i64, to.y as i64))));
    }
}

/// B cycles through the works this army's doctrines unlock, then off.
/// Left-click places the blueprint facing the nearest enemy, and the nearest
/// idle battalion is sent to dig it.
fn build_orders(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    origin: Res<Origin>,
    s: Res<SimRes>,
    sel: Res<Selection>,
    hud: Res<crate::hud::HudPointer>,
    mut bp: ResMut<Blueprint>,
    mut orders: MessageWriter<Order>,
) {
    let rules = s.sim.rules(PLAYER);
    if keys.just_pressed(KeyCode::KeyB) {
        let unlocked: Vec<WorkKind> = WorkKind::ALL.into_iter().filter(|&k| rules.can_build(k)).collect();
        bp.kind = match bp.kind.and_then(|k| unlocked.iter().position(|&u| u == k)) {
            Some(i) if i + 1 < unlocked.len() => Some(unlocked[i + 1]),
            Some(_) => None,
            None => unlocked.first().copied(),
        };
    }
    if keys.just_pressed(KeyCode::Escape) {
        bp.kind = None;
    }
    let Some(kind) = bp.kind else {
        bp.at = None;
        return;
    };
    let Some((x, y)) = cursor_ground(&windows, &cams, &s.sim.world, &origin) else {
        bp.at = None;
        return;
    };
    let at = Vec2::new(x, y);
    let enemy = s
        .sim
        .bns
        .iter()
        .filter(|b| b.side != PLAYER)
        .map(|b| Vec2::from(b.pos.to_f32()))
        .min_by(|a, b| a.distance_squared(at).total_cmp(&b.distance_squared(at)));
    let facing = enemy.map(|e| (e - at).normalize_or(Vec2::Y)).unwrap_or(Vec2::Y);
    bp.at = Some((at, facing));
    bp.valid = can_place(&s.sim, PLAYER, kind, at);
    if mouse.just_pressed(MouseButton::Left) && bp.valid && !hud.block_left {
        let digger = s
            .sim
            .bns
            .iter()
            .filter(|b| b.side == PLAYER && b.alive > 0 && b.task.is_none() && (sel.units.is_empty() || sel.units.contains(&b.id)))
            .min_by(|a, b| {
                let (pa, pb) = (Vec2::from(a.pos.to_f32()), Vec2::from(b.pos.to_f32()));
                pa.distance_squared(at).total_cmp(&pb.distance_squared(at))
            });
        if let Some(b) = digger {
            orders.write(Order::BuildAndDig { side: PLAYER, kind, pos: v2(at), facing: v2(facing), bn: b.id });
        }
    }
}

/// Intents and the other arms:
/// J: the general attacks the point under the cursor with the infantry.
/// L: the general holds a line through the cursor and digs in.
/// K: the cavalry charge the enemy unit nearest the cursor.
/// G: the guns move up to the cursor.
/// Z: the general rides to the cursor and stays there; X: he rides back
/// behind his men. Where he stands, men within 300 m take heart, and close
/// to the enemy he can be hit.
fn intent_orders(
    keys: Res<ButtonInput<KeyCode>>,
    windows: Query<&Window>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    origin: Res<Origin>,
    s: Res<SimRes>,
    sel: Res<Selection>,
    mut orders: MessageWriter<Order>,
    mut notice: ResMut<crate::hud::Notice>,
) {
    let refusal = &mut notice.0;
    if keys.just_pressed(KeyCode::KeyX)
        && let Some(officer) = s.sim.officers.iter().find(|o| o.side == PLAYER).map(|o| o.id)
    {
        orders.write(Order::Sim(Command::Ride { officer, to: None }));
    }
    let pressed = [KeyCode::KeyJ, KeyCode::KeyL, KeyCode::KeyK, KeyCode::KeyG, KeyCode::KeyM, KeyCode::KeyZ].into_iter().find(|&k| keys.just_pressed(k));
    let Some(key) = pressed else { return };
    let Some((x, y)) = cursor_ground(&windows, &cams, &s.sim.world, &origin) else { return };
    let at = V2::from_int(x as i64, y as i64);
    let sim = &s.sim;
    let general = sim.officers.iter().find(|o| o.side == PLAYER).map(|o| o.id);
    // K and G go to the selected horse or guns, else to all of them.
    let of_kind = |k: Arm| ordered_units(&s, &sel, &[k]);
    match key {
        KeyCode::KeyZ => {
            if let Some(officer) = general {
                orders.write(Order::Sim(Command::Ride { officer, to: Some(at) }));
            }
        }
        KeyCode::KeyJ => {
            if let Some(officer) = general {
                orders.write(Order::Sim(Command::SetIntent { officer, intent: Intent::Attack { objective: at } }));
            }
        }
        KeyCode::KeyL => {
            if let Some(officer) = general {
                // Face the nearest enemy headquarters knows of.
                let enemy = sim.belief[PLAYER.idx()].iter().map(|c| c.pos).min_by_key(|p| p.dist(at));
                let facing = enemy.map_or(sim.bns[0].facing, |e| (e - at).norm());
                orders.write(Order::Sim(Command::SetIntent { officer, intent: Intent::Hold { at, facing, dig: true } }));
            }
        }
        KeyCode::KeyK => {
            let target = sim.bns.iter().filter(|b| b.side != PLAYER && b.alive > 0).min_by_key(|b| b.pos.dist(at)).map(|b| b.id);
            let horse = of_kind(Arm::Cavalry);
            if horse.is_empty() {
                *refusal = Some("there is no horse in the selection to charge with".into());
            }
            if let Some(target) = target {
                for bn in horse {
                    orders.write(order(&s, &keys, bn, Directive::Charge(target)));
                }
            }
        }
        KeyCode::KeyM => {
            // March the whole army by road to the cursor and deploy there,
            // facing the nearest enemy: lines of eight, 250 m apart.
            let enemy = sim.bns.iter().filter(|b| b.side != PLAYER && b.alive > 0).map(|b| b.pos).min_by_key(|p| p.dist(at));
            let own: Vec<u32> = ordered_units(&s, &sel, &ALL_ARMS);
            let own = if sel.units.is_empty() { sim.bns.iter().filter(|b| b.side == PLAYER && b.alive > 0).map(|b| b.id).collect() } else { own };
            if own.is_empty() {
                return;
            }
            let facing = enemy.map_or(sim.bns[own[0] as usize].facing, |e| (e - at).norm());
            let right = V2::local_to_world(facing, rl_core::ONE, rl_core::ZERO);
            let per_row = own.len().clamp(1, 8) as i64;
            for (k, &bn) in own.iter().enumerate() {
                let (row, col) = (k as i64 / per_row, k as i64 % per_row);
                let across = rl_core::fxi(250) * (rl_core::fxi(2 * col - per_row + 1) / rl_core::fxi(2));
                let spot = at + right.scale(across) - facing.scale(rl_core::fxi(300 * row));
                orders.write(Order::Sim(Command::RoadMarch { bn, to: at, spot, facing }));
            }
        }
        _ => {
            let guns = of_kind(Arm::Artillery);
            if guns.is_empty() {
                *refusal = Some("there are no guns in the selection to move up".into());
            }
            for (k, bn) in guns.into_iter().enumerate() {
                // Batteries side by side, 60 m apart.
                let spot = at + rl_core::V2::from_int(60 * k as i64, 0);
                orders.write(order(&s, &keys, bn, Directive::Move(spot)));
            }
        }
    }
}

/// Campaign keys (French): U/I/O raise foot/horse/guns at our town nearest
/// the cursor that can raise them (a barracks, or a town of the first rank);
/// F5 saves. Y (doctrine) and P (building) open menus: see `command_ui`.
fn campaign_orders(
    keys: Res<ButtonInput<KeyCode>>,
    mut s: ResMut<SimRes>,
    id: Res<crate::sim_bridge::ScenarioId>,
    origin: Res<Origin>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    windows: Query<&Window>,
    mut orders: MessageWriter<Order>,
) {
    use rl_sim::campaign::Building;
    let Some(c) = &s.sim.campaign else { return };
    let pressed = [(KeyCode::KeyU, Arm::Infantry), (KeyCode::KeyI, Arm::Cavalry), (KeyCode::KeyO, Arm::Artillery)]
        .into_iter()
        .find(|(k, _)| keys.just_pressed(*k));
    if let Some((_, kind)) = pressed {
        let at = cursor_ground(&windows, &cams, &s.sim.world, &origin)
            .map(|(x, y)| v2(Vec2::new(x, y)))
            .or_else(|| s.sim.army_centre(PLAYER))
            .unwrap_or(V2::ZERO);
        let town = c
            .towns
            .iter()
            .enumerate()
            .filter(|(_, t)| t.owner == Some(PLAYER) && (t.has(Building::Barracks) || t.rank == 0))
            .min_by_key(|(_, t)| t.pos.dist(at))
            .map(|(i, _)| i as u32);
        if let Some(t) = town {
            orders.write(Order::Sim(Command::Raise { side: PLAYER, town: t, kind }));
        }
    }
    if keys.just_pressed(KeyCode::F5) {
        let msg = match crate::sim_bridge::save_game(&s, &id, "ridgeline.save") {
            Ok(()) => "saved to ridgeline.save".to_string(),
            Err(e) => format!("save failed: {e}"),
        };
        s.last_rejection = Some(msg);
    }
}
