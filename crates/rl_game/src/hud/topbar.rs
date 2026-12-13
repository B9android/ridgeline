//! The banner across the top: the hour, the pace of time, the two armies'
//! standing strength, wind and smoke, the view, and on campaign the purse.

use super::{Action, HudFonts, Lore, Tip, set_text, show, theme::*};
use crate::{AppState, GameSet, camera::CamRig, input::PLAYER, sim_bridge::SimRes};
use bevy::prelude::*;
use rl_sim::{Morale, Side};

pub fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Battle), setup).add_systems(Update, update.in_set(GameSet::Present));
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Day,
    Clock,
    Speed,
    Pace,
    PauseLabel,
    HurryLabel,
    Men(Side),
    Fill(Side),
    Wind,
    Smoke,
    // ui: the weather's own section.
    Sky,
    Air,
    Sight,
    SkyTip,
    View,
    Purse,
    PurseRow,
}

fn section(p: &mut ChildSpawnerCommands, f: impl FnOnce(&mut ChildSpawnerCommands)) {
    p.spawn(Node {
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        padding: UiRect::horizontal(px(12)),
        ..default()
    })
    .with_children(f);
}

fn divider(p: &mut ChildSpawnerCommands) {
    p.spawn((
        Node { width: px(1), align_self: AlignSelf::Stretch, margin: UiRect::vertical(px(2)), ..default() },
        BackgroundColor(RULE.with_alpha(0.5)),
    ));
}

fn small_button(p: &mut ChildSpawnerCommands, fonts: &HudFonts, text: &str, key: KeyCode, tip: &str, slot: Option<Slot>) {
    small_action(p, fonts, text, Action::Key(key), tip, slot);
}

fn small_action(p: &mut ChildSpawnerCommands, fonts: &HudFonts, text: &str, action: Action, tip: &str, slot: Option<Slot>) {
    let mut e = p.spawn((
        Node {
            padding: UiRect::axes(px(7), px(1)),
            margin: UiRect::right(px(4)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(2)),
            ..default()
        },
        BackgroundColor(PAPER_HI),
        BorderColor::all(RULE.with_alpha(0.8)),
        action,
        Tip(tip.into()),
        super::card::Hoverable,
    ));
    e.with_children(|b| {
        let mut t = b.spawn(label(&fonts.body, text, 13.0, INK));
        if let Some(s) = slot {
            t.insert(s);
        }
    });
}

fn setup(mut commands: Commands, fonts: Res<HudFonts>) {
    let f = &*fonts;
    commands
        .spawn((
            paper(Node {
                position_type: PositionType::Absolute,
                top: px(8),
                left: percent(50),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                padding: UiRect::axes(px(6), px(5)),
                ..default()
            }),
            UiTransform::from_translation(Val2::new(percent(-50), px(0))),
            Name::new("hud: top bar"),
        ))
        .with_children(|bar| {
            bar.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Stretch, ..default() }).with_children(|row| {
                section(row, |s| {
                    s.spawn((label(&f.title, "", 12.0, INK_SOFT), Slot::Day));
                    s.spawn((label(&f.title, "", 28.0, INK), Slot::Clock));
                });
                divider(row);
                section(row, |s| {
                    s.spawn((label(&f.title, "", 20.0, INK), Slot::Speed));
                    s.spawn((label(&f.body, "", 12.0, INK_SOFT), Slot::Pace));
                    s.spawn(Node { flex_direction: FlexDirection::Row, margin: UiRect::top(px(3)), ..default() }).with_children(|b| {
                        small_button(b, f, "slower", KeyCode::Minus, "Halve the pace of time (-)", None);
                        small_button(b, f, "pause", KeyCode::Space, "Stop or start the clock (Space)", Some(Slot::PauseLabel));
                        small_button(b, f, "faster", KeyCode::Equal, "Double the pace of time (+)", None);
                        small_action(
                            b,
                            f,
                            "until news",
                            Action::Hurry,
                            "Run the clock flat out until the next dispatch arrives, then stop to read it. Click again to stop hurrying.",
                            Some(Slot::HurryLabel),
                        );
                    });
                });
                divider(row);
                section(row, |s| {
                    for side in Side::BOTH {
                        s.spawn(Node {
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            margin: UiRect::vertical(px(2)),
                            ..default()
                        })
                        .with_children(|r| {
                            r.spawn((Node { width: px(58), ..default() }, children![(label(&f.title, side_name(side), 15.0, side_color(side)))]));
                            gauge(r, px(100), 9.0, side_color(side), Slot::Fill(side));
                            r.spawn((
                                label(&f.body, "", 14.0, INK),
                                Slot::Men(side),
                                Node { margin: UiRect::left(px(8)), min_width: px(100), ..default() },
                            ));
                        });
                    }
                });
                divider(row);
                // ui: the weather, with what it does in the tip.
                row.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::Center,
                        padding: UiRect::horizontal(px(12)),
                        min_width: px(130),
                        ..default()
                    },
                    Tip::default(),
                    Lore("weather"),
                    Slot::SkyTip,
                ))
                .with_children(|s| {
                    s.spawn((label(&f.title, "", 20.0, INK), Slot::Sky));
                    s.spawn((label(&f.body, "", 14.0, INK), Slot::Air));
                    s.spawn((label(&f.body, "", 12.0, INK_SOFT), Slot::Sight));
                });
                divider(row);
                section(row, |s| {
                    s.spawn((label(&f.body, "", 14.0, INK), Slot::Wind));
                    s.spawn((label(&f.body, "", 14.0, INK), Slot::Smoke, Lore("smoke")));
                    s.spawn((label(&f.body, "", 12.0, INK_SOFT), Slot::View));
                });
            });
            bar.spawn((
                Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, width: percent(100), ..default() },
                Slot::PurseRow,
            ))
            .with_children(|r| {
                r.spawn(rule());
                r.spawn((label(&f.body, "", 14.0, INK), Slot::Purse, Tip::default(), Lore("purse")));
            });
        });
}

fn update(
    s: Res<SimRes>,
    hurry: Res<crate::command_ui::Hurry>,
    rig: Res<CamRig>,
    mut texts: Query<(&Slot, &mut Text, Option<&mut Tip>)>,
    mut nodes: Query<(&Slot, &mut Node), Without<Text>>,
    mut sky_tip: Query<(&Slot, &mut Tip), Without<Text>>,
) {
    let sim = &s.sim;
    let t = sim.time_of_day_s();
    let day = sim.tick / (24 * rl_sim::campaign::HOUR) + 1;
    // The enemy as headquarters knows it, when the player is not shown the
    // whole field (see `crate::fog`): reported strength, not the truth.
    let fogged = |side: Side| side != crate::input::PLAYER && !s.fog.is_empty();
    let reported = || -> (u32, usize) {
        let belief = &sim.belief[crate::input::PLAYER.idx()];
        (belief.iter().map(|c| c.strength).sum(), belief.iter().filter(|c| c.routing).count())
    };
    let men = |side: Side| -> (u32, u32, usize) {
        if fogged(side) {
            let (seen, running) = reported();
            let all = sim.bns.iter().filter(|b| b.side == side).map(|b| b.men).sum();
            return (seen, all, running);
        }
        sim.bns
            .iter()
            .filter(|b| b.side == side)
            .fold((0, 0, 0), |(a, m, r), b| (a + b.alive, m + b.men, r + (b.alive > 0 && b.morale == Morale::Routing) as usize))
    };
    let (wx, wy) = sim.smoke.wind.to_f32();
    let from = ["E", "NE", "N", "NW", "W", "SW", "S", "SE"][(((-wy).atan2(-wx).to_degrees() + 382.5) % 360.0 / 45.0) as usize % 8];
    let wind = (wx * wx + wy * wy).sqrt();
    let smoky = sim.smoke.densest(usize::MAX, 300).len();
    for (slot, mut text, tip) in &mut texts {
        let v = match *slot {
            Slot::Day => {
                if sim.campaign.is_some() {
                    format!("Day {day}")
                } else {
                    let part = match t / 3600 % 24 {
                        4..=11 => "Morning",
                        12..=16 => "Afternoon",
                        17..=20 => "Evening",
                        _ => "Night",
                    };
                    part.to_string()
                }
            }
            Slot::Clock => hm(t),
            Slot::Speed => {
                if s.paused {
                    "Paused".into()
                } else if hurry.back_to.is_some() {
                    "Until news…".into()
                } else {
                    format!("Time ×{}", s.speed)
                }
            }
            Slot::Pace => {
                if !s.paused && s.effective < s.speed * 0.8 {
                    format!("the field keeps up at ×{:.1}", s.effective)
                } else {
                    "Space pauses, + and - set the pace".into()
                }
            }
            Slot::PauseLabel => (if s.paused { "resume" } else { "pause" }).into(),
            Slot::HurryLabel => (if hurry.back_to.is_some() { "stop" } else { "until news" }).into(),
            Slot::Men(side) => {
                let (alive, _, running) = men(side);
                let mut out = if fogged(side) { format!("{} reported", thousands(alive)) } else { format!("{} men", thousands(alive)) };
                if running > 0 {
                    out += &format!(", {running} running");
                }
                out
            }
            Slot::Wind => {
                if wind < 0.3 {
                    "Still air".to_string()
                } else {
                    format!("Wind {wind:.1} m/s from the {from}")
                }
            }
            Slot::Sky => {
                let name = sim.weather.sky.name();
                format!("{}{}", name[..1].to_uppercase(), &name[1..])
            }
            Slot::Air => {
                let w = &sim.weather;
                let temp: f32 = w.temp_c.to_num();
                let snow: f32 = w.snow_cm.to_num();
                let ground = if snow >= 1.0 {
                    format!("{snow:.0} cm of snow")
                } else if w.deep_mud() {
                    "deep mud".into()
                } else if w.mud.to_num::<f32>() > 0.15 {
                    "wet ground".into()
                } else {
                    "dry ground".into()
                };
                format!("{temp:.0}°C · {ground}")
            }
            Slot::Sight => {
                let w = &sim.weather;
                let sight = (w.visibility().to_num::<f32>() * 100.0).round();
                let misfire = (w.misfire_add().to_num::<f32>() * 100.0).round();
                let mut line = if sight >= 100.0 { "Clear sight".to_string() } else { format!("Sight {sight:.0}% of a clear day") };
                if misfire > 0.0 {
                    line += &format!(" · misfires +{misfire:.0}%");
                }
                line
            }
            Slot::Smoke => match smoky {
                0 => "The field is clear".into(),
                1..=10 => format!("Smoke drifting ({smoky} banks)"),
                _ => format!("Thick smoke ({smoky} banks)"),
            },
            Slot::View => {
                let band = crate::bands::band_for(rig.dist).name();
                format!("view: {band}, {:.0} m up", rig.dist)
            }
            Slot::Purse => {
                let Some(c) = &sim.campaign else { continue };
                let i = PLAYER.idx();
                let p = c.purse[i];
                let hungry = sim.bns.iter().filter(|b| b.side == PLAYER && b.alive > 0 && !b.supplied).count();
                let mut line = format!(
                    "Treasury {} · Recruits {} · Doctrine {} pts ({}/10 toward the next) · Towns {} to {}",
                    p.money,
                    p.recruits,
                    p.points,
                    p.merit,
                    c.towns_held(PLAYER),
                    c.towns_held(PLAYER.foe())
                );
                if hungry > 0 {
                    line += &format!(" · {hungry} units out of supply");
                }
                if let Some(mut tip) = tip {
                    let mut t = String::new();
                    for side in Side::BOTH {
                        let who = if c.marshals.iter().any(|m| m.side == side) { "a marshal" } else { "you" };
                        t += &format!(
                            "{} (commanded by {who}): {} towns, {} regiments raised, {} men straggled\n",
                            side_name(side),
                            c.towns_held(side),
                            c.raised[side.idx()],
                            c.stragglers[side.idx()]
                        );
                    }
                    for town in c.towns.iter().filter(|t| t.works.is_some()) {
                        let (b, side, left) = town.works.expect("filtered");
                        t += &format!("\n{} building a {} at {} ({left} h left)", side_name(side), b.name(), town.name);
                    }
                    if tip.0 != t {
                        tip.0 = t;
                    }
                }
                line
            }
            _ => continue,
        };
        set_text(&mut text, &v);
    }
    for (slot, mut tip) in &mut sky_tip {
        if *slot == Slot::SkyTip {
            let t = weather_tip(&sim.weather);
            if tip.0 != t {
                tip.0 = t;
            }
        }
    }
    for (slot, mut node) in &mut nodes {
        match *slot {
            Slot::Fill(side) => {
                let (alive, all, _) = men(side);
                let w = percent(100.0 * alive as f32 / all.max(1) as f32);
                if node.width != w {
                    node.width = w;
                }
            }
            Slot::PurseRow => show(&mut node, sim.campaign.is_some()),
            _ => {}
        }
    }
}

/// ui: what the weather does to the armies, in words.
fn weather_tip(w: &rl_sim::weather::Weather) -> String {
    use rl_sim::weather::Sky;
    let mut out = match w.sky {
        Sky::Clear => "A clear sky: men see as far as the ground lets them.".to_string(),
        Sky::Cloudy => "Cloud, but dry: sight and powder are as on a clear day.".to_string(),
        Sky::Overcast => "A low grey sky: sight falls to 90% of a clear day.".to_string(),
        Sky::Rain => "Rain: wet priming makes muskets misfire 12% more often, sight falls to 60%, and the ground turns to mud.".to_string(),
        Sky::Storm => "A storm: muskets misfire 28% more often and men see 40% as far. The ground floods and turns to mud.".to_string(),
        Sky::Snow => "Snow: muskets misfire 8% more often and sight falls to half. Lying snow slows the march and hides the forage.".to_string(),
        Sky::Fog => "Fog: men see barely a fifth as far. Officers report late and guns fire blind.".to_string(),
    };
    if w.deep_mud() {
        out += "\nDeep mud: round shot buries itself where it lands instead of bounding on, and the march is slow.";
    } else if w.mud.to_num::<f32>() > 0.15 {
        out += "\nWet ground: the going is slower off the roads.";
    }
    let snow: f32 = w.snow_cm.to_num();
    if snow >= 1.0 {
        out += &format!("\n{snow:.0} cm of snow: foragers find {:.0}% of what a dry day gives.", w.forage_share().to_num::<f32>() * 100.0);
    }
    if w.flood.to_num::<f32>() > 0.2 {
        out += "\nThe rivers are up: fords may be too deep to wade.";
    }
    out += if w.dynamic { "\nThe sky may change every half hour." } else { "\nThe sky holds for this battle." };
    out
}
