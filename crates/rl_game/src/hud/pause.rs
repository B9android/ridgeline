//! The book of orders (Esc): resume, save, load a saved game, the keys,
//! back to the main menu, quit. Leaving without saving asks once more.

use super::{
    HudFonts,
    screens::{HelpOpen, Names, Screen, sync_root},
    set_text,
    theme::*,
    widgets::{PaperButton, button_with, choices},
};
use crate::{
    AppState, GameSet,
    saves::{self, SaveInfo},
    sim_bridge::{ScenarioId, SimRes},
};
use bevy::{picking::events::PointerClick, prelude::*};

pub fn plugin(app: &mut App) {
    app.init_resource::<Book>()
        .add_systems(
            OnEnter(AppState::Battle),
            |s: Res<SimRes>, mut book: ResMut<Book>| {
                // A game just loaded has nothing unsaved.
                book.saved_at = Some(s.sim.log.len());
            },
        )
        .add_systems(Update, (sync, status).chain().in_set(GameSet::Present))
        .add_observer(on_click);
}

#[derive(Component)]
struct Root;
#[derive(Component)]
struct Status;
#[derive(Component)]
struct LeaveLabel(Leave);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leave {
    Menu,
    Desktop,
}

#[derive(Component, Clone, Copy, Debug)]
enum Act {
    Resume,
    Save,
    Load(usize),
    Keys,
    Leave(Leave),
    /// art: pick an art style (index into `art_style::STYLES`).
    Style(usize),
    /// The size of the HUD papers.
    Paper(usize),
}

/// The book's state while open.
#[derive(Resource, Default)]
struct Book {
    saves: Vec<SaveInfo>,
    /// What the last action did, in words.
    status: String,
    /// A leave that waits for a second click (the game has unsaved orders).
    confirm: Option<Leave>,
    /// The orders in the log when the game was last saved here.
    saved_at: Option<usize>,
    /// Draw the book again (the save list changed).
    redraw: bool,
}

const LIST: usize = 6;

fn sync(
    mut commands: Commands,
    screen: Res<Screen>,
    roots: Query<Entity, With<Root>>,
    fonts: Res<HudFonts>,
    s: Res<SimRes>,
    mut book: ResMut<Book>,
    art: Option<Res<crate::art_style::ArtStyleChoice>>,
    paper_size: Res<super::PaperSize>,
) {
    let opening = sync_root(&mut commands, &screen, Screen::Pause, &roots);
    if *screen != Screen::Pause {
        book.confirm = None;
        return;
    }
    if !opening && !book.redraw {
        return;
    }
    if opening {
        book.status.clear();
    }
    for e in &roots {
        commands.entity(e).despawn();
    }
    book.redraw = false;
    book.saves = saves::list();
    let f = &*fonts;
    let campaign = s.sim.campaign.is_some();
    let day = s.sim.tick / (24 * rl_sim::campaign::HOUR) + 1;
    let when = if campaign {
        format!("Day {day}, {}", hm(s.sim.time_of_day_s()))
    } else {
        hm(s.sim.time_of_day_s())
    };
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
            GlobalZIndex(80),
            Root,
            Name::new("hud: book of orders"),
        ))
        .with_children(|bg| {
            bg.spawn(paper(Node {
                width: px(460),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(20)),
                row_gap: px(6),
                ..default()
            }))
            .with_children(|p| {
                p.spawn((
                    label(&f.title, "The Book of Orders", 28.0, INK),
                    Node {
                        align_self: AlignSelf::Center,
                        ..default()
                    },
                ));
                p.spawn((
                    label(
                        &f.body,
                        format!("{} · the clock is stopped", when),
                        14.0,
                        INK_SOFT,
                    ),
                    Node {
                        align_self: AlignSelf::Center,
                        ..default()
                    },
                ));
                p.spawn(rule());
                let wide = Node {
                    width: percent(100),
                    ..default()
                };
                button_with(
                    p,
                    &f.title,
                    "Resume",
                    20.0,
                    PaperButton::default(),
                    wide.clone(),
                    Act::Resume,
                );
                button_with(
                    p,
                    &f.title,
                    "Save the Game",
                    20.0,
                    PaperButton::default(),
                    wide.clone(),
                    Act::Save,
                );
                p.spawn((
                    label(&f.body, "", 14.0, INK_SOFT),
                    Status,
                    Node {
                        align_self: AlignSelf::Center,
                        min_height: px(18),
                        ..default()
                    },
                ));
                // art: optional shaders over the low-poly world.
                p.spawn(label(&f.title, "Art style", 16.0, INK));
                let chosen = art.map(|a| a.0 as usize).unwrap_or(0);
                choices(p, &f.body, &crate::art_style::STYLE_LABELS, chosen, 14.0, Act::Style);
                p.spawn(label(&f.title, "Size of the papers", 16.0, INK));
                let names: Vec<&str> = super::PaperSize::CHOICES.iter().map(|c| c.0).collect();
                super::widgets::choices(p, &f.body, &names, paper_size.0, 15.0, Act::Paper);
                p.spawn(label(&f.title, "Load a saved game", 16.0, INK));
                if book.saves.is_empty() {
                    p.spawn(label(&f.body, "No saves yet.", 14.0, INK_SOFT));
                }
                for (i, sv) in book.saves.iter().enumerate().take(LIST) {
                    p.spawn((
                        Node {
                            flex_direction: FlexDirection::Row,
                            justify_content: JustifyContent::SpaceBetween,
                            padding: UiRect::axes(px(8), px(3)),
                            border: UiRect::all(px(1)),
                            border_radius: BorderRadius::all(px(3)),
                            ..default()
                        },
                        BackgroundColor(PAPER_HI),
                        BorderColor::all(RULE.with_alpha(0.5)),
                        Outline {
                            width: px(1.5),
                            offset: px(1),
                            color: Color::NONE,
                        },
                        PaperButton::default(),
                        Act::Load(i),
                        Tip(sv.detail.clone()),
                    ))
                    .with_children(|r| {
                        r.spawn((label(&f.body, &sv.title, 14.0, INK), Pickable::IGNORE));
                        r.spawn((
                            label(&f.body, saves::when(sv.modified), 13.0, INK_SOFT),
                            Pickable::IGNORE,
                        ));
                    });
                }
                p.spawn(rule());
                button_with(
                    p,
                    &f.body,
                    "The handbook (F1)",
                    16.0,
                    PaperButton::default(),
                    wide.clone(),
                    Act::Keys,
                );
                p.spawn(Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: px(6),
                    ..default()
                })
                .with_children(|r| {
                    let half = Node {
                        flex_grow: 1.0,
                        flex_basis: px(0),
                        ..default()
                    };
                    for (leave, text) in [
                        (Leave::Menu, "Main menu"),
                        (Leave::Desktop, "Quit the game"),
                    ] {
                        r.spawn((
                            Node {
                                padding: UiRect::axes(px(10), px(4)),
                                border: UiRect::all(px(1)),
                                border_radius: BorderRadius::all(px(3)),
                                justify_content: JustifyContent::Center,
                                ..half.clone()
                            },
                            BackgroundColor(PAPER_HI),
                            BorderColor::all(RULE.with_alpha(0.7)),
                            Outline {
                                width: px(1.5),
                                offset: px(1),
                                color: Color::NONE,
                            },
                            PaperButton::default(),
                            Act::Leave(leave),
                        ))
                        .with_children(|b| {
                            b.spawn((
                                label(&f.body, text, 16.0, INK),
                                LeaveLabel(leave),
                                Pickable::IGNORE,
                            ));
                        });
                    }
                });
            });
        });
}

use super::Tip;

fn status(
    book: Res<Book>,
    mut texts: Query<&mut Text, With<Status>>,
    mut leaves: Query<(&LeaveLabel, &mut Text), Without<Status>>,
) {
    if !book.is_changed() {
        return;
    }
    for mut t in &mut texts {
        set_text(&mut t, &book.status);
        // A fresh sheet's text starts empty: make sure it is written.
        t.set_changed();
    }
    for (l, mut t) in &mut leaves {
        let s = match (l.0, book.confirm == Some(l.0)) {
            (Leave::Menu, false) => "Main menu",
            (Leave::Desktop, false) => "Quit the game",
            (_, true) => "Unsaved orders: click again",
        };
        set_text(&mut t, s);
    }
}

fn on_click(
    mut click: On<PointerClick>,
    acts: Query<&Act>,
    mut screen: ResMut<Screen>,
    mut book: ResMut<Book>,
    mut help: ResMut<HelpOpen>,
    If(s): If<Res<SimRes>>,
    id: Option<Res<ScenarioId>>,
    names: Res<Names>,
    mut exit: MessageWriter<AppExit>,
    state: Res<State<AppState>>,
    mut commands: Commands,
    mut paper: ResMut<super::PaperSize>,
    mut handbook: ResMut<super::help::Book>,
) {
    let Ok(&act) = acts.get(click.entity) else {
        return;
    };
    click.propagate(false);
    if *state.get() != AppState::Battle {
        return;
    }
    match act {
        Act::Resume => *screen = Screen::None,
        Act::Style(i) => {
            commands.insert_resource(crate::art_style::ArtStyleChoice(i as u32));
            book.redraw = true;
        }
        Act::Paper(i) => {
            *paper = super::PaperSize(i);
            paper.store();
            book.redraw = true;
        }
        Act::Keys => {
            *screen = Screen::Handbook;
            handbook.at_keys();
            let _ = &mut help;
        }
        Act::Save => {
            let Some(id) = id else { return };
            let _ = std::fs::create_dir_all(saves::dir());
            let probe = rl_sim::save::Save {
                scenario: id.name.clone(),
                args: id.args.clone(),
                world_seed: 0,
                world_size_m: 0,
                tick: s.sim.tick,
                hash: 0,
                log: vec![],
            };
            let path = saves::new_path(&probe);
            book.status = match crate::sim_bridge::save_game(&s, &id, &path.to_string_lossy()) {
                Ok(()) => {
                    let _ = saves::write_names(&path, &names.list());
                    book.saved_at = Some(s.sim.log.len());
                    book.redraw = true;
                    format!(
                        "Saved as {}",
                        path.file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    )
                }
                Err(e) => format!("Could not save: {e}"),
            };
            book.confirm = None;
        }
        Act::Load(i) => {
            if let Some(sv) = book.saves.get(i) {
                saves::relaunch(&saves::load_args(sv));
            }
        }
        Act::Leave(leave) => {
            let unsaved = !s.sim.log.is_empty() && book.saved_at != Some(s.sim.log.len());
            if unsaved && book.confirm != Some(leave) {
                book.confirm = Some(leave);
                return;
            }
            match leave {
                Leave::Menu => saves::relaunch(&["--menu".into()]),
                Leave::Desktop => {
                    exit.write(AppExit::Success);
                }
            }
        }
    }
}
