//! The end of the day: victory or defeat, why, and the butcher's bill for
//! both sides. Shown while the game is paused on the result; "Keep watching"
//! (or Space) lets the field run on.

use super::{Action, HudFonts, card::Hoverable, set_text, show, theme::*};
use crate::{AppState, GameSet, command_ui::Outcome, input::PLAYER, sim_bridge::SimRes};
use bevy::prelude::*;
use rl_sim::{Arm, Side};

pub fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Battle), setup).add_systems(Update, update.in_set(GameSet::Present));
}

#[derive(Component)]
struct Sheet;

#[derive(Component, Clone, Copy)]
enum Part {
    Headline,
    Why,
    Cell(usize, usize),
}

const ROWS: [&str; 5] = ["Men lost", "Killed by musketry", "Killed by the guns", "Units broken by the charge", "Units broken by fire"];

fn setup(mut commands: Commands, fonts: Res<HudFonts>) {
    let f = &*fonts;
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                display: Display::None,
                ..default()
            },
            BackgroundColor(BACKDROP.with_alpha(0.35)),
            GlobalZIndex(60),
            Sheet,
            Name::new("hud: outcome"),
        ))
        .with_children(|b| {
            b.spawn(paper(Node {
                width: px(620),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                padding: UiRect::all(px(20)),
                ..default()
            }))
            .insert((BackgroundColor(PAPER.with_alpha(0.985)), BorderColor::all(GILT)))
            .with_children(|s| {
                s.spawn((label(&f.title, "", 64.0, INK), Part::Headline));
                s.spawn((label(&f.body, "", 19.0, INK_SOFT), Part::Why));
                s.spawn(rule());
                s.spawn(Node {
                    display: Display::Grid,
                    grid_template_columns: vec![GridTrack::px(260.0), GridTrack::px(120.0), GridTrack::px(120.0)],
                    row_gap: px(4),
                    margin: UiRect::vertical(px(8)),
                    ..default()
                })
                .with_children(|g| {
                    g.spawn(Node::default());
                    for side in Side::BOTH {
                        g.spawn((
                            Node { justify_content: JustifyContent::End, ..default() },
                            children![label(&f.title, side_name(side), 18.0, side_color(side))],
                        ));
                    }
                    for (r, name) in ROWS.iter().enumerate() {
                        g.spawn(label(&f.body, *name, 16.0, INK));
                        for c in 0..2 {
                            g.spawn((
                                Node { justify_content: JustifyContent::End, ..default() },
                                children![(label(&f.body, "", 16.0, INK), Part::Cell(r, c))],
                            ));
                        }
                    }
                });
                s.spawn((
                    Node {
                        padding: UiRect::axes(px(16), px(5)),
                        margin: UiRect::top(px(8)),
                        border: UiRect::all(px(1)),
                        border_radius: BorderRadius::all(px(3)),
                        ..default()
                    },
                    BackgroundColor(PAPER_HI),
                    BorderColor::all(RULE),
                    Action::Key(KeyCode::Space),
                    Hoverable,
                    children![label(&f.body, "Keep watching (Space)", 16.0, INK)],
                ));
            });
        });
}

fn update(out: Res<Outcome>, s: Res<SimRes>, mut sheet: Query<&mut Node, With<Sheet>>, mut parts: Query<(&Part, &mut Text, &mut TextColor)>) {
    let on = out.winner.is_some() && s.paused;
    for mut n in &mut sheet {
        show(&mut n, on);
    }
    if !on {
        return;
    }
    let Some(winner) = out.winner else { return };
    let sim = &s.sim;
    let tl = &sim.tally;
    let cell = |r: usize, side: Side| -> u32 {
        let i = side.idx();
        match r {
            0 => sim.bns.iter().filter(|b| b.side == side).map(|b| b.men - b.alive).sum(),
            1 => tl.kills[i][Arm::Infantry as usize],
            2 => tl.kills[i][Arm::Artillery as usize],
            3 => tl.routs_shock[i],
            _ => tl.routs_fire[i],
        }
    };
    for (part, mut text, mut color) in &mut parts {
        match *part {
            Part::Headline => {
                set_text(&mut text, if winner == PLAYER { "Victory" } else { "Defeat" });
                color.0 = if winner == PLAYER { GOOD } else { BAD };
            }
            Part::Why => set_text(&mut text, &format!("{}.", out.why)),
            Part::Cell(r, c) => set_text(&mut text, &thousands(cell(r, Side::BOTH[c]))),
        }
    }
}
