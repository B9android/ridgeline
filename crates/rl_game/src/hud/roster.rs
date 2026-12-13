//! The order of battle: one row per unit of ours, foot then horse then
//! guns, with strength, spirit and what each is doing. Click a row to select
//! the unit (Shift adds or removes), click again or double-click to look at it.
//! Below, headquarters: the general's intent, couriers and works.

use super::{HudFonts, HudPointer, Tip, card::Hoverable, select_from_hud, set_text, show, theme::*, unit_pos};
use crate::{
    AppState, GameSet,
    command_ui::Selection,
    input::PLAYER,
    sim_bridge::SimRes,
    ui_motion::{EaseFill, Flash, eased_gauge, glow_edge, spinner},
};
use bevy::{picking::events::PointerClick, prelude::*};
use rl_sim::{Arm, Battalion, Morale, Sim};

pub fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Battle), setup).add_systems(Update, update.in_set(GameSet::Present)).add_observer(on_click);
}

/// Rows shown at most; the rest are summed up in a line.
const ROWS: usize = 14;

#[derive(Component)]
struct Row {
    slot: usize,
    unit: Option<u32>,
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Part {
    Name,
    State,
    Men,
    Fill,
    Spirit,
    Symbol,
    More,
    Hq,
}

#[derive(Component)]
struct RowOf(usize);
/// motion: the rowel shown while orders ride to a row's unit.
#[derive(Component)]
struct Riding;

fn setup(mut commands: Commands, fonts: Res<HudFonts>) {
    let f = &*fonts;
    commands
        .spawn((
            paper(Node {
                position_type: PositionType::Absolute,
                top: px(8),
                left: px(8),
                width: px(340),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(8)),
                ..default()
            }),
            Name::new("hud: order of battle"),
        ))
        .with_children(|p| {
            p.spawn(label(&f.title, "Order of Battle", 19.0, INK));
            p.spawn(label(&f.body, "Click to select, Shift adds, click again to look", 12.0, INK_SOFT));
            p.spawn(rule());
            for slot in 0..ROWS {
                p.spawn((
                    Row { slot, unit: None },
                    Hoverable,
                    Tip::default(),
                    super::Lore("foot"),
                    Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        padding: UiRect::axes(px(4), px(2)),
                        border: UiRect::left(px(3)),
                        column_gap: px(7),
                        display: Display::None,
                        ..default()
                    },
                    BackgroundColor(Color::NONE),
                    BorderColor::all(Color::NONE),
                    // motion: a red edge beats while the unit runs.
                    glow_edge(1.0),
                    Flash::new(BAD.with_alpha(0.8), 1.0),
                ))
                .with_children(|r| {
                    arm_symbol(r, 22.0, (ArmFrame, Part::Symbol, RowOf(slot)));
                    // motion: a turning rowel while orders ride to them.
                    spinner(r, 11.0, INK_SOFT, (Riding, RowOf(slot)));
                    r.spawn(Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, min_width: px(0), ..default() }).with_children(|c| {
                        c.spawn((Text::new(""), bold(&f.body, 15.0), TextColor(INK), Part::Name, RowOf(slot)));
                        c.spawn((label(&f.body, "", 12.0, INK_SOFT), Part::State, RowOf(slot)));
                    });
                    r.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::FlexEnd, width: px(78), ..default() })
                        .with_children(|c| {
                            c.spawn((label(&f.body, "", 13.0, INK), Part::Men, RowOf(slot)));
                            eased_gauge(c, px(74), 5.0, GOOD, (Part::Fill, RowOf(slot)));
                            c.spawn((label(&f.body, "", 11.0, INK_SOFT), Part::Spirit, RowOf(slot)));
                        });
                });
            }
            p.spawn((label(&f.body, "", 12.0, INK_SOFT), Part::More, RowOf(usize::MAX)));
            p.spawn(rule());
            p.spawn(label(&f.title, "Headquarters", 15.0, INK));
            p.spawn((label(&f.body, "", 13.0, INK), Part::Hq, RowOf(usize::MAX)));
        });
}

/// What a battalion is doing, in a few words.
pub fn doing(sim: &Sim, b: &Battalion) -> String {
    let i = b.id as usize;
    match (b.changing, b.dest, b.task, b.charge, b.target) {
        _ if b.alive == 0 => "destroyed".into(),
        _ if b.morale == Morale::Routing => "running".into(),
        _ if b.road.as_ref().is_some_and(|r| r.head <= rl_core::ZERO) => "waiting for the road".into(),
        _ if b.road.is_some() && sim.road_left(i) == Some(rl_core::ZERO) => "filing off the road".into(),
        _ if b.road.is_some() => format!("on the road, {:.1} km to go", sim.road_left(i).unwrap_or(rl_core::ZERO).to_num::<f32>() / 1000.0),
        (_, Some(_), ..) if b.aggregated => "marching in column".into(),
        _ if b.aggregated => "in position".into(),
        (Some((f, _)), ..) => format!("forming {}", f.name()),
        (_, _, _, Some(c), _) => format!("charging {}", sim.bns[c.target as usize].name),
        (None, Some(_), Some(_), ..) => "marching to the works".into(),
        (None, Some(_), None, ..) => "marching".into(),
        (None, None, Some(w), ..) => format!("digging a {}", sim.works[w as usize].kind.name()),
        (.., Some(t)) => format!("firing on {}", sim.bns[t as usize].name),
        _ => "halted".into(),
    }
}

/// Mean rounds per man still standing (infantry), rounds left (guns).
pub fn rounds(sim: &Sim, b: &Battalion) -> Option<u32> {
    let (f, n) = (b.first as usize, b.men as usize);
    match b.kind {
        Arm::Infantry => {
            let (sum, men) = (f..f + n)
                .filter(|&k| sim.soldiers.state[k] == rl_sim::SoldierState::Ok)
                .fold((0u32, 0u32), |(a, m), k| (a + sim.soldiers.ammo[k] as u32, m + 1));
            Some(sum / men.max(1))
        }
        Arm::Artillery => Some((f..f + n).map(|k| sim.soldiers.ammo[k] as u32).max().unwrap_or(0)),
        Arm::Cavalry => None,
    }
}

/// The long description of a unit, for tooltips.
pub fn unit_tip(sim: &Sim, b: &Battalion) -> String {
    let mut t = format!(
        "{}\n{} men of {} · {} · {}\nOrder in the ranks {:.0}% · Resolve {:.0}% · Quality {:.2}",
        b.name,
        b.alive,
        b.men,
        b.formation.name(),
        b.morale.name(),
        b.cohesion.to_num::<f32>() * 100.0,
        b.resolve.to_num::<f32>() * 100.0,
        b.quality.to_num::<f32>()
    );
    if let Some(r) = rounds(sim, b) {
        t += &format!(" · {r} rounds");
    }
    t += &format!("\n{}", doing(sim, b));
    if sim.couriers.iter().any(|c| c.to == b.id) {
        t += "\nA courier is riding to it with orders";
    }
    t
}

/// The units listed: ours, foot then horse then guns; when there are too
/// many, the selected ones are kept.
fn listed(sim: &Sim, sel: &Selection) -> (Vec<u32>, usize) {
    let mut ours: Vec<&Battalion> = sim.bns.iter().filter(|b| b.side == PLAYER && b.alive > 0).collect();
    let total = ours.len();
    ours.sort_by_key(|b| (!sel.units.contains(&b.id), b.kind as u8, b.id));
    ours.truncate(ROWS);
    ours.sort_by_key(|b| (b.kind as u8, b.id));
    (ours.into_iter().map(|b| b.id).collect(), total)
}

fn update(
    s: Res<SimRes>,
    sel: Res<Selection>,
    mut rows: Query<(Entity, &mut Row, &mut Node, &mut BackgroundColor, &mut BorderColor, &mut Tip, &mut Flash, &mut super::Lore), Without<ArmFrame>>,
    mut texts: Query<(&Part, &RowOf, &mut Text, &mut TextColor)>,
    mut fills: Query<(&Part, &RowOf, &mut EaseFill, &mut BackgroundColor), (Without<Row>, Without<Text>, Without<ArmFrame>, Without<SymbolStroke>)>,
    mut riding: Query<(&RowOf, &mut Node), (With<Riding>, Without<Row>, Without<ArmFrame>, Without<SymbolStroke>)>,
    symbols: Query<(Entity, &RowOf), With<ArmFrame>>,
    children: Query<&Children>,
    mut strokes: Query<(&SymbolStroke, &mut Node, &mut BackgroundColor), (Without<ArmFrame>, Without<Row>, Without<Part>)>,
    mut frames: Query<(&mut BorderColor, &mut BackgroundColor), (With<ArmFrame>, Without<Row>, Without<SymbolStroke>)>,
    // ui: names the player gave regiments.
    given: Res<super::screens::Names>,
) {
    let sim = &s.sim;
    let (ids, total) = listed(sim, &sel);
    let unit_of = |slot: usize| ids.get(slot).map(|&id| &sim.bns[id as usize]);
    for (_, mut row, mut node, mut bg, mut border, mut tip, mut flash, mut lore) in &mut rows {
        let b = unit_of(row.slot);
        row.unit = b.map(|b| b.id);
        show(&mut node, b.is_some());
        let Some(b) = b else { continue };
        let picked = sel.units.contains(&b.id);
        let want_bg = if picked {
            PAPER_HI
        } else if b.morale == Morale::Routing {
            BAD.with_alpha(0.12)
        } else {
            Color::NONE
        };
        if bg.0 != want_bg {
            bg.0 = want_bg;
        }
        let want_border = BorderColor::all(if picked { GILT } else { Color::NONE });
        if *border != want_border {
            *border = want_border;
        }
        let t = unit_tip(sim, b);
        let key = crate::lore::unit_key(b);
        if lore.0 != key {
            lore.0 = key;
        }
        if tip.0 != t {
            tip.0 = t;
        }
        let running = b.morale == Morale::Routing;
        if flash.beat != running {
            flash.beat = running;
            if !running {
                flash.fire();
            }
        }
    }
    for (of, mut node) in &mut riding {
        let on = unit_of(of.0).is_some_and(|b| sim.couriers.iter().any(|c| c.to == b.id));
        show(&mut node, on);
    }
    for (part, of, mut text, mut color) in &mut texts {
        match part {
            Part::More => {
                let more = total.saturating_sub(ROWS);
                set_text(&mut text, &if more > 0 { format!("... and {more} more of ours") } else { String::new() });
                continue;
            }
            Part::Hq => {
                set_text(&mut text, &hq(sim));
                continue;
            }
            _ => {}
        }
        let Some(b) = unit_of(of.0) else { continue };
        let (v, c) = match part {
            Part::Name => (given.of(b).to_string(), INK),
            Part::State => {
                let mut d = doing(sim, b);
                if sim.couriers.iter().any(|c| c.to == b.id) {
                    d += " · orders riding";
                }
                (d, if b.morale == Morale::Routing { BAD } else { INK_SOFT })
            }
            Part::Men => (format!("{}/{}", b.alive, b.men), INK),
            Part::Spirit => {
                let ammo = rounds(sim, b).map(|r| format!(" · {r} rds")).unwrap_or_default();
                (format!("{}{ammo}", b.morale.name()), morale_color(b.morale))
            }
            _ => continue,
        };
        set_text(&mut text, &v);
        if color.0 != c {
            color.0 = c;
        }
    }
    for (part, of, mut fill, mut bg) in &mut fills {
        if *part != Part::Fill {
            continue;
        }
        let Some(b) = unit_of(of.0) else { continue };
        let frac = b.alive as f32 / b.men.max(1) as f32;
        fill.set(frac, b.id as u64);
        let c = level_color(frac.min(b.cohesion.to_num::<f32>() + 0.3));
        if bg.0 != c {
            bg.0 = c;
        }
    }
    for (e, of) in &symbols {
        if let Some(b) = unit_of(of.0) {
            paint_symbol(e, b.kind, side_color(b.side), &children, &mut strokes, &mut frames);
        }
    }
}

/// Headquarters: the general's intent, couriers, works.
fn hq(sim: &Sim) -> String {
    let mut out = String::new();
    for o in sim.officers.iter().filter(|o| o.side == PLAYER) {
        let intent = match o.intent {
            Some(rl_sim::Intent::Attack { .. }) => "to attack",
            Some(rl_sim::Intent::Hold { dig: true, .. }) => "to hold and dig in",
            Some(rl_sim::Intent::Hold { .. }) => "to hold",
            None => "awaiting your orders",
        };
        let state = match o.hurt {
            rl_sim::Hurt::Fit if o.post.is_some() => ", at his post (X: rejoin the men)",
            rl_sim::Hurt::Fit => "",
            rl_sim::Hurt::Wounded => ", WOUNDED: his staff carries on, slowly",
            rl_sim::Hurt::Fallen => ", FALLEN: his staff carries on without him",
        };
        out += &format!("{}: {intent}{state}\n", o.name);
    }
    let riding = sim.couriers.iter().filter(|c| c.side == PLAYER).count();
    out += &format!("Couriers: {riding} riding, {} delivered, {} taken", sim.delivered, sim.captured);
    let digging: Vec<String> = sim
        .works
        .iter()
        .filter(|w| w.side == PLAYER && !w.complete() && w.done_mh > rl_core::ZERO)
        .map(|w| format!("{} {:.0}%", w.kind.name(), w.progress().to_num::<f32>() * 100.0))
        .collect();
    let done = sim.works.iter().filter(|w| w.side == PLAYER && w.complete()).count();
    if done > 0 || !digging.is_empty() {
        out += &format!("\nWorks: {done} finished");
        if !digging.is_empty() {
            out += &format!(", digging {}", digging.join(", "));
        }
    }
    let seen = sim.belief[PLAYER.idx()].len();
    out += &format!("\nEnemy units reported: {seen}");
    out
}

fn on_click(
    mut click: On<PointerClick>,
    rows: Query<&Row>,
    keys: Res<ButtonInput<KeyCode>>,
    // ui: observers hear clicks in the main menu too, where there is no sim yet.
    If(s): If<Res<SimRes>>,
    mut sel: ResMut<Selection>,
    mut hp: ResMut<HudPointer>,
) {
    let Ok(row) = rows.get(click.entity) else {
        return;
    };
    click.propagate(false);
    let Some(id) = row.unit else { return };
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let again = sel.units == [id];
    if click.count >= 2 || (again && !shift) {
        hp.fly_to = unit_pos(&s, id);
    }
    if !(again && !shift) {
        select_from_hud(&mut sel, id, shift);
    }
}
