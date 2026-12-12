//! The training ground in the client (`--scenario training --drill range`):
//! a card with the drill's title, what it asks, and a live read-out of the
//! one thing it tests (rounds and hits on the range, men in the water round
//! the pond, men inside the other battalion's ranks when passing), and a
//! marker where the drill wants the battalion to go.
//!
//! The drills themselves, and their pass criteria, are in `rl_sim::training`.

use crate::hud::HudFonts;
use crate::hud::theme::{INK, INK_SOFT, label, paper};
use crate::sim_bridge::SimRes;
use crate::{AppState, GameSet, Origin, to3};
use bevy::prelude::*;
use rl_core::{fx, fxi};
use rl_sim::training::{self, Drill};
use rl_sim::{FireMode, Formation, Morale, TICKS_PER_SEC};

pub struct TrainingPlugin;

impl Plugin for TrainingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Battle), spawn_card)
            .add_systems(Update, (readout, draw_marker).in_set(GameSet::Present));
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
