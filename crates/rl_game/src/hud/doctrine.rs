//! Two sheets laid over the field:
//! - Doctrine & Drill (Y): the whole tree, one column per branch, each card
//!   adopted, open, too dear, or waiting on another. On campaign, click an
//!   open card (or press its number) to adopt it. In a single battle the
//!   doctrines are fixed and the sheet only shows them.
//! - Works (P): a town's buildings and the regiments it can raise.

use super::{HudFonts, Tip, card::Hoverable, set_text, show, theme::*};
use crate::{
    AppState, GameSet,
    command_ui::Menu,
    input::PLAYER,
    sim_bridge::{Order, SimRes},
};
use bevy::{picking::events::PointerClick, prelude::*};
use rl_rules::{Branch, DOCTRINES, Doctrine, Effect, doctrine};
use rl_sim::{Arm, Command, campaign::Building};

pub fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Battle), setup)
        .add_systems(Update, (doctrine_sheet, works_sheet).in_set(GameSet::Present))
        .add_observer(on_click);
}

const BRANCHES: [(Branch, &str); 8] = [
    (Branch::InfantryDrill, "Drill"),
    (Branch::LightTroops, "Light Troops"),
    (Branch::Cavalry, "Cavalry"),
    (Branch::Artillery, "Artillery"),
    (Branch::Staff, "Staff"),
    (Branch::Logistics, "Supply"),
    (Branch::Engineering, "Engineers"),
    (Branch::Weapons, "Arms"),
];

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Sheet {
    Doctrine,
    Works,
}

#[derive(Component)]
struct DocCard(usize);

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum DocPart {
    Points,
    Enemy,
}

#[derive(Component)]
struct DocState(usize);

#[derive(Component)]
struct Close;

#[derive(Component, Clone, Copy)]
enum WorkCard {
    Build(usize),
    Raise(Arm),
}

#[derive(Component)]
struct WorkState(usize);

#[derive(Component)]
struct WorksTitle;

/// How many prerequisites deep a doctrine sits.
fn depth(d: &Doctrine) -> usize {
    d.requires.iter().filter_map(|r| doctrine(r)).map(|p| depth(p) + 1).max().unwrap_or(0)
}

fn words(stat: impl std::fmt::Debug) -> String {
    let raw = format!("{stat:?}");
    let mut out = String::new();
    for (i, c) in raw.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out.replace(" pct", "").replace(" s", " time").replace(" m", " range")
}

fn effects_tip(d: &Doctrine) -> String {
    let mut t = format!("{}\n{}\n", d.name, d.blurb);
    for e in d.effects {
        t += &match *e {
            Effect::Pct(s, v) => format!("\n{} {:+}%", words(s), v - 100),
            Effect::Set(s, v) => format!("\n{} set to {v}", words(s)),
            Effect::Unlock(rl_rules::Unlock::Work(w)) => format!("\nUnlocks the {}", w.name()),
            Effect::Unlock(u) => format!("\nUnlocks {}", words(u)),
        };
    }
    t
}

/// M11: what a doctrine does to the physical numbers of an untrained army,
/// one line per effect ("Form square: 45 s -> 30 s").
fn physical_lines(d: &Doctrine) -> Vec<String> {
    rl_rules::Rules::baseline().effect_lines(d).into_iter().map(|l| l.replace("->", "\u{2192}")).collect()
}

fn backdrop(commands: &mut Commands, sheet: Sheet) -> Entity {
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
            BackgroundColor(BACKDROP),
            GlobalZIndex(50),
            sheet,
            Name::new("hud: sheet"),
        ))
        .id()
}

fn close_button(p: &mut ChildSpawnerCommands, f: &HudFonts) {
    p.spawn((
        Node { padding: UiRect::axes(px(12), px(3)), border: UiRect::all(px(1)), border_radius: BorderRadius::all(px(3)), ..default() },
        BackgroundColor(PAPER_HI),
        BorderColor::all(RULE),
        Close,
        Hoverable,
        children![label(&f.body, "Close (Esc)", 14.0, INK)],
    ));
}

fn setup(mut commands: Commands, fonts: Res<HudFonts>) {
    let f = &*fonts;
    // Doctrine & Drill.
    let root = backdrop(&mut commands, Sheet::Doctrine);
    commands.entity(root).with_children(|b| {
        b.spawn(paper(Node { width: px(1280), flex_direction: FlexDirection::Column, padding: UiRect::all(px(16)), ..default() }))
            .insert(BackgroundColor(PAPER.with_alpha(0.985)))
            .with_children(|sheet| {
                sheet
                    .spawn(Node {
                        flex_direction: FlexDirection::Row,
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|h| {
                        h.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|t| {
                            t.spawn(label(&f.title, "Doctrine & Drill", 32.0, INK));
                            t.spawn((label(&f.body, "", 15.0, INK_SOFT), DocPart::Points));
                            t.spawn(label(&f.body, "Rest the pointer on a card for what it does.", 13.0, INK_SOFT));
                        });
                        close_button(h, f);
                    });
                sheet.spawn(rule());
                sheet.spawn(Node { flex_direction: FlexDirection::Row, column_gap: px(8), margin: UiRect::top(px(6)), ..default() }).with_children(
                    |cols| {
                        for (branch, name) in BRANCHES {
                            cols.spawn(Node { flex_direction: FlexDirection::Column, width: px(148), row_gap: px(6), ..default() }).with_children(
                                |col| {
                                    col.spawn(label(&f.title, name, 17.0, INK));
                                    col.spawn(rule());
                                    let mut ds: Vec<(usize, &Doctrine)> = DOCTRINES.iter().enumerate().filter(|(_, d)| d.branch == branch).collect();
                                    ds.sort_by_key(|(i, d)| (depth(d), *i));
                                    if ds.is_empty() {
                                        col.spawn(label(&f.body, "Nothing yet", 13.0, INK_FAINT));
                                    }
                                    for (ix, d) in ds {
                                        col.spawn((
                                            DocCard(ix),
                                            Hoverable,
                                            Tip(effects_tip(d)),
                                            Node {
                                                flex_direction: FlexDirection::Column,
                                                padding: UiRect::all(px(6)),
                                                margin: UiRect::left(px(10.0 * depth(d) as f32)),
                                                border: UiRect::all(px(1)),
                                                border_radius: BorderRadius::all(px(3)),
                                                ..default()
                                            },
                                            BackgroundColor(PAPER_HI),
                                            BorderColor::all(RULE),
                                        ))
                                        .with_children(|c| {
                                            c.spawn((Text::new(d.name), bold(&f.body, 15.0), TextColor(INK)));
                                            let req: Vec<&str> = d.requires.iter().filter_map(|r| doctrine(r)).map(|p| p.name).collect();
                                            let sub = if req.is_empty() {
                                                format!("{} pt", d.cost)
                                            } else {
                                                format!("{} pt · after {}", d.cost, req.join(", "))
                                            };
                                            c.spawn(label(&f.body, sub, 12.0, INK_SOFT));
                                            for line in physical_lines(d) {
                                                c.spawn(label(&f.body, line, 11.0, INK));
                                            }
                                            c.spawn((
                                                label(&f.title, "", 12.0, INK_SOFT),
                                                DocState(ix),
                                                Node { margin: UiRect::top(px(3)), ..default() },
                                            ));
                                        });
                                    }
                                },
                            );
                        }
                    },
                );
                sheet.spawn(rule());
                sheet.spawn((label(&f.body, "", 14.0, INK_SOFT), DocPart::Enemy));
            });
    });
    // Works at a town.
    let root = backdrop(&mut commands, Sheet::Works);
    commands.entity(root).with_children(|b| {
        b.spawn(paper(Node { width: px(720), flex_direction: FlexDirection::Column, padding: UiRect::all(px(16)), ..default() }))
            .insert(BackgroundColor(PAPER.with_alpha(0.985)))
            .with_children(|sheet| {
                sheet
                    .spawn(Node {
                        flex_direction: FlexDirection::Row,
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|h| {
                        h.spawn((label(&f.title, "", 28.0, INK), WorksTitle));
                        close_button(h, f);
                    });
                sheet.spawn(rule());
                let card = |row: &mut ChildSpawnerCommands, tag: WorkCard, name: &str, what: &str, k: usize| {
                    row.spawn((
                        tag,
                        Hoverable,
                        Node {
                            flex_direction: FlexDirection::Column,
                            flex_grow: 1.0,
                            flex_basis: px(0),
                            padding: UiRect::all(px(8)),
                            border: UiRect::all(px(1)),
                            border_radius: BorderRadius::all(px(3)),
                            ..default()
                        },
                        BackgroundColor(PAPER_HI),
                        BorderColor::all(RULE),
                    ))
                    .with_children(|c| {
                        c.spawn((Text::new(name), bold(&f.body, 17.0), TextColor(INK)));
                        c.spawn(label(&f.body, what, 13.0, INK));
                        c.spawn((label(&f.title, "", 12.0, INK_SOFT), WorkState(k), Node { margin: UiRect::top(px(4)), ..default() }));
                    });
                };
                sheet.spawn(label(&f.title, "Buildings", 17.0, INK));
                sheet
                    .spawn(Node { flex_direction: FlexDirection::Row, column_gap: px(8), margin: UiRect::vertical(px(4)), ..default() })
                    .with_children(|row| {
                        for (i, b) in Building::ALL.iter().enumerate() {
                            let what = match b {
                                Building::Depot => "Feeds the army out to its supply range.",
                                Building::Barracks => "Doubles the recruits and raises regiments.",
                                Building::Academy => "Doctrine points come faster.",
                            };
                            card(row, WorkCard::Build(i), b.name(), what, i);
                        }
                    });
                sheet.spawn(label(&f.title, "Raise a Regiment", 17.0, INK));
                sheet
                    .spawn(Node { flex_direction: FlexDirection::Row, column_gap: px(8), margin: UiRect::vertical(px(4)), ..default() })
                    .with_children(|row| {
                        for (k, arm, what) in [
                            (3, Arm::Infantry, "A battalion of raw foot, who will want drill."),
                            (4, Arm::Cavalry, "A regiment of light horse."),
                            (5, Arm::Artillery, "A battery of field guns."),
                        ] {
                            card(row, WorkCard::Raise(arm), arm_name(arm), what, k);
                        }
                    });
            });
    });
}

fn doctrine_sheet(
    menu: Res<Menu>,
    s: Res<SimRes>,
    mut sheets: Query<(&Sheet, &mut Node)>,
    mut cards: Query<(&DocCard, &mut BackgroundColor, &mut BorderColor)>,
    mut states: Query<(&DocState, &mut Text, &mut TextColor), Without<DocPart>>,
    mut parts: Query<(&DocPart, &mut Text), Without<DocState>>,
) {
    let open = *menu == Menu::Doctrine;
    for (sheet, mut node) in &mut sheets {
        if *sheet == Sheet::Doctrine {
            show(&mut node, open);
        }
    }
    if !open {
        return;
    }
    let sim = &s.sim;
    let army = &sim.armies[PLAYER.idx()];
    let points = sim.campaign.as_ref().map(|c| c.purse[PLAYER.idx()]);
    let avail = army.loadout.available();
    let state = |ix: usize| -> (String, Color, Color, Color) {
        let d = &DOCTRINES[ix];
        if army.loadout.picked.contains(&d.id) {
            return ("Adopted".into(), INK, GILT.with_alpha(0.32), GILT);
        }
        if !d.implemented() {
            return ("Not yet in the field".into(), INK_FAINT, PAPER_DEEP.with_alpha(0.5), RULE.with_alpha(0.3));
        }
        let Some(n) = avail.iter().position(|a| a.id == d.id) else {
            return ("Locked".into(), INK_FAINT, PAPER_DEEP.with_alpha(0.5), RULE.with_alpha(0.3));
        };
        match points {
            None => ("Open".into(), INK_SOFT, PAPER_HI, RULE),
            Some(p) if p.points >= d.cost => {
                let key = if n < 9 { format!(" (key {})", n + 1) } else { String::new() };
                (format!("Click to adopt{key}"), GOOD, PAPER_HI, INK)
            }
            Some(_) => (format!("Needs {} points", d.cost), WARN, PAPER_HI, RULE),
        }
    };
    for (card, mut bg, mut border) in &mut cards {
        let (_, _, b, r) = state(card.0);
        if bg.0 != b {
            bg.0 = b;
        }
        if *border != BorderColor::all(r) {
            *border = BorderColor::all(r);
        }
    }
    for (st, mut text, mut color) in &mut states {
        let (t, c, ..) = state(st.0);
        set_text(&mut text, &t);
        color.0 = c;
    }
    for (part, mut text) in &mut parts {
        let v = match part {
            DocPart::Points => match points {
                Some(p) => format!(
                    "{} doctrine points to spend, {}/10 toward the next. Points come daily, faster with towns and an academy.",
                    p.points, p.merit
                ),
                None => "In a single battle each army's doctrines are fixed. Choose them on campaign.".into(),
            },
            DocPart::Enemy => {
                let theirs: Vec<&str> = sim.armies[PLAYER.foe().idx()].loadout.picked.iter().filter_map(|id| doctrine(id)).map(|d| d.name).collect();
                format!(
                    "The enemy is known to practise: {}",
                    if theirs.is_empty() { "nothing out of the ordinary".into() } else { theirs.join(", ") }
                )
            }
        };
        set_text(&mut text, &v);
    }
}

fn works_sheet(
    menu: Res<Menu>,
    s: Res<SimRes>,
    mut sheets: Query<(&Sheet, &mut Node)>,
    mut cards: Query<(&WorkCard, &mut BorderColor)>,
    mut states: Query<(&WorkState, &mut Text, &mut TextColor), Without<WorksTitle>>,
    mut title: Query<&mut Text, With<WorksTitle>>,
) {
    let town = match *menu {
        Menu::Build(t) => Some(t),
        _ => None,
    };
    for (sheet, mut node) in &mut sheets {
        if *sheet == Sheet::Works {
            show(&mut node, town.is_some());
        }
    }
    let (Some(t), Some(c)) = (town, s.sim.campaign.as_ref()) else {
        return;
    };
    let Some(town) = c.towns.get(t as usize) else {
        return;
    };
    let purse = c.purse[PLAYER.idx()];
    for mut text in &mut title {
        set_text(&mut text, &format!("Works at {}  ·  treasury {}, recruits {}", town.name, purse.money, purse.recruits));
    }
    let can_raise = town.has(Building::Barracks) || town.rank == 0;
    let state = |k: usize| -> (String, Color) {
        if k < 3 {
            let b = Building::ALL[k];
            if town.has(b) {
                ("Built".into(), GOOD)
            } else if town.works.is_some_and(|(w, ..)| w == b) {
                let left = town.works.map_or(0, |w| w.2);
                (format!("Building, {left} h left"), INK_SOFT)
            } else if purse.money >= b.cost() {
                (format!("{} money, {} h · click or key {}", b.cost(), b.hours(), k + 1), INK)
            } else {
                (format!("{} money, {} h · cannot afford", b.cost(), b.hours()), WARN)
            }
        } else {
            let arm = [Arm::Infantry, Arm::Cavalry, Arm::Artillery][k - 3];
            let (r, m, ..) = rl_sim::campaign::raise_cost(arm);
            if !can_raise {
                ("Needs a barracks here".into(), INK_FAINT)
            } else if purse.recruits >= r && purse.money >= m {
                (format!("{r} recruits, {m} money · click"), INK)
            } else {
                (format!("{r} recruits, {m} money · cannot afford"), WARN)
            }
        }
    };
    for (card, mut border) in &mut cards {
        let k = match card {
            WorkCard::Build(i) => *i,
            WorkCard::Raise(a) => 3 + *a as usize,
        };
        let c = if state(k).1 == INK { INK } else { RULE.with_alpha(0.5) };
        if *border != BorderColor::all(c) {
            *border = BorderColor::all(c);
        }
    }
    for (st, mut text, mut color) in &mut states {
        let (t, c) = state(st.0);
        set_text(&mut text, &t);
        color.0 = c;
    }
}

fn on_click(
    mut click: On<PointerClick>,
    docs: Query<&DocCard>,
    works: Query<&WorkCard>,
    close: Query<(), With<Close>>,
    // ui: observers hear clicks in the main menu too, where there is no sim yet.
    If(s): If<Res<SimRes>>,
    mut menu: ResMut<Menu>,
    mut orders: MessageWriter<Order>,
) {
    let e = click.entity;
    if close.contains(e) {
        click.propagate(false);
        *menu = Menu::None;
    } else if let Ok(card) = docs.get(e) {
        click.propagate(false);
        if s.sim.campaign.is_some() {
            orders.write(Order::Sim(Command::Adopt { side: PLAYER, doctrine: card.0 as u8 }));
        }
    } else if let Ok(card) = works.get(e) {
        click.propagate(false);
        let Menu::Build(town) = *menu else { return };
        let cmd = match *card {
            WorkCard::Build(i) => Command::Build { side: PLAYER, town, building: Building::ALL[i] },
            WorkCard::Raise(kind) => Command::Raise { side: PLAYER, town, kind },
        };
        orders.write(Order::Sim(cmd));
    }
}
