//! The army (N): every regiment of ours with its strength, quality, morale,
//! supply and whereabouts. Click a name to rename the regiment (Enter keeps
//! it, Esc drops it, an empty name restores the one it was raised with);
//! click elsewhere on a row to select it and look there. On campaign the
//! sheet also raises new regiments, at a town of ours that can raise them,
//! and opens the doctrine sheet to spend points.

use super::{
    HudFonts, HudPointer, Tip,
    screens::{Names, Screen, Typing, sync_root},
    theme::*,
    widgets::{PaperButton, button_with, choices},
};
use crate::{
    AppState, GameSet,
    command_ui::{Menu, Selection},
    input::PLAYER,
    sim_bridge::{Order, SimRes},
};
use bevy::{
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    },
    picking::{PickingSystems, events::PointerClick},
    prelude::*,
};
use rl_sim::{
    Arm, Command, Sim,
    campaign::{Building, raise_cost},
};

pub fn plugin(app: &mut App) {
    app.init_resource::<Sheet>()
        .add_systems(
            PreUpdate,
            typing
                .after(PickingSystems::Last)
                .before(super::screens::keys)
                .run_if(in_state(AppState::Battle)),
        )
        .add_systems(Update, sync.in_set(GameSet::Present))
        .add_observer(on_click);
}

/// The sheet's own state.
#[derive(Resource, Default)]
struct Sheet {
    page: usize,
    /// The town chosen to raise at (index into the campaign's towns).
    town: Option<u32>,
    /// The name being typed.
    edit: String,
    /// The old name is still whole: the first key replaces it, as when a
    /// field's text is selected.
    fresh: bool,
    /// What the sheet was last built from; rebuilt when it changes.
    built: u64,
}

#[derive(Component)]
struct Root;

#[derive(Component, Clone, Copy, Debug)]
enum Act {
    Close,
    Rename(u32),
    Look(u32),
    Page(i32),
    Town(u32),
    Raise(Arm),
    Doctrine,
    /// M10: dress the regiment in the next coat of the palette.
    Coat(u32),
    /// M10 (M9 orders): march at the forced pace, or not.
    Forced(u32),
    /// M10 (M9 orders): issue four days' bread.
    Bread(u32),
    /// M10 (M9 orders): send a train's camp followers away.
    Followers(u32),
}

const ROWS: usize = 14;

/// Towns of ours that can raise regiments.
fn raising_towns(sim: &Sim) -> Vec<u32> {
    let Some(c) = &sim.campaign else {
        return vec![];
    };
    c.towns
        .iter()
        .enumerate()
        .filter(|(_, t)| t.owner == Some(PLAYER) && (t.has(Building::Barracks) || t.rank == 0))
        .map(|(i, _)| i as u32)
        .collect()
}

/// Where a unit is, in words: "at Arnau" or "3.2 km from Arnau".
pub fn whereabouts(sim: &Sim, pos: rl_core::V2) -> String {
    let p = Vec2::from(pos.to_f32());
    let near = sim
        .world
        .settlements
        .iter()
        .map(|t| (t, Vec2::from(t.pos.to_f32()).distance(p)))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    match near {
        Some((t, d)) if d < 700.0 => format!("at {}", t.name),
        Some((t, d)) => format!("{:.1} km from {}", d / 1000.0, t.name),
        None => String::new(),
    }
}

/// A cheap fingerprint of everything the sheet shows.
fn signature(sim: &Sim, names: &Names, sheet: &Sheet, typing: &Typing) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    sim.bns.len().hash(&mut h);
    for b in sim.bns.iter().filter(|b| b.side == PLAYER) {
        (b.alive, b.morale as u8, b.supplied).hash(&mut h);
        if let Some(u) = sim.custom.uniform(b.id) {
            (u.coat.0, u.coat.1, u.coat.2).hash(&mut h);
        }
        let l = &sim.logistics;
        let i = b.id as usize;
        if l.enabled && i < l.bread.len() {
            (l.forced[i], l.bread[i].to_bits(), l.shoes[i].to_bits() >> 28).hash(&mut h);
        }
    }
    for t in &sim.logistics.trains {
        (t.followers, t.taken).hash(&mut h);
    }
    if let Some(c) = &sim.campaign {
        let p = c.purse[PLAYER.idx()];
        (p.money, p.recruits, p.points).hash(&mut h);
    }
    names.0.hash(&mut h);
    (sheet.page, sheet.town, &sheet.edit, typing.0).hash(&mut h);
    h.finish()
}

fn sync(
    mut commands: Commands,
    screen: Res<Screen>,
    roots: Query<Entity, With<Root>>,
    fonts: Res<HudFonts>,
    s: Res<SimRes>,
    names: Res<Names>,
    typing: Res<Typing>,
    mut sheet: ResMut<Sheet>,
) {
    let fresh = sync_root(&mut commands, &screen, Screen::Army, &roots);
    if *screen != Screen::Army {
        return;
    }
    let sig = signature(&s.sim, &names, &sheet, &typing);
    if !fresh && sig == sheet.built {
        return;
    }
    for e in &roots {
        commands.entity(e).despawn();
    }
    sheet.built = sig;
    let towns = raising_towns(&s.sim);
    if sheet.town.is_none_or(|t| !towns.contains(&t)) {
        sheet.town = towns.first().copied();
    }
    build(
        &mut commands,
        &fonts,
        &s.sim,
        &names,
        &sheet,
        &typing,
        &towns,
    );
}

fn build(
    commands: &mut Commands,
    f: &HudFonts,
    sim: &Sim,
    names: &Names,
    sheet: &Sheet,
    typing: &Typing,
    towns: &[u32],
) {
    let mut ours: Vec<&rl_sim::Battalion> = sim.bns.iter().filter(|b| b.side == PLAYER).collect();
    // Standing regiments first, by arm, then the destroyed.
    ours.sort_by_key(|b| (b.alive == 0, b.kind as u8, b.id));
    let pages = ours.len().div_ceil(ROWS).max(1);
    let page = sheet.page.min(pages - 1);
    let men: u32 = ours.iter().map(|b| b.alive).sum();
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(BACKDROP),
            GlobalZIndex(70),
            Root,
            Name::new("hud: army sheet"),
        ))
        .with_children(|bg| {
            bg.spawn(paper(Node { width: px(1180), flex_direction: FlexDirection::Column, padding: UiRect::all(px(18)), ..default() })).with_children(|p| {
                p.spawn(Node { flex_direction: FlexDirection::Row, justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, ..default() })
                    .with_children(|h| {
                        h.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|t| {
                            t.spawn(label(&f.title, sim.armies[PLAYER.idx()].name.clone(), 28.0, INK));
                            t.spawn(label(
                                &f.body,
                                format!("{} regiments standing, {} men. Click a name to rename it; click a row to look there.", ours.iter().filter(|b| b.alive > 0).count(), thousands(men)),
                                14.0,
                                INK_SOFT,
                            ));
                        });
                        button_with(h, &f.body, "Close (N or Esc)", 15.0, PaperButton::default(), Node::default(), Act::Close);
                    });
                p.spawn(rule());
                // The muster roll.
                p.spawn(Node {
                    display: Display::Grid,
                    grid_template_columns: vec![
                        GridTrack::px(30.0),
                        GridTrack::flex(1.0),
                        GridTrack::px(110.0),
                        GridTrack::px(80.0),
                        GridTrack::px(100.0),
                        GridTrack::px(90.0),
                        GridTrack::px(170.0),
                        GridTrack::px(34.0),
                        GridTrack::px(150.0),
                    ],
                    column_gap: px(10),
                    row_gap: px(1),
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|g| {
                    for head in ["", "Regiment", "Men", "Quality", "Morale", "Supply", "Where", "Coat", "March"] {
                        g.spawn(label(&f.title, head, 14.0, INK_SOFT));
                    }
                    for b in ours.iter().skip(page * ROWS).take(ROWS) {
                        let gone = b.alive == 0;
                        let ink = if gone { INK_FAINT } else { INK };
                        let look = (Act::Look(b.id), Pickable::default());
                        g.spawn((Node { width: px(26), height: px(19), ..default() }, look)).with_children(|c| {
                            arm_mark(c, b.kind, if gone { INK_FAINT } else { FRENCH });
                        });
                        // The name, or the field being typed.
                        let editing = typing.0 == Some(b.id);
                        let shown = if editing && sheet.fresh {
                            format!("[{}]", sheet.edit)
                        } else if editing {
                            format!("{}|", sheet.edit)
                        } else { names.of(b).to_string() };
                        g.spawn((
                            Node {
                                padding: UiRect::axes(px(5), px(1)),
                                border: UiRect::all(px(1)),
                                border_radius: BorderRadius::all(px(2)),
                                ..default()
                            },
                            BackgroundColor(if editing { PAPER_HI } else { Color::NONE }),
                            BorderColor::all(if editing { GILT } else { Color::NONE }),
                            Outline { width: px(1.0), offset: px(0), color: Color::NONE },
                            PaperButton::default(),
                            Act::Rename(b.id),
                            Tip(if names.0.contains_key(&b.id) { format!("Raised as {}. Click to rename.", b.name) } else { "Click to rename".into() }),
                        ))
                        .with_children(|n| {
                            n.spawn((label(&f.body, shown, 16.0, ink), Pickable::IGNORE));
                        });
                        let cells = [
                            (format!("{} / {}", thousands(b.alive), thousands(b.men)), ink),
                            (format!("{:.2}", b.quality.to_num::<f32>()), ink),
                            (if gone { "gone".into() } else { b.morale.name().to_string() }, if gone { INK_FAINT } else { morale_color(b.morale) }),
                            (
                                if gone {
                                    String::new()
                                } else if b.supplied {
                                    "supplied".into()
                                } else {
                                    "hungry".into()
                                },
                                if b.supplied { ink } else { BAD },
                            ),
                            (if gone { String::new() } else { whereabouts(sim, b.pos) }, INK_SOFT),
                        ];
                        for (text, c) in cells {
                            g.spawn((label(&f.body, text, 14.0, c), Act::Look(b.id)));
                        }
                        // The coat: click for the next colour of the palette.
                        let coat = sim.custom.uniform(b.id).map(|u| u.coat);
                        let swatch = coat.map_or(Color::NONE, |c| Color::srgb_u8(c.0, c.1, c.2));
                        let can_dress = sim.custom.dressed && !gone;
                        g.spawn((
                            Node { width: px(26), height: px(17), border: UiRect::all(px(1)), ..default() },
                            BackgroundColor(swatch),
                            BorderColor::all(INK_SOFT),
                            PaperButton { on: false, disabled: !can_dress },
                            Act::Coat(b.id),
                            crate::handbook::Lore("coats"),
                            Tip(match coat {
                                Some(c) => format!("{} coat. Click for another colour: it changes how far off the regiment is seen and how fast it rallies.", rl_sim::custom::colour_name(c)),
                                None => "Undressed".into(),
                            }),
                        ));
                        // March orders: forced pace and bread (campaign only).
                        let l = &sim.logistics;
                        let i = b.id as usize;
                        if l.enabled && i < l.bread.len() && !gone {
                            g.spawn(Node { flex_direction: FlexDirection::Row, column_gap: px(4), ..default() }).with_children(|r| {
                                button_with(
                                    r,
                                    &f.body,
                                    if l.forced[i] { "Forced" } else { "Easy" },
                                    12.0,
                                    PaperButton { on: l.forced[i], disabled: false },
                                    Node::default(),
                                    (Act::Forced(b.id), crate::handbook::Lore("forced_march"), Tip("Forced march: half as fast again, but 2% an hour fall out on the road and the rest arrive tired".into())),
                                );
                                let days = l.bread[i].to_num::<f32>();
                                let shoes = (l.shoes[i].to_num::<f32>() * 100.0) as i32;
                                button_with(
                                    r,
                                    &f.body,
                                    &format!("{days:.1}d"),
                                    12.0,
                                    PaperButton { on: days > 1.5, disabled: false },
                                    Node::default(),
                                    (Act::Bread(b.id), crate::handbook::Lore("bread_shoes"), Tip(format!("Bread in the packs: {days:.1} days. Click to issue four days' (needs a depot, a town or the train near). Shoes {shoes}%."))),
                                );
                            });
                        } else {
                            g.spawn(label(&f.body, "", 12.0, INK_SOFT));
                        }
                    }
                });
                if pages > 1 {
                    p.spawn(Node { flex_direction: FlexDirection::Row, column_gap: px(6), justify_content: JustifyContent::Center, margin: UiRect::top(px(6)), ..default() })
                        .with_children(|r| {
                            button_with(r, &f.body, "‹ earlier", 14.0, PaperButton { on: false, disabled: page == 0 }, Node::default(), Act::Page(-1));
                            r.spawn(label(&f.body, format!("page {} of {pages}", page + 1), 14.0, INK_SOFT));
                            button_with(r, &f.body, "later ›", 14.0, PaperButton { on: false, disabled: page + 1 >= pages }, Node::default(), Act::Page(1));
                        });
                }
                if let Some(c) = &sim.campaign {
                    let purse = c.purse[PLAYER.idx()];
                    p.spawn(rule());
                    p.spawn(Node { flex_direction: FlexDirection::Row, justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, ..default() })
                        .with_children(|r| {
                            r.spawn(label(&f.title, "Raise a regiment", 18.0, INK));
                            r.spawn(label(
                                &f.body,
                                format!("Treasury {} · Recruits {} · Doctrine {} pts", purse.money, purse.recruits, purse.points),
                                15.0,
                                INK,
                            ));
                            button_with(r, &f.body, "Doctrine & drill (Y)", 15.0, PaperButton::default(), Node::default(), Act::Doctrine);
                        });
                    // M10: the baggage trains and their camp followers.
                    let trains: Vec<(usize, &rl_sim::logistics::Train)> =
                        sim.logistics.trains.iter().enumerate().filter(|(_, t)| t.side == PLAYER).collect();
                    if !trains.is_empty() {
                        p.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: px(8), margin: UiRect::vertical(px(4)), ..default() })
                            .with_children(|r| {
                                for (k, t) in trains {
                                    let what = if t.taken {
                                        "Train taken by the enemy".to_string()
                                    } else {
                                        format!("Train {}: bread {}, shoes {}", k + 1, thousands(t.bread), thousands(t.shoes))
                                    };
                                    r.spawn(label(&f.body, what, 14.0, if t.taken { BAD } else { INK }));
                                    if t.followers && !t.taken {
                                        button_with(
                                            r,
                                            &f.body,
                                            "Send the followers away",
                                            13.0,
                                            PaperButton::default(),
                                            Node::default(),
                                            (Act::Followers(k as u32), crate::handbook::Lore("train"), Tip("Camp followers slow the train, but the men fed from it recover faster in camp".into())),
                                        );
                                    }
                                }
                            });
                    }
                    if towns.is_empty() {
                        p.spawn(label(&f.body, "No town of ours can raise regiments: hold the capital or build barracks.", 14.0, INK_SOFT));
                    } else {
                        p.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: px(8), margin: UiRect::vertical(px(4)), ..default() })
                            .with_children(|r| {
                                r.spawn(label(&f.body, "At", 15.0, INK_SOFT));
                                let labels: Vec<String> = towns.iter().map(|&t| c.towns[t as usize].name.clone()).collect();
                                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                                let chosen = sheet.town.and_then(|t| towns.iter().position(|&x| x == t)).unwrap_or(0);
                                let ids = towns.to_vec();
                                choices(r, &f.body, &refs, chosen, 14.0, move |i| Act::Town(ids[i]));
                            });
                        p.spawn(Node { flex_direction: FlexDirection::Row, column_gap: px(8), ..default() }).with_children(|r| {
                            for (arm, what) in [(Arm::Infantry, "a battalion of foot"), (Arm::Cavalry, "a regiment of horse"), (Arm::Artillery, "a battery")] {
                                let (rec, money, companies, per) = raise_cost(arm);
                                let can = purse.recruits >= rec && purse.money >= money;
                                let men = companies * per;
                                let detail = if arm == Arm::Artillery { format!("{companies} guns, {men} gunners") } else { format!("{men} men") };
                                button_with(
                                    r,
                                    &f.body,
                                    &format!("Raise {what}: {detail} · {rec} recruits, {money} in coin"),
                                    14.0,
                                    PaperButton { on: false, disabled: !can },
                                    Node { flex_grow: 1.0, flex_basis: px(0), ..default() },
                                    (Act::Raise(arm), crate::handbook::Lore("raising"), Tip(if can { "Raised men are raw: drill them in camp".into() } else { "Not enough recruits or coin".into() })),
                                );
                            }
                        });
                    }
                }
            });
        });
}

/// The arm's map symbol, small.
fn arm_mark(p: &mut ChildSpawnerCommands, arm: Arm, color: Color) {
    p.spawn((
        Node {
            width: percent(100),
            height: percent(100),
            border: UiRect::all(px(1.5)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            overflow: Overflow::clip(),
            ..default()
        },
        BorderColor::all(color),
        BackgroundColor(color.with_alpha(0.15)),
        Pickable::IGNORE,
    ))
    .with_children(|b| match arm {
        Arm::Infantry => {
            for a in [0.62f32, -0.62] {
                b.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        width: px(32),
                        height: px(1.5),
                        ..default()
                    },
                    UiTransform::from_rotation(Rot2::radians(a)),
                    BackgroundColor(color),
                    Pickable::IGNORE,
                ));
            }
        }
        Arm::Cavalry => {
            b.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    width: px(32),
                    height: px(1.5),
                    ..default()
                },
                UiTransform::from_rotation(Rot2::radians(0.62)),
                BackgroundColor(color),
                Pickable::IGNORE,
            ));
        }
        Arm::Artillery => {
            b.spawn((
                Node {
                    width: px(6),
                    height: px(6),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(color),
                Pickable::IGNORE,
            ));
        }
    });
}

fn on_click(
    mut click: On<PointerClick>,
    acts: Query<(&Act, Option<&PaperButton>)>,
    mut sheet: ResMut<Sheet>,
    mut screen: ResMut<Screen>,
    mut typing: ResMut<Typing>,
    mut names: ResMut<Names>,
    mut menu: ResMut<Menu>,
    mut sel: ResMut<Selection>,
    mut hp: ResMut<HudPointer>,
    If(s): If<Res<SimRes>>,
    mut orders: MessageWriter<Order>,
) {
    let Ok((&act, state)) = acts.get(click.entity) else {
        return;
    };
    click.propagate(false);
    if state.is_some_and(|b| b.disabled) {
        return;
    }
    // A click anywhere else ends the typing and keeps what was typed.
    if let Some(id) = typing.0
        && !matches!(act, Act::Rename(x) if x == id)
    {
        commit(&mut names, &s.sim, id, &sheet.edit);
        typing.0 = None;
    }
    match act {
        Act::Close => *screen = Screen::None,
        Act::Rename(id) => {
            if typing.0 != Some(id) {
                typing.0 = Some(id);
                sheet.edit = s
                    .sim
                    .bns
                    .get(id as usize)
                    .map(|b| names.of(b).to_string())
                    .unwrap_or_default();
                sheet.fresh = true;
            }
        }
        Act::Look(id) => {
            sel.units = vec![id];
            hp.fly_to = super::unit_pos(&s, id);
            *screen = Screen::None;
        }
        Act::Page(d) => sheet.page = (sheet.page as i64 + d as i64).max(0) as usize,
        Act::Town(t) => sheet.town = Some(t),
        Act::Raise(kind) => {
            if let Some(town) = sheet.town {
                orders.write(Order::Sim(Command::Raise {
                    side: PLAYER,
                    town,
                    kind,
                }));
            }
        }
        Act::Doctrine => {
            *screen = Screen::None;
            *menu = Menu::Doctrine;
        }
        Act::Coat(bn) => {
            if let Some(u) = s.sim.custom.uniform(bn) {
                let at = rl_sim::custom::PALETTE.iter().position(|(_, c)| *c == u.coat).map_or(0, |k| k + 1);
                let coat = rl_sim::custom::PALETTE[at % rl_sim::custom::PALETTE.len()].1;
                orders.write(Order::Sim(Command::Dress { bn, coat, facings: u.facings, headgear: u.headgear }));
            }
        }
        Act::Forced(bn) => {
            let on = s.sim.logistics.forced.get(bn as usize).is_some_and(|&f| !f);
            orders.write(Order::Sim(Command::ForcedMarch { bn, on }));
        }
        Act::Bread(bn) => {
            orders.write(Order::Sim(Command::IssueBread { bn }));
        }
        Act::Followers(train) => {
            orders.write(Order::Sim(Command::CutFollowers { side: PLAYER, train }));
        }
    }
}

fn commit(names: &mut Names, sim: &Sim, id: u32, text: &str) {
    let t = text.trim();
    let raised = sim
        .bns
        .get(id as usize)
        .map(|b| b.name.as_str())
        .unwrap_or("");
    if t.is_empty() || t == raised {
        names.0.remove(&id);
    } else {
        names.0.insert(id, t.to_string());
    }
}

/// While a name is being typed, keystrokes go to it and the game hears none.
fn typing(
    mut typing: ResMut<Typing>,
    mut sheet: ResMut<Sheet>,
    mut names: ResMut<Names>,
    s: Res<SimRes>,
    mut events: MessageReader<KeyboardInput>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
) {
    let Some(id) = typing.0 else {
        events.clear();
        return;
    };
    for e in events.read() {
        if e.state != ButtonState::Pressed {
            continue;
        }
        match &e.logical_key {
            Key::Enter => {
                commit(&mut names, &s.sim, id, &sheet.edit);
                typing.0 = None;
            }
            Key::Escape => typing.0 = None,
            Key::Backspace => {
                if sheet.fresh {
                    sheet.edit.clear();
                }
                sheet.edit.pop();
                sheet.fresh = false;
            }
            _ => {
                if let Some(t) = &e.text
                    && sheet.edit.chars().count() < 40
                {
                    if sheet.fresh && t.chars().any(|c| !c.is_control()) {
                        sheet.edit.clear();
                        sheet.fresh = false;
                    }
                    sheet.edit.extend(t.chars().filter(|c| !c.is_control()));
                }
            }
        }
    }
    keys.reset_all();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renaming_keeps_the_raised_name_underneath() {
        let world = std::sync::Arc::new(rl_world::World::generate(rl_world::WorldParams {
            seed: 1809,
            size_m: 6_144,
            spacing_m: 16,
        }));
        let sim = rl_sim::scenario::battle(world, false);
        let b = sim.bns.iter().find(|b| b.side == PLAYER).unwrap();
        let mut names = Names::default();
        commit(&mut names, &sim, b.id, "  The Old Guard ");
        assert_eq!(names.of(b), "The Old Guard");
        commit(&mut names, &sim, b.id, "");
        assert_eq!(
            names.of(b),
            b.name,
            "an empty name restores the one it was raised with"
        );
        assert!(names.0.is_empty());
    }
}
