//! What happened and what was ordered:
//! - the dispatches panel: the event log, newest first, coloured by whether
//!   it is good or bad news for us;
//! - order slips: a short note for each order given (to whom, and whether it
//!   rides by courier or goes at once), and refusals in plain words;
//! - pings: a ring spreading on the ground where an order points.

use super::{HudFonts, set_text, show, theme::*};
use crate::{
    AppState, GameSet, Origin,
    command_ui::EventLog,
    sim_bridge::{Order, SimRes},
    to3,
    ui_motion::{Appear, Flash, glow_edge, spinner},
};
use bevy::prelude::*;
use rl_sim::{Command, Directive, Intent, Sim};
use std::collections::VecDeque;

pub fn plugin(app: &mut App) {
    app.init_resource::<Slips>()
        .init_resource::<Pings>()
        .add_systems(OnEnter(AppState::Battle), setup)
        .add_systems(Update, (read_orders, show_log, show_slips, draw_pings).chain().in_set(GameSet::Present));
}

const LOG_ROWS: usize = 10;
const SLIP_ROWS: usize = 4;
const SLIP_LIFE: f32 = 4.5;
const PING_LIFE: f32 = 1.4;

#[derive(Component)]
struct LogRow(usize);
#[derive(Component)]
struct LogTime(usize);
#[derive(Component)]
struct LogText(usize);
#[derive(Component)]
struct LogEmpty;
#[derive(Component)]
struct Slip(usize);

#[derive(Resource, Default)]
struct Slips(VecDeque<(String, Color, f32)>);

#[derive(Resource, Default)]
struct Pings(Vec<(Vec2, f32, Color, f32)>);

fn setup(mut commands: Commands, fonts: Res<HudFonts>) {
    let f = &*fonts;
    commands
        .spawn((
            paper(Node {
                position_type: PositionType::Absolute,
                top: px(8),
                right: px(8),
                width: px(330),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(8)),
                ..default()
            }),
            Name::new("hud: dispatches"),
        ))
        .with_children(|p| {
            p.spawn(label(&f.title, "Dispatches", 19.0, INK));
            p.spawn(rule());
            p.spawn((label(&f.body, "No news yet. The armies are not engaged.", 13.0, INK_SOFT), LogEmpty, Node::default()));
            for i in 0..LOG_ROWS {
                p.spawn((
                    LogRow(i),
                    // motion: news slides in at the top and glows; the rest
                    // step down.
                    Appear::slide(Vec2::ZERO, 0.35),
                    glow_edge(1.0),
                    Flash::new(GILT, 1.6),
                    Node {
                        flex_direction: FlexDirection::Row,
                        column_gap: px(8),
                        margin: UiRect::vertical(px(1)),
                        display: Display::None,
                        ..default()
                    },
                ))
                .with_children(|r| {
                    r.spawn((
                        label(&f.title, "", 12.0, INK_SOFT),
                        LogTime(i),
                        Node { width: px(38), flex_shrink: 0.0, margin: UiRect::top(px(2)), ..default() },
                    ));
                    r.spawn((label(&f.body, "", 14.0, INK), LogText(i), Node { flex_grow: 1.0, flex_basis: px(0), ..default() }));
                });
            }
        });
    // Order slips, under the top bar.
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: px(132),
                left: percent(50),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(4),
                ..default()
            },
            UiTransform::from_translation(Val2::new(percent(-50), px(0))),
            Pickable::IGNORE,
            Name::new("hud: order slips"),
        ))
        .with_children(|col| {
            for i in 0..SLIP_ROWS {
                col.spawn((
                    paper(Node {
                        padding: UiRect::axes(px(12), px(3)),
                        column_gap: px(7),
                        align_items: AlignItems::Center,
                        display: Display::None,
                        ..default()
                    }),
                    Slip(i),
                    Pickable::IGNORE,
                    // motion: a slip drops in under the bar.
                    Appear::slide(Vec2::new(0.0, -12.0), 0.3).with_scale(0.94),
                ))
                .with_children(|s| {
                    s.spawn((label(&f.body, "", 15.0, INK), Pickable::IGNORE));
                    // motion: a rowel turns while the courier rides.
                    spinner(s, 12.0, INK_SOFT, ());
                });
            }
        });
}

/// Good news for us, bad news, or neither.
fn tone(line: &str) -> Color {
    let bad = ["Ours:", "The enemy takes", "under siege", "courier was taken"];
    let good = ["Theirs:", "We take"];
    if bad.iter().any(|b| line.contains(b)) {
        BAD
    } else if good.iter().any(|g| line.contains(g)) {
        GOOD
    } else {
        INK
    }
}

fn show_log(
    log: Res<EventLog>,
    mut rows: Query<(&LogRow, &mut Node, &mut Appear, &mut Flash)>,
    mut times: Query<(&LogTime, &mut Text), Without<LogText>>,
    mut texts: Query<(&LogText, &mut Text, &mut TextColor), Without<LogTime>>,
    mut empty: Query<&mut Node, (With<LogEmpty>, Without<LogRow>)>,
    mut last: Local<Option<(i64, String)>>,
) {
    if !log.is_changed() {
        return;
    }
    let newest: Vec<&(i64, String)> = log.lines.iter().rev().take(LOG_ROWS).collect();
    let fresh = newest.first().is_some_and(|n| last.as_ref() != Some(*n));
    *last = newest.first().map(|n| (*n).clone());
    for mut n in &mut empty {
        show(&mut n, newest.is_empty());
    }
    for (row, mut node, mut appear, mut flash) in &mut rows {
        show(&mut node, row.0 < newest.len());
        if fresh {
            if row.0 == 0 {
                appear.replay_from(Vec2::new(28.0, 0.0));
                flash.fire_in(tone(&newest[0].1).with_alpha(0.9));
            } else {
                appear.replay_from(Vec2::new(0.0, -14.0));
            }
        }
    }
    for (t, mut text) in &mut times {
        if let Some((at, _)) = newest.get(t.0) {
            set_text(&mut text, &hm(*at));
        }
    }
    for (t, mut text, mut color) in &mut texts {
        if let Some((_, line)) = newest.get(t.0) {
            set_text(&mut text, line);
            color.0 = tone(line);
        }
    }
}

fn directive_words(sim: &Sim, d: Directive) -> String {
    match d {
        Directive::Move(_) => "march to the marked ground".into(),
        Directive::Halt => "halt".into(),
        Directive::Form(f) => format!("form {}", f.name()),
        Directive::Charge(t) => format!("charge {}", sim.bns.get(t as usize).map_or("the enemy", |b| b.name.as_str())),
        Directive::Dig(w) => format!("dig the {}", sim.works.get(w as usize).map_or("works", |w| w.kind.name())),
    }
}

fn directive_ping(sim: &Sim, d: Directive) -> Option<Vec2> {
    match d {
        Directive::Move(to) => Some(Vec2::from(to.to_f32())),
        Directive::Charge(t) => sim.bns.get(t as usize).map(|b| Vec2::from(b.pos.to_f32())),
        Directive::Dig(w) => sim.works.get(w as usize).map(|w| Vec2::from(w.pos.to_f32())),
        _ => None,
    }
}

/// Turn this frame's orders into slips (one per kind of order, naming the
/// units, or counting them) and pings.
fn read_orders(
    mut orders: MessageReader<Order>,
    s: Res<SimRes>,
    time: Res<Time>,
    mut slips: ResMut<Slips>,
    mut pings: ResMut<Pings>,
    mut last_refusal: Local<Option<String>>,
    mut notice: ResMut<super::Notice>,
    rig: Res<crate::camera::CamRig>,
) {
    let sim = &s.sim;
    let now = time.elapsed_secs();
    // (what, at once?) -> unit names
    let mut groups: Vec<(String, bool, Vec<String>)> = Vec::new();
    let mut add = |what: String, direct: bool, unit: Option<u32>| {
        let name = unit.and_then(|u| sim.bns.get(u as usize)).map(|b| b.name.clone());
        match groups.iter_mut().find(|g| g.0 == what && g.1 == direct) {
            Some(g) => g.2.extend(name),
            None => groups.push((what, direct, name.into_iter().collect())),
        }
    };
    let mut ping = |p: Option<Vec2>, c: Color| {
        if let Some(p) = p
            && !pings.0.iter().any(|(q, t, ..)| q.distance(p) < 5.0 && now - t < 0.2)
        {
            // polish: sized to the view, so a ping reads the same at 50 m
            // or 5 km up.
            pings.0.push((p, now, c, (rig.dist / 300.0).clamp(0.25, 40.0)));
        }
    };
    for order in orders.read() {
        match *order {
            Order::Sim(cmd) => match cmd {
                Command::Send { bn, directive, .. } => {
                    add(directive_words(sim, directive), false, Some(bn));
                    ping(directive_ping(sim, directive), GILT);
                }
                Command::MoveTo { bn, to } => {
                    add(directive_words(sim, Directive::Move(to)), true, Some(bn));
                    ping(Some(Vec2::from(to.to_f32())), GILT);
                }
                Command::Halt { bn } => add("halt".into(), true, Some(bn)),
                Command::SetFormation { bn, formation } => add(format!("form {}", formation.name()), true, Some(bn)),
                Command::Charge { bn, target } => {
                    add(directive_words(sim, Directive::Charge(target)), true, Some(bn));
                    ping(directive_ping(sim, Directive::Charge(target)), BAD);
                }
                Command::Dig { bn, work } => add(directive_words(sim, Directive::Dig(work)), true, Some(bn)),
                Command::RoadMarch { bn, to, .. } => {
                    add("march by road and deploy".into(), false, Some(bn));
                    ping(Some(Vec2::from(to.to_f32())), GILT);
                }
                Command::SetIntent { officer, intent } => {
                    let who = sim.officers.iter().find(|o| o.id == officer).map_or("The general", |o| o.name.as_str());
                    let (words, at, c) = match intent {
                        Intent::Attack { objective } => ("will attack the marked ground", objective, BAD),
                        Intent::Hold { at, dig: true, .. } => ("will hold the marked line and dig in", at, GILT),
                        Intent::Hold { at, .. } => ("will hold the marked line", at, GILT),
                    };
                    slips.0.push_back((format!("{who} {words}"), INK, now));
                    ping(Some(Vec2::from(at.to_f32())), c);
                }
                Command::Adopt { doctrine, .. } => {
                    let name = rl_rules::DOCTRINES.get(doctrine as usize).map_or("a doctrine", |d| d.name);
                    slips.0.push_back((format!("Adopting {name}"), INK, now));
                }
                Command::Build { town, building, .. } => {
                    let t = sim.campaign.as_ref().and_then(|c| c.towns.get(town as usize)).map_or("the town", |t| t.name.as_str());
                    slips.0.push_back((format!("Ordered: a {} at {t}", building.name()), INK, now));
                }
                Command::Raise { town, kind, .. } => {
                    let t = sim.campaign.as_ref().and_then(|c| c.towns.get(town as usize)).map_or("the town", |t| t.name.as_str());
                    slips.0.push_back((format!("Raising {} at {t}", arm_name(kind).to_lowercase()), INK, now));
                }
                _ => {}
            },
            Order::BuildAndDig { kind, pos, bn, .. } => {
                add(format!("lay out and dig a {}", kind.name()), false, Some(bn));
                ping(Some(Vec2::from(pos.to_f32())), GILT);
            }
        }
    }
    for (what, direct, names) in groups {
        let to = match names.as_slice() {
            [] => String::new(),
            [one] => one.clone(),
            many => format!("{} units", many.len()),
        };
        let how = if direct { "At once" } else { "Orders to" };
        slips.0.push_back((format!("{how} {to}: {what}"), INK, now));
    }
    if s.last_rejection != *last_refusal {
        if let Some(r) = &s.last_rejection {
            let c = if r.starts_with("saved") { GOOD } else { BAD };
            let line = if c == BAD { format!("Refused: {r}") } else { cap_first(r) };
            slips.0.push_back((line, c, now));
        }
        last_refusal.clone_from(&s.last_rejection);
    }
    if let Some(r) = notice.0.take() {
        slips.0.push_back((format!("Refused: {r}"), BAD, now));
    }
    while slips.0.len() > SLIP_ROWS {
        slips.0.pop_front();
    }
    slips.0.retain(|(_, _, t)| now - t < SLIP_LIFE);
    pings.0.retain(|(_, t, ..)| now - t < PING_LIFE);
}

fn cap_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn show_slips(
    slips: Res<Slips>,
    time: Res<Time>,
    mut q: Query<(&Slip, &mut Node, &mut BackgroundColor, &mut BorderColor, &Children, &mut Appear)>,
    mut texts: Query<(&mut Text, &mut TextColor)>,
    mut rowels: Query<&mut Node, (With<crate::ui_motion::Spin>, Without<Slip>)>,
    mut newest: Local<f32>,
) {
    let now = time.elapsed_secs();
    let born = slips.0.back().map_or(*newest, |s| s.2);
    let fresh = born != *newest;
    *newest = born;
    for (slip, mut node, mut bg, mut border, kids, mut appear) in &mut q {
        if fresh && slip.0 == 0 {
            appear.replay();
        }
        let item = slips.0.iter().rev().nth(slip.0);
        show(&mut node, item.is_some());
        let Some((line, color, born)) = item else {
            continue;
        };
        let left = SLIP_LIFE - (now - born);
        let a = (left / 0.8).clamp(0.0, 1.0);
        bg.0 = PAPER.with_alpha(0.94 * a);
        *border = BorderColor::all(if *color == BAD { BAD.with_alpha(a) } else { RULE.with_alpha(a) });
        if let Some(&k) = kids.first()
            && let Ok((mut text, mut tc)) = texts.get_mut(k)
        {
            set_text(&mut text, line);
            tc.0 = color.with_alpha(a);
        }
        if let Some(&k) = kids.get(1)
            && let Ok(mut n) = rowels.get_mut(k)
        {
            show(&mut n, line.starts_with("Orders to"));
        }
    }
}

fn draw_pings(pings: Res<Pings>, s: Res<SimRes>, origin: Res<Origin>, time: Res<Time>, mut gizmos: Gizmos) {
    let now = time.elapsed_secs();
    let flat = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    for &(p, born, c, scale) in &pings.0 {
        let k = ((now - born) / PING_LIFE).clamp(0.0, 1.0);
        // Eased out: quick to spread, slow to fade.
        let e = 1.0 - (1.0 - k).powi(3);
        let at = to3(&origin, p.x, p.y, s.sim.world.height_f32(p.x, p.y).max(0.0) + 2.0 * scale);
        gizmos.circle(Isometry3d::new(at, flat), (8.0 + 60.0 * e) * scale, c.with_alpha(1.0 - k));
        gizmos.circle(Isometry3d::new(at, flat), (8.0 + 36.0 * e) * scale, c.with_alpha(0.6 * (1.0 - k)));
        gizmos.circle(Isometry3d::new(at, flat), 4.0 * scale, c.with_alpha(1.0 - k));
    }
}
