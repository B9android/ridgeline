//! The training ground in the client (`--scenario training --drill range`):
//! a card with the drill's title, what it asks, and a live read-out of the
//! one thing it tests (rounds and hits on the range, men in the water round
//! the pond, men inside the other battalion's ranks when passing), and a
//! marker where the drill wants the battalion to go.
//!
//! The drills themselves, and their pass criteria, are in `rl_sim::training`.
//!
//! **Practice tools**, on a second card on the right: spawn a battalion,
//! horse or a battery of either side, or a row of straw men, where you next
//! click on the ground; set the hour; change the sky; refill or remove the
//! selected units (all of yours if none is selected). Each is a logged
//! `Command::Practice`, so a drill saves and replays with them.

use crate::camera::{CamRig, cursor_ground};
use crate::command_ui::Selection;
use crate::hud::theme::{INK, INK_SOFT, label, paper};
use crate::hud::widgets::{button, heading};
use crate::hud::{HudFonts, HudPointer};
use crate::sim_bridge::{Order, SimRes};
use crate::input::PLAYER;
use crate::{AppState, GameSet, Origin, to3};
use bevy::picking::events::PointerClick;
use bevy::prelude::*;
use rl_core::{Fx, V2, fx, fxi};
use rl_sim::training::{self, Drill, Practice};
use rl_sim::weather::Sky;
use rl_sim::{Arm, Command, FireMode, Formation, Morale, Side, TICKS_PER_SEC};

pub struct TrainingPlugin;

impl Plugin for TrainingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Placing>()
            .add_observer(on_tool)
            .add_systems(OnEnter(AppState::Battle), (spawn_card, spawn_tools))
            .add_systems(Update, place.in_set(GameSet::Input))
            .add_systems(Update, (readout, draw_marker, tool_labels).in_set(GameSet::Present));
    }
}

/// The live read-out line on the drill card.
#[derive(Component)]
struct Readout;

fn spawn_card(mut commands: Commands, s: Res<SimRes>, fonts: Res<HudFonts>) {
    let Some(t) = &s.sim.training else { return };
    commands
        .spawn((
            paper(Node {
                position_type: PositionType::Absolute,
                // Left, under the order of battle (one or two units here).
                top: px(196),
                left: px(12),
                max_width: px(380),
                padding: UiRect::all(px(10)),
                flex_direction: FlexDirection::Column,
                row_gap: px(4),
                ..default()
            }),
            GlobalZIndex(50),
            Name::new("hud: training card"),
        ))
        .with_children(|c| {
            c.spawn(label(&fonts.title, format!("Training ground: {}", t.drill.title()), 18.0, INK));
            c.spawn(label(&fonts.body, t.drill.brief(), 14.0, INK_SOFT));
            // Laid out with its first text: a node that starts empty keeps
            // an empty line's height.
            c.spawn((
                label(&fonts.body, readout_text(&s.sim).unwrap_or_default(), 14.0, INK),
                // Room for two lines, as the numbers change.
                Node { min_height: px(40), ..default() },
                Readout,
            ));
        });
}

fn mode_name(m: FireMode) -> &'static str {
    match m {
        FireMode::AtWill => "at will",
        FireMode::Volley => "by volley",
        FireMode::ByRank => "by rank",
    }
}

fn formation_name(f: Formation) -> &'static str {
    match f {
        Formation::Line => "line",
        Formation::Column => "column",
        Formation::Square => "square",
    }
}

/// What the drill measures, now.
fn readout_text(sim: &rl_sim::Sim) -> Option<String> {
    let t = sim.training.as_ref()?;
    let b = sim.bns.first()?;
    let dressed = |bn: u32| sim.bns[bn as usize].men - training::men_off_slots(sim, bn, fxi(2));
    Some(match t.drill {
        Drill::Range => {
            let card = training::range_card(sim, 0);
            let loaded = (b.first..b.first + b.men)
                .filter(|&k| b.slots.can_fire(b.formation, sim.soldiers.slot[k as usize]) && sim.soldiers.reload[k as usize] == 0)
                .count();
            format!(
                "Firing {}. Rounds fired {}, hits on the straw men {} ({:.1}%). Muskets loaded now: {loaded}.",
                mode_name(b.fire.mode),
                card.rounds,
                card.hits,
                card.hit_pct()
            )
        }
        Drill::Parade | Drill::Pond | Drill::River => {
            let to_go = t.goal.map_or(0, |g| b.pos.dist(g).to_num::<i64>());
            let wet = training::men_in_deep_water(sim, 0);
            let wet = if wet > 0 { format!(" {wet} men in deep water!") } else { String::new() };
            format!("{} m to the marker. {} of {} men in their places.{wet}", to_go, dressed(0), b.men)
        }
        Drill::Formations => {
            let forming = b.changing.map_or(String::new(), |(f, left)| {
                format!(" Forming {}: {} s to go.", formation_name(f), left as i64 / TICKS_PER_SEC)
            });
            format!("In {}.{forming} {} of {} men in their places.", formation_name(b.formation), dressed(0), b.men)
        }
        Drill::Passing => {
            let n = training::men_overlapping(sim, 0, 1, fx(6, 10));
            format!("Men standing inside the other battalion's ranks: {n}.")
        }
        Drill::Volley => {
            let them = sim.bns.get(1)?;
            let state = |m: Morale| format!("{m:?}").to_lowercase();
            format!(
                "Ours: {} of {} standing, {}. Theirs: {} of {} standing, {}.",
                b.alive,
                b.men,
                state(b.morale),
                them.alive,
                them.men,
                state(them.morale)
            )
        }
    })
}

fn readout(s: Res<SimRes>, mut q: Query<&mut Text, With<Readout>>) {
    // The overlap count is the costly one: a few times a second is plenty.
    if !s.sim.tick.is_multiple_of(2) {
        return;
    }
    let Some(text) = readout_text(&s.sim) else { return };
    for mut t in &mut q {
        if t.0 != text {
            t.0 = text.clone();
        }
    }
}

/// A staff and a ring where the drill wants the battalion to go.
fn draw_marker(s: Res<SimRes>, origin: Res<Origin>, mut gizmos: Gizmos) {
    let Some(goal) = s.sim.training.as_ref().and_then(|t| t.goal) else { return };
    let (x, y) = goal.to_f32();
    let h = s.sim.world.height_f32(x, y).max(0.0);
    let flag = Color::srgb(0.95, 0.35, 0.2);
    gizmos.line(to3(&origin, x, y, h), to3(&origin, x, y, h + 6.0), flag);
    gizmos.circle(Isometry3d::new(to3(&origin, x, y, h + 0.3), Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)), 12.0, flag);
}

/// A practice tool's button.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum Tool {
    Spawn(Side, Arm),
    Dummy,
    /// Set the clock to this hour.
    Hour(u8),
    /// The next sky in `Sky::ALL`.
    NextSky,
    Refill,
    Remove,
}

/// A spawn tool waiting for a click on the ground.
#[derive(Resource, Default)]
struct Placing(Option<Tool>);

/// The sky shown on the weather button (held by the tools, not read back).
#[derive(Component)]
struct SkyLabel;

/// The line saying what the next ground click will place.
#[derive(Component)]
struct PlacingLabel;

fn spawn_tools(mut commands: Commands, s: Res<SimRes>, fonts: Res<HudFonts>) {
    if s.sim.training.is_none() {
        return;
    }
    let f = &fonts.body;
    let row = || Node {
        flex_direction: FlexDirection::Row,
        flex_wrap: FlexWrap::Wrap,
        width: percent(100),
        column_gap: px(4),
        row_gap: px(4),
        ..default()
    };
    commands
        .spawn((
            paper(Node {
                position_type: PositionType::Absolute,
                top: px(96),
                right: px(12),
                width: px(300),
                padding: UiRect::all(px(10)),
                flex_direction: FlexDirection::Column,
                row_gap: px(5),
                ..default()
            }),
            GlobalZIndex(50),
            Name::new("hud: practice tools"),
        ))
        .with_children(|c| {
            c.spawn(label(&fonts.title, "Practice tools", 17.0, INK));
            heading(c, &fonts.title, "Spawn (then click the ground)", 13.0);
            c.spawn(row()).with_children(|r| {
                button(r, f, "Our foot", 13.0, Tool::Spawn(Side::French, Arm::Infantry));
                button(r, f, "Our horse", 13.0, Tool::Spawn(Side::French, Arm::Cavalry));
                button(r, f, "Our guns", 13.0, Tool::Spawn(Side::French, Arm::Artillery));
                button(r, f, "Enemy foot", 13.0, Tool::Spawn(Side::Allied, Arm::Infantry));
                button(r, f, "Enemy horse", 13.0, Tool::Spawn(Side::Allied, Arm::Cavalry));
                button(r, f, "Enemy guns", 13.0, Tool::Spawn(Side::Allied, Arm::Artillery));
                button(r, f, "Straw men", 13.0, Tool::Dummy);
            });
            c.spawn((label(f, "", 12.0, INK_SOFT), PlacingLabel));
            heading(c, &fonts.title, "Time of day", 13.0);
            c.spawn(row()).with_children(|r| {
                for (name, h) in [("Dawn", 5), ("Morning", 9), ("Noon", 12), ("Dusk", 20), ("Night", 23)] {
                    button(r, f, name, 13.0, Tool::Hour(h));
                }
            });
            heading(c, &fonts.title, "Weather", 13.0);
            c.spawn(row()).with_children(|r| {
                let e = button(r, f, "Clear", 13.0, Tool::NextSky);
                r.commands().entity(e).insert(SkyLabel);
            });
            heading(c, &fonts.title, "Selected units (or all of ours)", 13.0);
            c.spawn(row()).with_children(|r| {
                button(r, f, "Refill and rally", 13.0, Tool::Refill);
                button(r, f, "Remove", 13.0, Tool::Remove);
            });
        });
}

/// The units a tool acts on: the selection, or every unit of ours.
fn targets(sim: &rl_sim::Sim, sel: &Selection) -> Vec<u32> {
    if sel.units.is_empty() {
        sim.bns.iter().filter(|b| b.side == PLAYER && b.alive > 0).map(|b| b.id).collect()
    } else {
        sel.units.clone()
    }
}

fn on_tool(
    mut click: On<PointerClick>,
    tools: Query<&Tool>,
    s: Res<SimRes>,
    sel: Res<Selection>,
    mut placing: ResMut<Placing>,
    mut orders: MessageWriter<Order>,
) {
    let Ok(&tool) = tools.get(click.entity) else { return };
    click.propagate(false);
    let sim = &s.sim;
    match tool {
        Tool::Spawn(..) | Tool::Dummy => placing.0 = if placing.0 == Some(tool) { None } else { Some(tool) },
        Tool::Hour(hour) => {
            orders.write(Order::Sim(Command::Practice(Practice::Hour { hour })));
        }
        Tool::NextSky => {
            let now = Sky::ALL.iter().position(|&k| k == sim.weather.sky).unwrap_or(0);
            let sky = ((now + 1) % Sky::ALL.len()) as u8;
            orders.write(Order::Sim(Command::Practice(Practice::Sky { sky })));
        }
        Tool::Refill => {
            orders.write_batch(targets(sim, &sel).into_iter().map(|bn| Order::Sim(Command::Practice(Practice::Refill { bn }))));
        }
        Tool::Remove => {
            orders.write_batch(targets(sim, &sel).into_iter().map(|bn| Order::Sim(Command::Practice(Practice::Remove { bn }))));
        }
    }
}

/// With a spawn tool picked, the next left click on the ground places it:
/// ours facing the way the camera looks, theirs facing back at us.
fn place(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    hp: Res<HudPointer>,
    windows: Query<&Window>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    origin: Res<Origin>,
    rig: Res<CamRig>,
    s: Res<SimRes>,
    mut placing: ResMut<Placing>,
    mut orders: MessageWriter<Order>,
) {
    let Some(tool) = placing.0 else { return };
    if keys.just_pressed(KeyCode::Escape) || mouse.just_pressed(MouseButton::Right) {
        placing.0 = None;
        return;
    }
    if !mouse.just_pressed(MouseButton::Left) || hp.over_ui {
        return;
    }
    let Some((x, y)) = cursor_ground(&windows, &cams, &s.sim.world, &origin) else { return };
    let at = V2::new(Fx::from_num(x), Fx::from_num(y));
    let look = V2::new(Fx::from_num(rig.yaw.cos()), Fx::from_num(rig.yaw.sin())).norm();
    let p = match tool {
        Tool::Spawn(side, kind) => Practice::Spawn { side, kind, at, facing: if side == PLAYER { look } else { -look } },
        _ => Practice::Dummy { at, facing: -look },
    };
    orders.write(Order::Sim(Command::Practice(p)));
    // Shift keeps the tool for another.
    if !keys.pressed(KeyCode::ShiftLeft) && !keys.pressed(KeyCode::ShiftRight) {
        placing.0 = None;
    }
}

fn tool_labels(
    s: Res<SimRes>,
    placing: Res<Placing>,
    mut sky: Query<&Children, With<SkyLabel>>,
    mut texts: Query<&mut Text>,
    mut line: Query<Entity, With<PlacingLabel>>,
) {
    let name = s.sim.weather.sky.name();
    let want = format!("{}{}: change", name[..1].to_uppercase(), &name[1..]);
    for children in &mut sky {
        for &c in children {
            if let Ok(mut t) = texts.get_mut(c)
                && t.0 != want
            {
                t.0 = want.clone();
            }
        }
    }
    let say = match placing.0 {
        Some(Tool::Spawn(side, kind)) => format!(
            "Click the ground to place {} {} (Shift: more; right-click: stop).",
            if side == PLAYER { "our" } else { "an enemy" },
            match kind {
                Arm::Infantry => "battalion",
                Arm::Cavalry => "regiment of horse",
                Arm::Artillery => "battery",
            }
        ),
        Some(_) => "Click the ground to put up a row of straw men.".to_string(),
        None => String::new(),
    };
    for e in &mut line {
        if let Ok(mut t) = texts.get_mut(e)
            && t.0 != say
        {
            t.0 = say.clone();
        }
    }
}
