//! The campaign map (C): the whole island as an engraved paper map of about
//! 1810 (see [`super::papermap`]), with the towns lettered by hand, each
//! with a pennant in its holder's colours, our regiments as blue blocks and
//! the enemy as headquarters last heard of him in red, a cartouche, a scale
//! of leagues and the state of the war beside it.
//!
//! Click the map to look there; click a town of ours for its works and
//! recruiting. The map is drawn once, off the main thread, when the
//! campaign starts; the armies are painted over a copy while it is open.

use super::{
    HudFonts, HudPointer, Tip,
    papermap::{self, Style, ink},
    screens::{Screen, sync_root},
    theme::*,
    widgets::{PaperButton, button_with},
};
use crate::{
    AppState, GameSet,
    command_ui::{Menu, Selection},
    input::PLAYER,
    sim_bridge::SimRes,
};
use bevy::{
    asset::RenderAssetUsages,
    picking::events::PointerClick,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
    ui::UiGlobalTransform,
};
use rl_sim::politics::TaskState;
use rl_sim::{Arm, Side};

pub fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Battle), start)
        .add_systems(
            Update,
            (finish, sync, paint, situation)
                .chain()
                .in_set(GameSet::Present),
        )
        .add_observer(on_click);
}

const N: usize = 1024;
const STYLE: Style = Style { n: N, frame: true };

/// The drawn island and the image shown.
#[derive(Resource)]
struct Chart {
    task: Option<Task<Vec<u8>>>,
    base: Option<Vec<u8>>,
    image: Handle<Image>,
    next: f32,
}

#[derive(Component)]
struct Root;
#[derive(Component)]
struct MapImage;
#[derive(Component)]
struct Situation;
#[derive(Component)]
struct DayLine;

#[derive(Component, Clone, Copy, Debug)]
enum Act {
    Close,
    Town(u32),
    /// M14: read a letter, with its sender.
    Read(u32),
}

fn start(mut commands: Commands, s: Res<SimRes>, mut images: ResMut<Assets<Image>>) {
    if s.sim.campaign.is_none() {
        return;
    }
    let world = s.sim.world.clone();
    let task = AsyncComputeTaskPool::get().spawn(async move { papermap::draw(&world, STYLE) });
    let mut img = Image::new_fill(
        Extent3d {
            width: N as u32,
            height: N as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[236, 224, 193, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    img.data = Some((0..N * N).flat_map(|_| [236u8, 224, 193, 255]).collect());
    let image = images.add(img);
    commands.insert_resource(Chart {
        task: Some(task),
        base: None,
        image,
        next: 0.0,
    });
}

fn finish(chart: Option<ResMut<Chart>>) {
    let Some(mut chart) = chart else { return };
    if let Some(task) = &mut chart.task
        && let Some(px) = check_ready(task)
    {
        chart.base = Some(px);
        chart.task = None;
        chart.next = 0.0;
    }
}

fn sync(
    mut commands: Commands,
    screen: Res<Screen>,
    roots: Query<Entity, With<Root>>,
    fonts: Res<HudFonts>,
    s: Res<SimRes>,
    chart: Option<ResMut<Chart>>,
    windows: Query<&Window>,
    ui: Res<UiScale>,
) {
    if !sync_root(&mut commands, &screen, Screen::Map, &roots) {
        return;
    }
    let (Some(mut chart), Some(c)) = (chart, &s.sim.campaign) else {
        return;
    };
    chart.next = 0.0;
    let f = &*fonts;
    let win = windows
        .single()
        .map(|w| Vec2::new(w.width(), w.height()))
        .unwrap_or(Vec2::new(1600.0, 900.0))
        // In interface units: the papers are scaled to the window.
        / ui.0.max(0.1);
    let side = (win.y - 40.0).min(win.x - 420.0).max(360.0);
    let world = &s.sim.world;
    let pct = |x: f32, y: f32| {
        let (px, py) = papermap::to_px(world, STYLE, x, y);
        (px / N as f32 * 100.0, py / N as f32 * 100.0)
    };
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                column_gap: px(16),
                ..default()
            },
            BackgroundColor(Color::srgba(0.10, 0.08, 0.05, 0.86)),
            GlobalZIndex(70),
            Root,
            Name::new("hud: campaign map"),
        ))
        .with_children(|bg| {
            // The sheet itself.
            bg.spawn((
                ImageNode::new(chart.image.clone()),
                Node {
                    width: px(side),
                    height: px(side),
                    ..default()
                },
                BoxShadow::new(
                    Color::srgba(0.0, 0.0, 0.0, 0.7),
                    px(0),
                    px(5),
                    px(0),
                    px(18),
                ),
                MapImage,
                Tip(
                    "Click to look there. Click a town of ours for its works and recruiting."
                        .into(),
                ),
            ))
            .with_children(|m| {
                let scale = side / N as f32;
                // Town names, lettered by rank, each with its holder's pennant.
                for (i, t) in c.towns.iter().enumerate() {
                    let (x, y) = t.pos.to_f32();
                    let (lx, ly) = pct(x, y);
                    let capital = world
                        .settlements
                        .iter()
                        .any(|st| st.city && st.name == t.name);
                    let (text, face, size) = match t.rank {
                        _ if capital => (t.name.to_uppercase(), &f.title, 22.0),
                        0 => (t.name.clone(), &f.title, 18.0),
                        1 => (t.name.clone(), &f.body, 16.0),
                        _ => (t.name.clone(), &f.body, 14.0),
                    };
                    let size = size * scale.clamp(0.9, 1.2);
                    let holder = t.owner.map_or(INK_FAINT, side_color);
                    let mut tip = format!(
                        "{}{}\n{}\nGarrison {} of {} · yields {} recruits and {} coin an hour",
                        t.name,
                        if capital { " (the capital)" } else { "" },
                        t.owner.map_or("Unheld".to_string(), |s| format!(
                            "Held by the {}",
                            side_name(s)
                        )),
                        t.garrison,
                        t.max_garrison(),
                        t.yield_per_hour().0,
                        t.yield_per_hour().1
                    );
                    let built: Vec<&str> = rl_sim::campaign::Building::ALL
                        .iter()
                        .filter(|b| t.has(**b))
                        .map(|b| b.name())
                        .collect();
                    if !built.is_empty() {
                        tip += &format!("\nBuilt: {}", built.join(", "));
                    }
                    // Why it is or is not falling, in the siege's own terms.
                    match s.sim.town_state(i as u32) {
                        Some(rl_sim::territory::TownState::Quiet) | None => {}
                        Some(st) => tip += &format!("\n{}", st.describe(side_name)),
                    }
                    if t.owner != Some(PLAYER) {
                        tip += &format!(
                            "\nTo take it: more foot or guns than its garrison, alone within {} m, for {} h",
                            rl_sim::campaign::HOLD_M,
                            t.capture_hours()
                        );
                    }
                    if let Some(k) = c.province_of(i as u32) {
                        let p = &c.provinces[k];
                        let seat = if p.seat as usize == i { "Seat of " } else { "In " };
                        tip += &format!("\n{seat}{} ({})", p.name, province_holder(p.owner));
                    }
                    if t.owner == Some(PLAYER) {
                        tip += "\nClick for its works and recruiting";
                    }
                    m.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: percent(lx + 0.8),
                            top: percent(ly - 1.1),
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: px(3),
                            ..default()
                        },
                        Act::Town(i as u32),
                        Tip(tip),
                        super::Lore("town"),
                    ))
                    .with_children(|l| {
                        l.spawn((
                            Node {
                                width: px(5),
                                height: px(8),
                                ..default()
                            },
                            BackgroundColor(holder),
                            Pickable::IGNORE,
                        ));
                        l.spawn((
                            Text::new(text),
                            TextFont {
                                style: if t.rank >= 1 {
                                    bevy::text::FontStyle::Italic
                                } else {
                                    bevy::text::FontStyle::Normal
                                },
                                ..font(face, size)
                            },
                            TextColor(ink_color(ink::INK)),
                            TextShadow {
                                offset: Vec2::new(0.0, 0.0),
                                color: ink_color(ink::PAPER).with_alpha(0.9),
                            },
                            Pickable::IGNORE,
                        ));
                    });
                }
                // Provinces: each name at its centre, in its holder's ink.
                for p in &c.provinces {
                    let (lx, ly) = pct(p.centre.0 as f32, p.centre.1 as f32);
                    let ink = p.owner.map_or(ink_color(ink::INK).with_alpha(0.75), |o| side_color(o).with_alpha(0.95));
                    let (needs_seat, more) = p.wanting(&c.towns, &c.regions, PLAYER);
                    let tip = format!(
                        "{}\n{} · {} towns, {} regions\nHeld by whoever holds its seat, {}, and half its regions.{}",
                        p.name,
                        province_holder(p.owner),
                        p.towns.len(),
                        p.regions.len(),
                        c.towns[p.seat as usize].name,
                        if p.owner == Some(PLAYER) {
                            format!("\nIts towns yield us {}% more coin.", rl_sim::territory::PROVINCE_MONEY_PCT)
                        } else if needs_seat {
                            format!("\nWe need its seat{}.", if more > 0 { format!(" and {more} more regions") } else { String::new() })
                        } else {
                            format!("\nWe need {more} more of its regions.")
                        }
                    );
                    m.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: percent(lx - 6.0),
                            top: percent(ly + 3.0),
                            width: percent(12.0),
                            justify_content: JustifyContent::Center,
                            ..default()
                        },
                        Tip(tip),
                    ))
                    .with_children(|l| {
                        l.spawn((
                            Text::new(p.name.to_uppercase()),
                            TextFont { style: bevy::text::FontStyle::Italic, ..font(&f.body, 13.0 * scale.clamp(0.9, 1.2)) },
                            TextColor(ink),
                            TextLayout::justify(Justify::Center),
                            Pickable::IGNORE,
                        ));
                    });
                }
                // The cartouche, in the lower right (the scale of leagues is lower left).
                m.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        right: percent(6.5),
                        bottom: percent(7.0),
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        padding: UiRect::axes(px(16.0 * scale), px(8.0 * scale)),
                        border: UiRect::all(px(3)),
                        ..default()
                    },
                    BackgroundColor(ink_color(ink::PAPER).with_alpha(0.93)),
                    BorderColor::all(ink_color(ink::INK)),
                    Outline {
                        width: px(1),
                        offset: px(3),
                        color: ink_color(ink::INK),
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|k| {
                    let s15 = 15.0 * scale.clamp(0.8, 1.1);
                    k.spawn((
                        label(&f.body, "A New Map of the", s15 * 0.85, ink_color(ink::INK)),
                        Italic,
                        Pickable::IGNORE,
                    ));
                    k.spawn((
                        label(
                            &f.title,
                            format!("Island No. {}", world.params.seed),
                            s15 * 1.6,
                            ink_color(ink::INK),
                        ),
                        Pickable::IGNORE,
                    ));
                    k.spawn((
                        label(
                            &f.body,
                            "shewing the Towns, Roads & Rivers",
                            s15 * 0.8,
                            ink_color(ink::SEPIA),
                        ),
                        Pickable::IGNORE,
                    ));
                    k.spawn((
                        label(
                            &f.body,
                            "with the Positions of the Armies",
                            s15 * 0.8,
                            ink_color(ink::SEPIA),
                        ),
                        Pickable::IGNORE,
                    ));
                    k.spawn((
                        label(&f.body, "", s15 * 0.8, ink_color(ink::INK)),
                        DayLine,
                        Pickable::IGNORE,
                    ));
                });
                // The scale's words, over the bar the drawing laid.
                let ((sx, sy), league) = papermap::scale_bar_at(world, STYLE);
                m.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: percent(sx / N as f32 * 100.0),
                        top: percent((sy - 22.0) / N as f32 * 100.0),
                        width: percent(league / N as f32 * 100.0),
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                    Pickable::IGNORE,
                    children![(
                        label(
                            &f.body,
                            "One League",
                            12.0 * scale.clamp(0.8, 1.2),
                            ink_color(ink::INK)
                        ),
                        Italic,
                        Pickable::IGNORE
                    )],
                ));
            });
            // The state of the war.
            bg.spawn(paper(Node {
                width: px(360),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(14)),
                row_gap: px(4),
                ..default()
            }))
            .with_children(|p| {
                p.spawn(Node {
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|h| {
                    h.spawn(label(&f.title, "The Campaign", 24.0, INK));
                    button_with(
                        h,
                        &f.body,
                        "Close (C)",
                        14.0,
                        PaperButton::default(),
                        Node::default(),
                        Act::Close,
                    );
                });
                p.spawn(rule());
                p.spawn((label(&f.body, "", 14.0, INK), Situation));
                p.spawn(rule());
                // M14: letters from the government and the patrons of the towns.
                if let Some(pol) = c.politics.as_ref() {
                    p.spawn(label(&f.title, "Letters", 15.0, INK));
                    let open: Vec<_> = pol.open_tasks(PLAYER).collect();
                    if open.is_empty() {
                        p.spawn(label(&f.body, "Nothing awaits your answer.", 13.0, INK_SOFT));
                    }
                    for t in open {
                        let from = match t.patron {
                            None => "From the capital".to_string(),
                            Some(k) => format!("From {}", pol.patrons[k as usize].name),
                        };
                        p.spawn(label(&f.body, &from, 12.0, INK_SOFT));
                        p.spawn(label(&f.body, &t.text, 13.0, INK));
                        if t.reply.is_some() {
                            p.spawn(label(&f.body, "Answered: it shall be done.", 12.0, INK_SOFT));
                        }
                        button_with(p, &f.body, "Read the letter", 13.0, PaperButton::default(), Node::default(), Act::Read(t.id));
                    }
                    let done = pol.tasks.iter().filter(|t| t.side == PLAYER && t.state == TaskState::Met).count();
                    if done > 0 {
                        p.spawn(label(&f.body, &format!("{done} asked of you and done."), 12.0, INK_SOFT));
                    }
                    p.spawn(rule());
                }
                p.spawn(label(&f.title, "Key", 15.0, INK));
                for (c, what) in [
                    (FRENCH, "Our regiments (gilt: selected)"),
                    (ALLIED, "The enemy, as last reported"),
                    (ink_color(ink::TOWN), "Towns; the capital walled"),
                    (ink_color(ink::ROAD), "Roads; highways double"),
                    (ink_color(ink::WATER_INK), "Rivers, lakes and the sea"),
                ] {
                    p.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: px(8),
                        ..default()
                    })
                    .with_children(|r| {
                        r.spawn((
                            Node {
                                width: px(14),
                                height: px(9),
                                border: UiRect::all(px(1)),
                                ..default()
                            },
                            BackgroundColor(c),
                            BorderColor::all(INK),
                        ));
                        r.spawn(label(&f.body, what, 13.0, INK));
                    });
                }
                p.spawn(label(
                    &f.body,
                    "Hachures shade the hills: the darker, the steeper.",
                    13.0,
                    INK_SOFT,
                ));
            });
        });
}

#[derive(Component)]
struct Italic;

/// The enemy's will as rumour has it: words, not a number.
fn rumour(will: i32) -> &'static str {
    match will {
        800.. => "resolute",
        550..=799 => "steady",
        350..=549 => "wavering",
        _ => "near breaking",
    }
}

fn aim_text(c: &rl_sim::campaign::Campaign, i: rl_sim::politics::Interest) -> String {
    use rl_sim::politics::Interest::*;
    let name = |t: u32| c.towns.get(t as usize).map_or(String::new(), |t| t.name.clone());
    match i {
        Hold { town } => format!("Hold {}", name(town)),
        Grain { min } => format!("Grain: {min} farming towns"),
        Ports { min } => format!("A port ({min})"),
        Relieve { town } => format!("Relieve {}", name(town)),
        Garrison { town, hours } => format!("Garrison {} {hours} h", name(town)),
        Build { town, building } => format!("A {} at {}", building.name(), name(town)),
        Convoy { town } => format!("A train to {}", name(town)),
        Reach { town } => format!("Reach {}", name(town)),
        BreakArmy => "Break the enemy's army".into(),
        TakeCapital => "Take the enemy's capital".into(),
    }
}

fn ink_color(c: [f32; 3]) -> Color {
    Color::srgb(c[0], c[1], c[2])
}

/// The words beside the map: day, towns, armies, purse.
fn situation(
    screen: Res<Screen>,
    s: Res<SimRes>,
    mut texts: Query<&mut Text, With<Situation>>,
    mut day: Query<&mut Text, (With<DayLine>, Without<Situation>)>,
    mut italic: Query<&mut TextFont, Added<Italic>>,
) {
    for mut f in &mut italic {
        f.style = bevy::text::FontStyle::Italic;
    }
    if *screen != Screen::Map {
        return;
    }
    let Some(c) = &s.sim.campaign else { return };
    let sim = &s.sim;
    let d = sim.tick / (24 * rl_sim::campaign::HOUR) + 1;
    for mut t in &mut day {
        super::set_text(
            &mut t,
            &format!("Day {d} of the Campaign, {}", hm(sim.time_of_day_s())),
        );
    }
    let mut out = String::new();
    for side in Side::BOTH {
        let (n, men) = sim
            .bns
            .iter()
            .filter(|b| b.side == side && b.alive > 0)
            .fold((0, 0), |a, b| (a.0 + 1, a.1 + b.alive));
        let who = if side == PLAYER {
            "Ours"
        } else {
            "The enemy's"
        };
        let shown = if side == PLAYER {
            format!("{n} regiments, {} men", thousands(men))
        } else {
            let seen: u32 = sim.belief[PLAYER.idx()].iter().map(|c| c.strength).sum();
            match sim.belief[PLAYER.idx()].len() {
                0 => "no sightings reported".to_string(),
                n => format!("{n} units reported, about {} men", thousands(seen)),
            }
        };
        let (towns, regions, provinces) = (c.towns_held(side), c.regions_held(side), c.provinces_held(side));
        let s = |n: usize| if n == 1 { "" } else { "s" };
        out += &format!(
            "{who}: {towns} town{}, {regions} region{} and {provinces} province{} held. {shown}.\n",
            s(towns),
            s(regions),
            s(provinces)
        );
    }
    if let Some(pol) = c.politics.as_ref() {
        let ours = pol.gov(PLAYER);
        let theirs = pol.gov(PLAYER.foe());
        out += &format!(
            "\nWe serve {}. Our standing: {} ({}).\nThe nation's will {} / 1000; the enemy's, by rumour, {}.\n",
            ours.kind.name(),
            ours.standing,
            rl_sim::politics::Politics::tier(ours.standing),
            ours.will,
            rumour(theirs.will),
        );
        let aims: Vec<String> = ours.aims.iter().map(|a| format!("{} {}", if a.met { "✓" } else { "·" }, aim_text(c, a.interest))).collect();
        if !aims.is_empty() {
            out += &format!("War aims:\n{}\n", aims.join("\n"));
        }
        if ours.recalled {
            out += "\nYou have been recalled.\n";
        }
        if let Some(peace) = pol.peace {
            let us = peace.winner().map(|w| if w == PLAYER { "in our favour" } else { "against us" }).unwrap_or("for both");
            out += &format!("\nPeace: {}, {us}.\n", peace.terms.name());
        }
    }
    let p = c.purse[PLAYER.idx()];
    out += &format!(
        "\nTreasury {} · Recruits {} · Doctrine {} pts\n",
        p.money, p.recruits, p.points
    );
    let besieged: Vec<String> = c
        .towns
        .iter()
        .filter_map(|t| {
            t.siege
                .map(|(s, h)| format!("{} besieged by the {} ({h} h)", t.name, side_name(s)))
        })
        .collect();
    if !besieged.is_empty() {
        out += &format!("\n{}\n", besieged.join("\n"));
    }
    let works: Vec<String> = c
        .towns
        .iter()
        .filter_map(|t| {
            t.works
                .filter(|w| w.1 == PLAYER)
                .map(|(b, _, left)| format!("A {} at {} ({left} h left)", b.name(), t.name))
        })
        .collect();
    if !works.is_empty() {
        out += &format!("\nBuilding: {}\n", works.join("; "));
    }
    for mut t in &mut texts {
        super::set_text(&mut t, out.trim_end());
    }
}

fn c8(c: Color) -> [f32; 3] {
    let s = c.to_srgba();
    [s.red, s.green, s.blue]
}

/// Paint the armies over the drawn map while it is open.
fn paint(
    time: Res<Time>,
    screen: Res<Screen>,
    s: Res<SimRes>,
    sel: Res<Selection>,
    chart: Option<ResMut<Chart>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(mut chart) = chart else { return };
    if *screen != Screen::Map || chart.base.is_none() {
        return;
    }
    let now = time.elapsed_secs();
    if now < chart.next {
        return;
    }
    chart.next = now + 0.25;
    let sim = &s.sim;
    let mut buf = chart.base.clone().expect("checked");
    // territory: a wash over each region in its holder's colour, its border
    // inked where the holders differ (and dotted between regions alike).
    if let Some(c) = &sim.campaign
        && !c.regions.is_empty()
    {
        let ids: Vec<u32> = (0..N * N)
            .map(|k| {
                let (x, y) = papermap::from_px(&sim.world, STYLE, (k % N) as f32 + 0.5, (k / N) as f32 + 0.5);
                c.region_map.at_m(x, y).map_or(u32::MAX, |r| r)
            })
            .collect();
        let tint = |r: u32| -> Option<[f32; 3]> {
            let reg = c.regions.get(r as usize)?;
            if reg.hold.is_some() {
                return Some(c8(GILT));
            }
            reg.owner.map(|o| c8(side_color(o)))
        };
        for y in 0..N {
            for x in 0..N {
                let k = y * N + x;
                let r = ids[k];
                if r == u32::MAX {
                    continue;
                }
                let right = if x + 1 < N { ids[k + 1] } else { r };
                let down = if y + 1 < N { ids[k + N] } else { r };
                let edge = (right != r && right != u32::MAX) || (down != r && down != u32::MAX);
                let i = k * 4;
                if edge {
                    let owner = |q: u32| c.regions.get(q as usize).and_then(|g| g.owner);
                    let front = owner(r) != owner(right) && right != r || owner(r) != owner(down) && down != r;
                    if front || (x + y) % 3 == 0 {
                        let a = if front { 0.85 } else { 0.35 };
                        for ch in 0..3 {
                            buf[i + ch] = (buf[i + ch] as f32 * (1.0 - a) + ink::INK[ch] * 255.0 * a) as u8;
                        }
                    }
                    continue;
                }
                if let Some(t) = tint(r) {
                    for ch in 0..3 {
                        buf[i + ch] = (buf[i + ch] as f32 * 0.78 + t[ch] * 255.0 * 0.22) as u8;
                    }
                }
            }
        }
    }
    let mut mark = |x: f32, y: f32, color: [f32; 3], w: f32, h: f32, hollow: bool, arm: Arm| {
        let (px, py) = papermap::to_px(&sim.world, STYLE, x, y);
        let (x0, y0, x1, y1) = (px - w, py - h, px + w, py + h);
        for yy in y0 as i32..=y1 as i32 {
            for xx in x0 as i32..=x1 as i32 {
                if xx < 0 || yy < 0 || xx >= N as i32 || yy >= N as i32 {
                    continue;
                }
                let edge = xx == x0 as i32 || xx == x1 as i32 || yy == y0 as i32 || yy == y1 as i32;
                let c = if edge {
                    ink::INK
                } else if hollow {
                    continue;
                } else {
                    color
                };
                let k = (yy as usize * N + xx as usize) * 4;
                for i in 0..3 {
                    buf[k + i] = (c[i] * 255.0) as u8;
                }
            }
        }
        // The arm: a stroke for horse, a dot for guns.
        let k = |xx: i32, yy: i32| {
            (yy.clamp(0, N as i32 - 1) as usize * N + xx.clamp(0, N as i32 - 1) as usize) * 4
        };
        match arm {
            Arm::Cavalry => {
                for t in 0..(2.0 * w) as i32 {
                    let yy = (y1 - t as f32 * (y1 - y0) / (2.0 * w)) as i32;
                    let i = k(x0 as i32 + t, yy);
                    buf[i..i + 3].copy_from_slice(&[40, 30, 20]);
                }
            }
            Arm::Artillery => {
                let i = k(px as i32, py as i32);
                buf[i..i + 3].copy_from_slice(&[40, 30, 20]);
            }
            Arm::Infantry => {}
        }
    };
    for c in &sim.belief[PLAYER.idx()] {
        let (x, y) = c.pos.to_f32();
        mark(x, y, c8(ALLIED), 5.0, 3.0, c.routing, c.kind);
    }
    for b in sim.bns.iter().filter(|b| b.side == PLAYER && b.alive > 0) {
        let (x, y) = b.pos.to_f32();
        if sel.units.contains(&b.id) {
            mark(x, y, c8(GILT), 7.0, 5.0, false, Arm::Infantry);
        }
        mark(
            x,
            y,
            c8(FRENCH),
            5.0,
            3.0,
            b.morale == rl_sim::Morale::Routing,
            b.kind,
        );
    }
    if let Some(mut img) = images.get_mut(&chart.image) {
        img.data = Some(buf);
    }
}

fn on_click(
    mut click: On<PointerClick>,
    acts: Query<&Act>,
    maps: Query<(&ComputedNode, &UiGlobalTransform), With<MapImage>>,
    windows: Query<&Window>,
    If(s): If<Res<SimRes>>,
    mut screen: ResMut<Screen>,
    mut menu: ResMut<Menu>,
    mut hp: ResMut<HudPointer>,
    mut letters: ResMut<crate::townsfolk::LetterView>,
) {
    let e = click.entity;
    if let Ok(&act) = acts.get(e) {
        click.propagate(false);
        match act {
            Act::Close => *screen = Screen::None,
            Act::Read(task) => {
                letters.open(task);
                *screen = Screen::None;
            }
            Act::Town(t) => {
                let Some(c) = &s.sim.campaign else { return };
                let town = &c.towns[t as usize];
                *screen = Screen::None;
                hp.fly_to = Some(Vec2::from(town.pos.to_f32()));
                if town.owner == Some(PLAYER) {
                    *menu = Menu::Build(t);
                }
            }
        }
        return;
    }
    let Ok((node, gt)) = maps.get(e) else { return };
    click.propagate(false);
    let (Ok(win), Some(_)) = (windows.single(), s.sim.campaign.as_ref()) else {
        return;
    };
    let Some(cursor) = win.cursor_position() else {
        return;
    };
    let size = node.size();
    let rel = (cursor * win.scale_factor() - (gt.translation - size / 2.0)) / size;
    let (x, y) = papermap::from_px(&s.sim.world, STYLE, rel.x * N as f32, rel.y * N as f32);
    let w = s.sim.world.size_m() as f32;
    hp.fly_to = Some(Vec2::new(x.clamp(0.0, w), y.clamp(0.0, w)));
    *screen = Screen::None;
}

/// Who holds a province, in words.
fn province_holder(owner: Option<Side>) -> String {
    owner.map_or("held by nobody".to_string(), |s| format!("held by the {}", side_name(s)))
}
