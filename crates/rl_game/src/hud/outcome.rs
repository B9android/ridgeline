//! The end of the day: victory or defeat, why, and the butcher's bill for
//! both sides. Shown while the game is paused on the result; "Keep watching"
//! (or Space) lets the field run on. The sheet grows in, the numbers count
//! up, and a small chart draws the day: men standing on each side.
//!
//! Under the verdict, "How the day was decided": the few things that most
//! made the result, in plain words, each tied to its handbook article (rest
//! on one for the tip, right-click to open the book there).

use super::{Action, HudFonts, Lore, card::Hoverable, set_text, show, theme::*};
use crate::{
    AppState, GameSet,
    command_ui::Outcome,
    input::PLAYER,
    sim_bridge::SimRes,
    ui_motion::{Appear, Chart, CountUp, chart, whole},
};
use bevy::prelude::*;
use rl_sim::{Arm, Morale, Side, Sim};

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
    /// A line of "How the day was decided".
    Reason(usize),
}

/// The most lines "How the day was decided" shows.
const REASONS: usize = 4;

/// One reason for the result: what happened, whether it went our way, and
/// the handbook article that explains it.
#[derive(Debug, Clone, PartialEq)]
pub struct Reason {
    pub text: String,
    pub good: bool,
    pub lore: &'static str,
}

/// Why the day went as it did, from `us`'s side, most telling first.
pub fn reasons(sim: &Sim, us: Side) -> Vec<Reason> {
    let them = us.foe();
    let (u, t) = (us.idx(), them.idx());
    let tl = &sim.tally;
    // (weight, reason): weight orders them; ties keep this order.
    let mut out: Vec<(u32, Reason)> = Vec::new();
    let mut say = |w: u32, good: bool, lore: &'static str, text: String| out.push((w, Reason { text, good, lore }));
    let pct = |n: u32, d: u32| n * 100 / d.max(1);

    // The foot that ran: what breaks an army.
    let broke = |side: Side| {
        let foot = sim.bns.iter().filter(|b| b.side == side && b.kind == Arm::Infantry);
        let (n, out) = foot.fold((0, 0), |(n, o), b| (n + 1, o + (b.morale == Morale::Routing || b.alive * 4 < b.men) as u32));
        (out, n)
    };
    let (theirs_out, theirs_n) = broke(them);
    let (ours_out, ours_n) = broke(us);
    if theirs_out * 2 >= theirs_n.max(1) && theirs_n > 0 {
        say(100, true, "rout", format!("{theirs_out} of their {theirs_n} battalions of foot ran or were cut to pieces, and an army whose foot is gone is beaten."));
    }
    if ours_out * 2 >= ours_n.max(1) && ours_n > 0 {
        say(100, false, "rout", format!("{ours_out} of our {ours_n} battalions of foot ran or were cut to pieces, and an army whose foot is gone is beaten."));
    }

    // Fire: who did the greater execution, and with what.
    let killed = |i: usize| tl.kills[i].iter().sum::<u32>();
    let (ku, kt) = (killed(u), killed(t));
    if ku + kt >= 50 {
        if ku * 4 >= kt * 5 {
            say(60 + pct(ku, ku + kt) / 10, true, "musket", format!("Our fire did the greater execution: {ku} of theirs fell to it, {kt} of ours."));
        } else if kt * 4 >= ku * 5 {
            say(60 + pct(kt, ku + kt) / 10, false, "musket", format!("Their fire did the greater execution: {kt} of ours fell to it, {ku} of theirs."));
        }
    }
    let guns = |i: usize| tl.kills[i][Arm::Artillery as usize];
    if guns(u) >= 30 && pct(guns(u), ku) >= 40 {
        say(50, true, "roundshot", format!("Our guns did {}% of our killing.", pct(guns(u), ku)));
    }
    if guns(t) >= 30 && pct(guns(t), kt) >= 40 {
        say(55, false, "roundshot", format!("Their guns did {}% of their killing: keep the foot beyond the round shot, or behind a fold of the ground.", pct(guns(t), kt)));
    }

    // The charge.
    if tl.routs_horse[u] > 0 {
        say(45 + tl.routs_horse[u] * 5, true, "charge", format!("Our horse broke {} of their battalions by the charge.", tl.routs_horse[u]));
    }
    if tl.routs_horse[t] > 0 {
        say(50 + tl.routs_horse[t] * 5, false, "square", format!("Their horse broke {} of ours by the charge: foot that sees horse coming should form square.", tl.routs_horse[t]));
    }
    if tl.screen_hits[t] >= 40 && tl.screen_hits[t] > tl.screen_hits[u] * 2 {
        say(30, false, "musket", format!("Their skirmishers struck {} of ours from beyond musket range.", tl.screen_hits[t]));
    }

    // Slice 1: the generals, where they stood and what it cost them.
    for o in sim.officers.iter() {
        let ours = o.side == us;
        let who = if ours { format!("Our general, {},", o.name) } else { format!("Their general, {},", o.name) };
        match o.hurt {
            rl_sim::Hurt::Fallen => say(70, !ours, "general", format!("{who} fell, and his staff fought the rest of the day without him.")),
            rl_sim::Hurt::Wounded => say(45, !ours, "general", format!("{who} was wounded, and his orders came slowly after.")),
            rl_sim::Hurt::Fit => {}
        }
    }

    // Supply, on campaign.
    if sim.campaign.is_some() {
        let hungry = sim.bns.iter().filter(|b| b.side == us && b.alive > 0 && !b.supplied).count();
        if hungry > 0 {
            say(40 + hungry as u32 * 3, false, "supply", format!("{hungry} of our regiments ended the day out of supply, living on what was in their packs."));
        }
    }

    // What each side had left.
    let left = |side: Side| rl_sim::scenario::strength(sim, side) / 10;
    let (lu, lt) = (left(us), left(them));
    if lu.abs_diff(lt) >= 15 {
        let good = lu > lt;
        say(35, good, "cohesion", format!("We kept {lu}% of our fighting strength, they {lt}% of theirs."));
    }

    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter().map(|(_, r)| r).take(REASONS).collect()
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
                s.spawn(label(&f.title, "How the day was decided", 16.0, INK));
                s.spawn(Node { flex_direction: FlexDirection::Column, row_gap: px(3), margin: UiRect::vertical(px(6)), width: px(560), ..default() })
                    .with_children(|r| {
                        for i in 0..REASONS {
                            r.spawn((
                                Node { flex_direction: FlexDirection::Row, column_gap: px(8), display: Display::None, ..default() },
                                Part::Reason(i),
                                Lore("rout"),
                                Hoverable,
                            ))
                            .with_children(|row| {
                                row.spawn((label(&f.title, "·", 16.0, RULE), Pickable::IGNORE));
                                row.spawn((label(&f.body, "", 15.0, INK), Node { flex_grow: 1.0, flex_basis: px(0), ..default() }, Pickable::IGNORE));
                            });
                        }
                    });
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
    mut parts: Query<(&Part, &mut Text, &mut TextColor, Option<&mut CountUp>), Without<Lore>>,
    mut rows: Query<(&Part, &mut Node, &mut Lore, &Children), Without<Sheet>>,
    mut row_text: Query<(&mut Text, &mut TextColor), Without<Part>>,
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
    if opened {
        let why = reasons(sim, PLAYER);
        for (part, mut node, mut lore, kids) in &mut rows {
            let Part::Reason(i) = *part else { continue };
            let r = why.get(i);
            show(&mut node, r.is_some());
            let Some(r) = r else { continue };
            lore.0 = r.lore;
            if let Some(&k) = kids.get(1)
                && let Ok((mut t, mut c)) = row_text.get_mut(k)
            {
                set_text(&mut t, &r.text);
                c.0 = if r.good { GOOD } else { BAD };
            }
        }
    }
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
            Part::Reason(_) => {}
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

    #[test]
    fn the_day_is_explained_from_our_side() {
        let world = std::sync::Arc::new(rl_world::World::generate(rl_world::WorldParams { seed: 1809, size_m: 6_144, spacing_m: 32 }));
        let mut sim = rl_sim::scenario::battle(world, false);
        assert!(reasons(&sim, PLAYER).is_empty(), "nothing has happened yet");
        let us = PLAYER;
        let them = us.foe();
        // Their foot all broken, our guns doing the killing, their horse
        // breaking one of ours.
        for b in sim.bns.iter_mut().filter(|b| b.side == them && b.kind == Arm::Infantry) {
            b.morale = Morale::Routing;
        }
        sim.tally.kills[us.idx()][Arm::Artillery as usize] = 400;
        sim.tally.kills[us.idx()][Arm::Infantry as usize] = 200;
        sim.tally.kills[them.idx()][Arm::Infantry as usize] = 150;
        sim.tally.routs_horse[them.idx()] = 1;
        let r = reasons(&sim, us);
        assert!(r.len() <= REASONS && r.len() >= 3, "{r:?}");
        assert_eq!(r[0].lore, "rout");
        assert!(r[0].good && r[0].text.contains("their"));
        assert!(r.iter().any(|x| x.lore == "roundshot" && x.good));
        assert!(r.iter().any(|x| x.lore == "square" && !x.good));
        for x in &r {
            assert!(crate::lore::entry(x.lore).is_some(), "{} has a handbook page", x.lore);
        }
        // From their side the same day reads the other way.
        let theirs = reasons(&sim, them);
        assert!(!theirs[0].good);
    }
}
