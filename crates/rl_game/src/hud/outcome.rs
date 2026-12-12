//! The end of the day: victory or defeat, why, and the butcher's bill for
//! both sides. Shown while the game is paused on the result; "Keep watching"
//! (or Space) lets the field run on. The sheet grows in, the numbers count
//! up, and a small chart draws the day: men standing on each side.

use super::{Action, HudFonts, card::Hoverable, set_text, show, theme::*};
use crate::{
    AppState, GameSet,
    command_ui::Outcome,
    input::PLAYER,
    sim_bridge::SimRes,
    ui_motion::{Appear, Chart, CountUp, chart, whole},
};
use bevy::prelude::*;
use rl_sim::{Arm, Side};

pub fn plugin(app: &mut App) {
    app.init_resource::<Day>()
        .add_systems(OnEnter(AppState::Battle), (setup, |mut d: ResMut<Day>| *d = Day::default()))
        .add_systems(Update, (sample, update).chain().in_set(GameSet::Present));
}

#[derive(Component)]
struct Sheet;
#[derive(Component)]
struct Card;
#[derive(Component)]
struct DayChart;

/// Men standing on each side, once a minute of battle.
#[derive(Resource, Default)]
struct Day {
    next: u64,
    men: [Vec<f32>; 2],
}

const SAMPLE_TICKS: u64 = 240;
const CHART_COLS: usize = 48;

fn sample(s: Res<SimRes>, mut day: ResMut<Day>) {
    let sim = &s.sim;
    if sim.tick + SAMPLE_TICKS < day.next {
        // Loaded or replayed from earlier: start the record again.
        *day = Day::default();
    }
    if sim.tick < day.next {
        return;
    }
    day.next = sim.tick + SAMPLE_TICKS;
    for side in Side::BOTH {
        let men: u32 = sim.bns.iter().filter(|b| b.side == side).map(|b| b.alive).sum();
        day.men[side.idx()].push(men as f32);
    }
}

/// At most `n` values spread over the whole record, the last always kept.
fn spread(v: &[f32], n: usize) -> Vec<f32> {
    if v.len() <= n {
        return v.to_vec();
    }
    (0..n).map(|i| v[(i * (v.len() - 1)) / (n - 1)]).collect()
}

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
            .insert((BackgroundColor(PAPER.with_alpha(0.985)), BorderColor::all(GILT), Card, Appear::slide(Vec2::new(0.0, 18.0), 0.45).with_scale(0.92)))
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
                                children![(label(&f.body, "", 16.0, INK), Part::Cell(r, c), CountUp::new(1.3, whole))],
                            ));
                        }
                    }
                });
                s.spawn(label(&f.body, "Men standing through the day", 13.0, INK_SOFT));
                chart(s, 560.0, 64.0, CHART_COLS, 2, DayChart);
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

#[allow(clippy::too_many_arguments)]
fn update(
    out: Res<Outcome>,
    s: Res<SimRes>,
    day: Res<Day>,
    mut sheet: Query<&mut Node, With<Sheet>>,
    mut parts: Query<(&Part, &mut Text, &mut TextColor, Option<&mut CountUp>)>,
    mut card: Query<&mut Appear, With<Card>>,
    mut charts: Query<&mut Chart, With<DayChart>>,
    mut was_on: Local<bool>,
) {
    let on = out.winner.is_some() && s.paused;
    for mut n in &mut sheet {
        show(&mut n, on);
    }
    let opened = on && !*was_on;
    *was_on = on;
    if !on {
        return;
    }
    if opened {
        for mut a in &mut card {
            a.replay();
        }
        for (_, _, _, cu) in &mut parts {
            if let Some(mut cu) = cu {
                cu.replay();
            }
        }
        for mut c in &mut charts {
            c.series = Side::BOTH.iter().map(|&sd| (side_color(sd), spread(&day.men[sd.idx()], CHART_COLS))).collect();
            c.replay();
        }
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
    for (part, mut text, mut color, cu) in &mut parts {
        match *part {
            Part::Headline => {
                set_text(&mut text, if winner == PLAYER { "Victory" } else { "Defeat" });
                color.0 = if winner == PLAYER { GOOD } else { BAD };
            }
            Part::Why => set_text(&mut text, &format!("{}.", out.why)),
            Part::Cell(r, c) => {
                if let Some(mut cu) = cu {
                    cu.set(cell(r, Side::BOTH[c]) as f64);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_day_is_spread_over_the_chart() {
        let v: Vec<f32> = (0..200).map(|i| i as f32).collect();
        let s = spread(&v, CHART_COLS);
        assert_eq!(s.len(), CHART_COLS);
        assert_eq!(s[0], 0.0);
        assert_eq!(*s.last().unwrap(), 199.0, "the end of the day is always shown");
        assert!(s.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(spread(&v[..5], CHART_COLS), v[..5].to_vec());
    }
}
