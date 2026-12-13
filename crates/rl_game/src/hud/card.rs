//! The unit card at the foot of the screen: the selected unit in detail (or
//! the selection, or the whole army), and the order buttons beneath it.
//! Above it, a banner says what a click on the ground will do now (a pending
//! order, or a work being laid out).

use super::{Action, HudFonts, HudPointer, Lore, Pick, Tip, roster, set_text, show, theme::*};
use crate::{
    AppState, GameSet, Origin,
    camera::cursor_ground,
    command_ui::{Selection, ordered_units},
    input::PLAYER,
    sim_bridge::SimRes,
    to3,
    works::Blueprint,
};
use bevy::{picking::hover::Hovered, prelude::*};
use rl_sim::{Arm, Battalion};

pub fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Battle), setup).add_systems(Update, (update, buttons, banner, hover_outline, aim).in_set(GameSet::Present));
}

/// Gets a gilt outline while the pointer is over it.
#[derive(Component, Default)]
#[require(Hovered)]
pub struct Hoverable;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Part {
    Name,
    Sub,
    Value(usize),
    Fill(usize),
    Facts,
    Status,
    Banner,
    BannerText,
}

/// An order button: which arms it speaks to (empty: any).
#[derive(Component)]
struct OrderButton {
    arms: &'static [Arm],
}

const GAUGES: [&str; 3] = ["Strength", "Order", "Resolve"];

const FOOT: &[Arm] = &[Arm::Infantry];
const ANY: &[Arm] = &[];

fn pick(key: Option<KeyCode>, prompt: &'static str) -> Action {
    Action::Pick(Pick { key, prompt })
}

/// (key cap, label, action, tip, arms)
fn order_buttons() -> Vec<(&'static str, &'static str, Action, &'static str, &'static [Arm])> {
    vec![
        ("1", "Line", Action::Key(KeyCode::Digit1), "Form line: every musket can bear (1)", FOOT),
        ("2", "Column", Action::Key(KeyCode::Digit2), "Form column: quick on the march, weight in the charge (2)", FOOT),
        ("3", "Square", Action::Key(KeyCode::Digit3), "Form square: proof against horse, a fine target for guns (3)", FOOT),
        ("V", "Fire", Action::Key(KeyCode::KeyV), "Fire at will, by battalion volley, or by rank: each press the next (V)", FOOT),
        ("H", "Halt", Action::Key(KeyCode::KeyH), "Halt where they stand (H)", ANY),
        ("R-click", "March", pick(None, "Click the ground to march there"), "March to a point; they keep their places (right-click the ground)", ANY),
        (
            "J",
            "Attack",
            pick(Some(KeyCode::KeyJ), "Click the ground for the general to attack"),
            "The general takes the ground you point to with the foot (J)",
            ANY,
        ),
        (
            "L",
            "Hold",
            pick(Some(KeyCode::KeyL), "Click where the general should hold a line and dig in"),
            "The general holds a line through the point and digs in (L)",
            ANY,
        ),
        (
            "K",
            "Charge",
            pick(Some(KeyCode::KeyK), "Click the enemy for the horse to charge"),
            "The horse charge the enemy nearest the point (K)",
            &[Arm::Cavalry],
        ),
        ("G", "Guns", pick(Some(KeyCode::KeyG), "Click where the guns should unlimber"), "The guns move up to the point (G)", &[Arm::Artillery]),
        (
            "M",
            "By road",
            pick(Some(KeyCode::KeyM), "Click where the army should march by road and deploy"),
            "March by the roads and deploy in lines at the point (M)",
            ANY,
        ),
        ("B", "Works", Action::Key(KeyCode::KeyB), "Lay out field works your doctrines allow; B again for the next, Esc to stop (B)", ANY),
        (
            "Z",
            "Ride",
            pick(Some(KeyCode::KeyZ), "Click where the general should ride and stand"),
            "The general rides to the point and stays; men within 300 m take heart. X brings him back (Z)",
            ANY,
        ),
        ("Tab", "All", Action::Key(KeyCode::Tab), "Select the whole army (Tab)", ANY),
    ]
}

/// The lore entry behind each order button.
fn order_lore(name: &str) -> &'static str {
    match name {
        "Line" => "line",
        "Column" => "column",
        "Square" => "square",
        "Halt" => "halt",
        "March" => "march",
        "Attack" => "attack",
        "Hold" => "holdline",
        "Charge" => "charge",
        "Guns" => "gunsmove",
        "By road" => "road",
        "Works" => "works",
        "Ride" => "general",
        _ => "all",
    }
}

fn setup(mut commands: Commands, fonts: Res<HudFonts>) {
    let f = &*fonts;
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: px(8),
                left: percent(50),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
            UiTransform::from_translation(Val2::new(percent(-50), px(0))),
            Pickable::IGNORE,
            Name::new("hud: unit card"),
        ))
        .with_children(|col| {
            // What a ground click does now.
            col.spawn((
                paper(Node { padding: UiRect::axes(px(14), px(4)), margin: UiRect::bottom(px(6)), display: Display::None, ..default() }),
                Part::Banner,
            ))
            .insert((BackgroundColor(PAPER_HI), BorderColor::all(GILT)))
            .with_children(|b| {
                b.spawn((label(&f.body, "", 15.0, INK), Part::BannerText));
            });
            col.spawn(paper(Node { width: px(700), flex_direction: FlexDirection::Column, padding: UiRect::all(px(8)), ..default() })).with_children(
                |card| {
                    card.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: px(10), ..default() })
                        .with_children(|h| {
                            arm_symbol(h, 34.0, (ArmFrame, CardSymbol));
                            h.spawn(Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, ..default() }).with_children(|t| {
                                t.spawn((label(&f.title, "", 22.0, INK), Part::Name));
                                t.spawn((label(&f.body, "", 13.0, INK_SOFT), Part::Sub));
                            });
                        });
                    card.spawn(rule());
                    card.spawn(Node { flex_direction: FlexDirection::Row, column_gap: px(16), ..default() }).with_children(|body| {
                        body.spawn(Node { flex_direction: FlexDirection::Column, row_gap: px(3), ..default() }).with_children(|g| {
                            for (i, name) in GAUGES.iter().enumerate() {
                                let mut row = g.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: px(8), ..default() });
                                if let Some(key) = [None, Some("cohesion"), Some("resolve")][i] {
                                    row.insert(Lore(key));
                                }
                                row
                                    .with_children(|r| {
                                        r.spawn((Node { width: px(58), ..default() }, children![label(&f.body, *name, 13.0, INK_SOFT)]));
                                        gauge(r, px(170), 8.0, GOOD, Part::Fill(i));
                                        r.spawn((label(&f.body, "", 13.0, INK), Part::Value(i), Node { width: px(70), ..default() }));
                                    });
                            }
                        });
                        body.spawn(Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, flex_basis: px(0), ..default() }).with_children(
                            |r| {
                                r.spawn((
                                    Text::new(""),
                                    TextFont { style: bevy::text::FontStyle::Italic, ..font(&f.body, 15.0) },
                                    TextColor(INK),
                                    Part::Status,
                                ));
                                r.spawn((label(&f.body, "", 13.0, INK_SOFT), Part::Facts));
                            },
                        );
                    });
                    card.spawn(rule());
                    card.spawn(Node { flex_direction: FlexDirection::Row, column_gap: px(4), justify_content: JustifyContent::Center, ..default() })
                        .with_children(|row| {
                            for (cap, name, action, tip, arms) in order_buttons() {
                                row.spawn((
                                    Node {
                                        flex_direction: FlexDirection::Column,
                                        align_items: AlignItems::Center,
                                        padding: UiRect::axes(px(5), px(2)),
                                        min_width: px(48),
                                        border: UiRect::all(px(1)),
                                        border_radius: BorderRadius::all(px(3)),
                                        ..default()
                                    },
                                    BackgroundColor(PAPER_HI),
                                    BorderColor::all(RULE.with_alpha(0.8)),
                                    action,
                                    OrderButton { arms },
                                    Tip(tip.into()),
                                    Lore(order_lore(name)),
                                    Hoverable,
                                ))
                                .with_children(|b| {
                                    b.spawn(label(&f.body, name, 14.0, INK));
                                    b.spawn(label(&f.title, cap, 11.0, INK_SOFT));
                                });
                            }
                        });
                },
            );
        });
}

#[derive(Component)]
struct CardSymbol;

fn update(
    s: Res<SimRes>,
    sel: Res<Selection>,
    mut texts: Query<(&Part, &mut Text)>,
    mut fills: Query<(&Part, &mut Node, &mut BackgroundColor), (Without<Text>, Without<SymbolStroke>, Without<ArmFrame>)>,
    symbol: Query<Entity, With<CardSymbol>>,
    children: Query<&Children>,
    mut strokes: Query<(&SymbolStroke, &mut Node, &mut BackgroundColor), (Without<ArmFrame>, Without<Part>)>,
    mut frames: Query<(&mut BorderColor, &mut BackgroundColor), (With<ArmFrame>, Without<SymbolStroke>, Without<Part>)>,
    // ui: names the player gave regiments.
    given: Res<super::screens::Names>,
) {
    let sim = &s.sim;
    let picked: Vec<&Battalion> = sel.units.iter().map(|&id| &sim.bns[id as usize]).filter(|b| b.alive > 0).collect();
    let army: Vec<&Battalion> = sim.bns.iter().filter(|b| b.side == PLAYER && b.alive > 0).collect();
    let group = if picked.is_empty() { &army } else { &picked };
    let n = group.len().max(1) as f32;
    let alive: u32 = group.iter().map(|b| b.alive).sum();
    let men: u32 = group.iter().map(|b| b.men).sum();
    let order = group.iter().map(|b| b.cohesion.to_num::<f32>()).sum::<f32>() / n;
    let resolve = group.iter().map(|b| b.resolve.to_num::<f32>()).sum::<f32>() / n;
    let values = [alive as f32 / men.max(1) as f32, order, resolve];
    let count = |k: Arm| group.iter().filter(|b| b.kind == k).count();
    let (name, sub, status, facts) = match picked.as_slice() {
        [b] => {
            let mut facts = vec![format!("Quality {:.2}", b.quality.to_num::<f32>())];
            if let Some(r) = roster::rounds(sim, b) {
                facts.push(format!("{r} rounds"));
            }
            if b.shelter > rl_core::ZERO {
                facts.push(format!("behind works ({:.0}% cover)", b.shelter.to_num::<f32>() * 100.0));
            }
            if sim.campaign.is_some() {
                facts.push(if b.supplied { "fed".to_string() } else { format!("out of supply, {:.0}% hungry", b.hunger.to_num::<f32>() * 100.0) });
            }
            if b.suppression.to_num::<f32>() > 0.05 {
                facts.push("under fire".into());
            }
            let mut facts = facts.join(" · ");
            if let Some(c) = sim.couriers.iter().find(|c| c.to == b.id) {
                let (cx, cy) = c.pos.to_f32();
                let (bx, by) = b.pos.to_f32();
                let d = ((cx - bx).powi(2) + (cy - by).powi(2)).sqrt();
                facts += &format!("\nA courier is {:.0} m off with new orders", d);
            }
            let sub = if b.kind == Arm::Infantry {
                format!("{} · {} · {} · {}", arm_name(b.kind), b.formation.name(), b.fire.mode.name(), b.morale.name())
            } else {
                format!("{} · {} · {}", arm_name(b.kind), b.formation.name(), b.morale.name())
            };
            (given.of(b).to_string(), sub, cap(&roster::doing(sim, b)), facts)
        }
        [] => (
            "The whole army".to_string(),
            "Nothing selected: formations go to all the foot, K to all the horse, G to all the guns".to_string(),
            arms_line(count(Arm::Infantry), count(Arm::Cavalry), count(Arm::Artillery)),
            "Click a unit or a row to command it alone; Shift adds, Tab takes all".to_string(),
        ),
        many => {
            let names: Vec<&str> = many.iter().take(4).map(|b| given.of(b)).collect();
            let more = if many.len() > 4 { format!(" and {} more", many.len() - 4) } else { String::new() };
            (
                format!("{} units", many.len()),
                format!("{}{more}", names.join(", ")),
                arms_line(count(Arm::Infantry), count(Arm::Cavalry), count(Arm::Artillery)),
                format!("{} men standing of {}", thousands(alive), thousands(men)),
            )
        }
    };
    for (part, mut text) in &mut texts {
        let v = match part {
            Part::Name => name.clone(),
            Part::Sub => sub.clone(),
            Part::Status => status.clone(),
            Part::Facts => facts.clone(),
            Part::Value(0) => format!("{}/{}", thousands(alive), thousands(men)),
            Part::Value(i) => format!("{:.0}%", values[*i] * 100.0),
            _ => continue,
        };
        set_text(&mut text, &v);
    }
    for (part, mut node, mut bg) in &mut fills {
        if let Part::Fill(i) = *part {
            let w = percent(values[i].clamp(0.0, 1.0) * 100.0);
            if node.width != w {
                node.width = w;
            }
            let c = level_color(values[i]);
            if bg.0 != c {
                bg.0 = c;
            }
        }
    }
    let (arm, side) = match picked.as_slice() {
        [b] => (b.kind, b.side),
        _ => (Arm::Infantry, PLAYER),
    };
    for e in &symbol {
        paint_symbol(e, arm, side_color(side), &children, &mut strokes, &mut frames);
    }
}

fn arms_line(foot: usize, horse: usize, guns: usize) -> String {
    let n = |k: usize, one: &str, many: &str| format!("{k} {}", if k == 1 { one } else { many });
    format!("{} of foot, {} of horse, {}", n(foot, "battalion", "battalions"), n(horse, "regiment", "regiments"), n(guns, "battery", "batteries"))
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Buttons: lit while their pick is pending, faded when no unit they speak
/// to would hear them.
fn buttons(
    s: Res<SimRes>,
    sel: Res<Selection>,
    hp: Res<HudPointer>,
    bp: Res<Blueprint>,
    mut q: Query<(&Action, &OrderButton, &mut BackgroundColor, &Children)>,
    mut colors: Query<&mut TextColor>,
) {
    for (action, ob, mut bg, kids) in &mut q {
        let lit = match action {
            Action::Pick(p) => hp.targeting == Some(*p),
            Action::Key(KeyCode::KeyB) => bp.kind.is_some(),
            _ => false,
        };
        let able = ob.arms.is_empty() || !ordered_units(&s, &sel, ob.arms).is_empty();
        let want = if lit { GILT.with_alpha(0.55) } else { PAPER_HI };
        if bg.0 != want {
            bg.0 = want;
        }
        let ink = if able { INK } else { INK_FAINT };
        if let Some(&first) = kids.first()
            && let Ok(mut c) = colors.get_mut(first)
            && c.0 != ink
        {
            c.0 = ink;
        }
    }
}

/// The banner over the card: what a ground click will do.
fn banner(hp: Res<HudPointer>, bp: Res<Blueprint>, mut nodes: Query<(&Part, &mut Node)>, mut texts: Query<(&Part, &mut Text)>) {
    let line = if let Some(p) = hp.targeting {
        Some(format!("{}. Right-click or Esc to cancel{}", p.prompt, if p.key.is_some() { ", Shift to give it again" } else { "" }))
    } else {
        bp.kind.map(|k| {
            let can = if bp.at.is_none() || bp.valid { "click the ground to lay it out" } else { "it cannot be built here" };
            format!("Laying out a {}: {can}. B for the next work, Esc to stop", k.name())
        })
    };
    for (part, mut node) in &mut nodes {
        if *part == Part::Banner {
            show(&mut node, line.is_some());
        }
    }
    if let Some(line) = line {
        for (part, mut text) in &mut texts {
            if *part == Part::BannerText {
                set_text(&mut text, &line);
            }
        }
    }
}

fn hover_outline(
    mut q: Query<(&Hovered, &mut Outline), Changed<Hovered>>,
    new: Query<Entity, (With<Hoverable>, Without<Outline>)>,
    mut commands: Commands,
) {
    for e in &new {
        commands.entity(e).insert(Outline { width: px(1.5), offset: px(1), color: Color::NONE });
    }
    for (h, mut o) in &mut q {
        o.color = if h.get() { GILT } else { Color::NONE };
    }
}

/// While an order waits for a point: a ring on the ground under the cursor.
fn aim(
    hp: Res<HudPointer>,
    s: Res<SimRes>,
    origin: Res<Origin>,
    windows: Query<&Window>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    time: Res<Time>,
    mut gizmos: Gizmos,
) {
    if hp.targeting.is_none() || hp.over_ui {
        return;
    }
    let Some((x, y)) = cursor_ground(&windows, &cams, &s.sim.world, &origin) else {
        return;
    };
    let at = to3(&origin, x, y, s.sim.world.height_f32(x, y).max(0.0) + 1.5);
    let flat = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let pulse = 1.0 + 0.15 * (time.elapsed_secs() * 5.0).sin();
    gizmos.circle(Isometry3d::new(at, flat), 30.0 * pulse, GILT);
    gizmos.circle(Isometry3d::new(at, flat), 6.0, GILT);
}
