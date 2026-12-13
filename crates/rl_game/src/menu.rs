//! The main menu, shown when the game starts with no arguments: continue
//! the last game, begin a campaign or a single battle, load a save, quit.
//!
//! The campaign page is where an army is first raised: the island (seed and
//! size), the temper of your generals and the enemy marshal's school of
//! war (you choose your own doctrines in the field), the size of each
//! corps and the weather, with the island surveyed on the right as you
//! choose. Starting writes the same [`Launch`] the command line would and
//! enters `Loading`, so the menu and the command line build identical games.

use crate::{
    AppState, Launch,
    hud::{
        HudFonts,
        papermap::{self, Style},
        theme::*,
        widgets::{PaperButton, button, button_with, choices, heading},
    },
    saves,
};
use bevy::{
    asset::RenderAssetUsages,
    picking::events::PointerClick,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use rl_sim::campaign::Path;
use rl_world::{GenSettings, PRESETS, SLIDERS, World, WorldParams};

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Model>()
            .add_systems(
                OnEnter(AppState::Menu),
                (
                    crate::hud::theme::load_fonts.run_if(not(resource_exists::<HudFonts>)),
                    setup,
                )
                    .chain(),
            )
            .add_systems(Update, (rebuild, survey).run_if(in_state(AppState::Menu)))
            .add_observer(on_click);
    }
}

/// Island sizes offered: (label, metres).
pub const SIZES: [(&str, i64); 3] = [
    ("Small, 8 km", 8_192),
    ("Standard, 12 km", 12_288),
    ("Large, 16 km", 16_384),
];
/// Skies offered: (label, `--weather` value; None = the scenario's own).
const SKIES: [(&str, Option<&str>); 6] = [
    ("As the season brings", None),
    ("Fair", Some("clear")),
    ("Overcast", Some("overcast")),
    ("Rain", Some("rain")),
    ("Snow", Some("snow")),
    ("Fog", Some("fog")),
];
const BATTLES: [(&str, &str); 3] = [
    (
        "Battle on the ridge",
        "Two small armies face each other across the island's battle site. Yours is the French: four battalions, a regiment of horse and a battery.",
    ),
    (
        "Meeting on the road",
        "Two corps leave towns at either end of the longest road and meet somewhere between. Hours of marching first: try x512 time.",
    ),
    (
        "The training ground",
        "One drill at a time: a single battalion on the parade ground, at the firing range, round a pond, over a bridge. Each tests one part of the game on its own.",
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Page {
    #[default]
    Title,
    Campaign,
    /// history: shape the island: presets and the generation sliders.
    Island,
    Battle,
    Load,
}

/// What the menu shows and what the player has chosen so far.
#[derive(Resource)]
struct Model {
    page: Page,
    seed: u64,
    size: usize,
    path: usize,
    /// The enemy marshal's path; 3 = chosen at random.
    enemy: usize,
    divisions: u32,
    corps: u32,
    sky: usize,
    battle: usize,
    /// The drill picked on the training ground (`training::Drill::ALL`).
    drill: usize,
    auto: bool,
    /// history: how the island is generated.
    settings: GenSettings,
    saves: Vec<saves::SaveInfo>,
    /// The save list's first row shown.
    scroll: usize,
}

impl Default for Model {
    fn default() -> Model {
        Model {
            page: Page::Title,
            seed: random_seed(),
            size: 1,
            path: 1,
            enemy: 3,
            divisions: 2,
            corps: 1,
            sky: 0,
            battle: 0,
            drill: 2,
            auto: false,
            settings: GenSettings::default(),
            saves: vec![],
            scroll: 0,
        }
    }
}

fn random_seed() -> u64 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1809);
    (t as u64 ^ (t >> 64) as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) % 100_000
}

#[derive(Component, Clone, Copy, Debug)]
enum Act {
    Page(Page),
    Continue,
    Quit,
    Settings,
    SeedStep(i64),
    SeedRandom,
    Size(usize),
    Path(usize),
    Enemy(usize),
    Divisions(u32),
    Corps(u32),
    Sky(usize),
    Battle(usize),
    Drill(usize),
    Auto(bool),
    Begin,
    Load(usize),
    Scroll(i32),
    /// Open the handbook.
    Handbook,
    Preset(usize),
    /// Move slider `0` by `1` stops.
    Slide(usize, i32),
}

#[derive(Component)]
struct PageRoot;
#[derive(Component)]
struct SurveyImage;
#[derive(Component)]
struct SurveyNote;

/// The island being surveyed for the preview.
#[derive(Resource)]
struct Survey {
    image: Handle<Image>,
    shown: Option<(u64, i64, GenSettings)>,
    task: Option<((u64, i64, GenSettings), Task<(Vec<u8>, String)>)>,
    /// The surveyed island's history, in a few lines.
    story: String,
}

const PREVIEW: usize = 640;

fn setup(
    mut commands: Commands,
    fonts: Res<HudFonts>,
    mut model: ResMut<Model>,
    mut images: ResMut<Assets<Image>>,
) {
    model.saves = saves::list();
    // `--menu-page island` opens straight on the island page (for screenshots).
    let args: Vec<String> = std::env::args().collect();
    let start = args.iter().position(|a| a == "--menu-page").and_then(|i| args.get(i + 1));
    model.page = match start.map(String::as_str) {
        Some("island") => Page::Island,
        Some("campaign") => Page::Campaign,
        _ => Page::Title,
    };
    let mut img = Image::new_fill(
        Extent3d {
            width: PREVIEW as u32,
            height: PREVIEW as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[236, 224, 193, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    img.data = Some(
        vec![0; PREVIEW * PREVIEW * 4]
            .chunks(4)
            .flat_map(|_| [236u8, 224, 193, 255])
            .collect(),
    );
    let image = images.add(img);
    commands.insert_resource(Survey {
        image: image.clone(),
        shown: None,
        task: None,
        story: String::new(),
    });
    commands.spawn((Camera2d, DespawnOnExit(AppState::Menu)));
    let f = &*fonts;
    commands
        .spawn((
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                column_gap: px(28),
                ..default()
            },
            BackgroundColor(Color::srgb(0.13, 0.10, 0.07)),
            DespawnOnExit(AppState::Menu),
            Name::new("menu"),
        ))
        .with_children(|root| {
            root.spawn((
                paper(Node {
                    width: px(520),
                    min_height: px(640),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(px(22)),
                    ..default()
                }),
                PageRoot,
            ));
            root.spawn(Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|r| {
                r.spawn((
                    ImageNode::new(image),
                    Node {
                        width: px(PREVIEW as f32),
                        height: px(PREVIEW as f32),
                        border: UiRect::all(px(2)),
                        ..default()
                    },
                    BorderColor::all(RULE),
                    BoxShadow::new(
                        Color::srgba(0.0, 0.0, 0.0, 0.6),
                        px(0),
                        px(4),
                        px(0),
                        px(16),
                    ),
                    SurveyImage,
                ));
                r.spawn((
                    label(&f.body, "", 15.0, Color::srgb(0.85, 0.80, 0.68)),
                    SurveyNote,
                    Node {
                        margin: UiRect::top(px(6)),
                        ..default()
                    },
                ));
            });
        });
}

/// Draw the page for the model whenever it changes.
fn rebuild(
    mut commands: Commands,
    model: Res<Model>,
    fonts: Res<HudFonts>,
    root: Query<Entity, With<PageRoot>>,
) {
    if !model.is_changed() {
        return;
    }
    let Ok(root) = root.single() else { return };
    commands.entity(root).despawn_related::<Children>();
    let f = &*fonts;
    commands.entity(root).with_children(|p| match model.page {
        Page::Title => title(p, f, &model),
        Page::Campaign => campaign(p, f, &model),
        Page::Island => island(p, f, &model),
        Page::Battle => battle(p, f, &model),
        Page::Load => load(p, f, &model),
    });
}

fn title(p: &mut ChildSpawnerCommands, f: &HudFonts, m: &Model) {
    p.spawn((
        label(&f.title, "Ridgeline", 64.0, INK),
        Node {
            align_self: AlignSelf::Center,
            ..default()
        },
    ));
    p.spawn((
        Text::new("A campaign on a living island, 1809"),
        TextFont {
            style: bevy::text::FontStyle::Italic,
            ..font(&f.body, 19.0)
        },
        TextColor(INK_SOFT),
        Node {
            align_self: AlignSelf::Center,
            margin: UiRect::bottom(px(18)),
            ..default()
        },
    ));
    p.spawn(rule());
    let col = Node {
        width: percent(100),
        margin: UiRect::top(px(10)),
        ..default()
    };
    if let Some(last) = m.saves.iter().find(|s| s.refusal.is_none()) {
        p.spawn(Node {
            flex_direction: FlexDirection::Column,
            ..default()
        })
        .with_children(|c| {
            button_with(
                c,
                &f.title,
                "Continue",
                24.0,
                PaperButton::default(),
                col.clone(),
                Act::Continue,
            );
            c.spawn((
                label(
                    &f.body,
                    format!("{} · {}", last.title, saves::when(last.modified)),
                    14.0,
                    INK_SOFT,
                ),
                Node {
                    align_self: AlignSelf::Center,
                    margin: UiRect::top(px(3)),
                    ..default()
                },
            ));
        });
    }
    button_with(
        p,
        &f.title,
        "New Campaign",
        24.0,
        PaperButton::default(),
        col.clone(),
        Act::Page(Page::Campaign),
    );
    button_with(
        p,
        &f.title,
        "Single Battle",
        24.0,
        PaperButton::default(),
        col.clone(),
        Act::Page(Page::Battle),
    );
    let none = m.saves.is_empty();
    button_with(
        p,
        &f.title,
        "Load a Game",
        24.0,
        PaperButton {
            on: false,
            disabled: none,
        },
        col.clone(),
        Act::Page(Page::Load),
    );
    button_with(p, &f.title, "Settings", 24.0, PaperButton::default(), col.clone(), Act::Settings);
    button_with(
        p,
        &f.title,
        "The Handbook",
        24.0,
        PaperButton::default(),
        col.clone(),
        Act::Handbook,
    );
    button_with(
        p,
        &f.title,
        "Quit",
        24.0,
        PaperButton::default(),
        col,
        Act::Quit,
    );
    p.spawn(Node {
        flex_grow: 1.0,
        ..default()
    });
    p.spawn(rule());
    p.spawn(label(
        &f.body,
        "F1 opens the handbook anywhere: the arms, drill and manner of war in 1809, the staff maps, and the keys. In the field, Esc opens this book of orders again (save, load, quit). On campaign, C opens the map and N the army.",
        14.0,
        INK_SOFT,
    ));
}

fn path_words(p: Path) -> (&'static str, &'static str) {
    match p {
        Path::Fire => (
            "Fire",
            "Two-rank lines and musketry drill: win the firefight. Raises mostly foot.",
        ),
        Path::Shock => (
            "Shock",
            "Quick step and the bayonet, columns and horse: break them with the charge.",
        ),
        Path::Guns => (
            "Guns",
            "The grand battery: grind them down with guns, then hold the ground.",
        ),
        Path::Light => (
            "Light",
            "Skirmish screens and rifles: bleed them from beyond musket range.",
        ),
        Path::Horse => (
            "Horse",
            "Cuirassiers, lancers and horse guns: ride them down.",
        ),
    }
}

/// The player's side keeps a path only for the temper of its generals.
fn temper_words(p: Path) -> (&'static str, &'static str) {
    match p {
        Path::Fire => ("Steady", "Steady generals hold their ground and let the enemy come on."),
        Path::Shock => ("Bold", "Bold generals go at the enemy when they see an opening."),
        Path::Guns => ("Cautious", "Cautious generals hold back and keep their men out of harm."),
        Path::Light => ("Patient", "Patient generals are a little readier to advance than steady ones, and as careful."),
        Path::Horse => ("Dashing", "Dashing generals are quick to attack and slow to count the cost."),
    }
}

fn campaign(p: &mut ChildSpawnerCommands, f: &HudFonts, m: &Model) {
    p.spawn(label(&f.title, "A New Campaign", 32.0, INK));
    p.spawn(label(
        &f.body,
        "You command the French. Choose the island and the armies.",
        15.0,
        INK_SOFT,
    ));
    heading(p, &f.title, "The island", 17.0);
    p.spawn(Node {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: px(6),
        ..default()
    })
    .with_children(|r| {
        button(r, &f.body, "‹", 16.0, Act::SeedStep(-1));
        r.spawn((
            label(&f.title, format!("No. {}", m.seed), 20.0, INK),
            Node {
                min_width: px(110),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ));
        button(r, &f.body, "›", 16.0, Act::SeedStep(1));
        button(r, &f.body, "Another island", 15.0, Act::SeedRandom);
    });
    p.spawn(Node {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: px(8),
        margin: UiRect::top(px(5)),
        ..default()
    })
    .with_children(|r| {
        button(r, &f.body, "Shape the island…", 15.0, Act::Page(Page::Island));
        let what = match m.settings.preset() {
            Some(i) => PRESETS[i].0.to_string(),
            None => "Your own island".to_string(),
        };
        r.spawn(label(&f.body, what, 14.0, INK_SOFT));
    });
    p.spawn(Node {
        height: px(5),
        ..default()
    });
    choices(p, &f.body, &SIZES.map(|s| s.0), m.size, 15.0, Act::Size);
    // Doctrines are not a build chosen here: the player takes them one at a
    // time from any tree of the School of War. What is chosen here is only
    // the temper of the generals under you.
    heading(p, &f.title, "Your generals", 17.0);
    choices(p, &f.body, &Path::ALL.map(|x| temper_words(x).0), m.path, 15.0, Act::Path);
    p.spawn((
        label(
            &f.body,
            format!(
                "{} Doctrines are yours to choose: take them from any tree in the School of War (Y) as points come in.",
                temper_words(Path::ALL[m.path]).1
            ),
            14.0,
            INK_SOFT,
        ),
        Node { margin: UiRect::top(px(4)), ..default() },
    ));
    heading(p, &f.title, "The enemy marshal", 17.0);
    let mut opts: Vec<&str> = Path::ALL.iter().map(|x| path_words(*x).0).collect();
    opts.push("Unknown");
    choices(p, &f.body, &opts, m.enemy, 15.0, Act::Enemy);
    if let Some(e) = Path::ALL.get(m.enemy) {
        p.spawn((
            label(&f.body, path_words(*e).1, 14.0, INK_SOFT),
            Node {
                margin: UiRect::top(px(4)),
                ..default()
            },
        ));
    }
    heading(p, &f.title, "Each army", 17.0);
    choices(
        p,
        &f.body,
        &["One division", "Two divisions", "Three divisions"],
        m.divisions as usize - 1,
        15.0,
        |i| Act::Divisions(i as u32 + 1),
    );
    heading(p, &f.title, "Corps a side", 17.0);
    choices(p, &f.body, &["One corps", "Two corps", "Three corps"], m.corps as usize - 1, 15.0, |i| Act::Corps(i as u32 + 1));
    heading(p, &f.title, "Weather", 17.0);
    choices(p, &f.body, &SKIES.map(|s| s.0), m.sky, 15.0, Act::Sky);
    p.spawn(Node {
        flex_grow: 1.0,
        min_height: px(14),
        ..default()
    });
    p.spawn(Node {
        flex_direction: FlexDirection::Row,
        justify_content: JustifyContent::SpaceBetween,
        ..default()
    })
    .with_children(|r| {
        button(r, &f.title, "Back", 20.0, Act::Page(Page::Title));
        button(r, &f.title, "Begin the Campaign", 22.0, Act::Begin);
    });
}

fn battle(p: &mut ChildSpawnerCommands, f: &HudFonts, m: &Model) {
    p.spawn(label(&f.title, "A Single Battle", 32.0, INK));
    heading(p, &f.title, "The field", 17.0);
    choices(
        p,
        &f.body,
        &BATTLES.map(|b| b.0),
        m.battle,
        15.0,
        Act::Battle,
    );
    p.spawn((
        label(&f.body, BATTLES[m.battle].1, 14.0, INK_SOFT),
        Node {
            margin: UiRect::top(px(4)),
            ..default()
        },
    ));
    heading(p, &f.title, "The island", 17.0);
    p.spawn(Node {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: px(6),
        ..default()
    })
    .with_children(|r| {
        button(r, &f.body, "‹", 16.0, Act::SeedStep(-1));
        r.spawn((
            label(&f.title, format!("No. {}", m.seed), 20.0, INK),
            Node {
                min_width: px(110),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ));
        button(r, &f.body, "›", 16.0, Act::SeedStep(1));
        button(r, &f.body, "Another island", 15.0, Act::SeedRandom);
    });
    if m.battle == 2 {
        let drills = rl_sim::training::Drill::ALL;
        heading(p, &f.title, "The drill", 17.0);
        choices(p, &f.body, &drills.map(|d| d.title()), m.drill, 15.0, Act::Drill);
        p.spawn((label(&f.body, drills[m.drill].brief(), 14.0, INK_SOFT), Node { margin: UiRect::top(px(4)), ..default() }));
    }
    if m.battle == 0 {
        heading(p, &f.title, "Your general", 17.0);
        choices(
            p,
            &f.body,
            &["Waits for your orders", "Attacks at once"],
            m.auto as usize,
            15.0,
            |i| Act::Auto(i == 1),
        );
    }
    heading(p, &f.title, "Weather", 17.0);
    // A battle's own sky is a fair, still day, so "Fair" is not offered twice.
    let skies: Vec<usize> = (0..SKIES.len()).filter(|&i| i != 1).collect();
    let words: Vec<&str> = skies
        .iter()
        .map(|&i| if i == 0 { "Fair and still" } else { SKIES[i].0 })
        .collect();
    let chosen = skies.iter().position(|&i| i == m.sky).unwrap_or(0);
    choices(p, &f.body, &words, chosen, 15.0, move |k| {
        Act::Sky(skies[k])
    });
    p.spawn(Node {
        flex_grow: 1.0,
        min_height: px(14),
        ..default()
    });
    p.spawn(Node {
        flex_direction: FlexDirection::Row,
        justify_content: JustifyContent::SpaceBetween,
        ..default()
    })
    .with_children(|r| {
        button(r, &f.title, "Back", 20.0, Act::Page(Page::Title));
        button(r, &f.title, "To the Field", 22.0, Act::Begin);
    });
}

const LOAD_ROWS: usize = 9;

fn load(p: &mut ChildSpawnerCommands, f: &HudFonts, m: &Model) {
    p.spawn(label(&f.title, "Load a Game", 32.0, INK));
    p.spawn(label(
        &f.body,
        format!("Saves are kept in {}", saves::dir().display()),
        13.0,
        INK_SOFT,
    ));
    p.spawn(rule());
    if m.saves.is_empty() {
        p.spawn(label(
            &f.body,
            "No saved games yet. In the field, Esc and then Save.",
            15.0,
            INK_SOFT,
        ));
    }
    for (i, s) in m.saves.iter().enumerate().skip(m.scroll).take(LOAD_ROWS) {
        p.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                padding: UiRect::axes(px(10), px(5)),
                margin: UiRect::bottom(px(4)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(3)),
                ..default()
            },
            BackgroundColor(PAPER_HI),
            BorderColor::all(RULE.with_alpha(0.6)),
            Outline {
                width: px(1.5),
                offset: px(1),
                color: Color::NONE,
            },
            PaperButton::default(),
            Act::Load(i),
        ))
        .with_children(|r| {
            r.spawn(Node {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            })
            .with_children(|t| {
                t.spawn((label(&f.title, &s.title, 17.0, INK), Pickable::IGNORE));
                t.spawn((
                    label(&f.body, saves::when(s.modified), 14.0, INK_SOFT),
                    Pickable::IGNORE,
                ));
            });
            r.spawn((label(&f.body, &s.detail, 13.0, INK_SOFT), Pickable::IGNORE));
            if let Some(why) = &s.refusal {
                r.spawn((label(&f.body, why, 13.0, Color::srgb(0.55, 0.16, 0.1)), Pickable::IGNORE));
            }
        });
    }
    p.spawn(Node {
        flex_grow: 1.0,
        min_height: px(10),
        ..default()
    });
    p.spawn(Node {
        flex_direction: FlexDirection::Row,
        justify_content: JustifyContent::SpaceBetween,
        ..default()
    })
    .with_children(|r| {
        button(r, &f.title, "Back", 20.0, Act::Page(Page::Title));
        if m.saves.len() > LOAD_ROWS {
            r.spawn(Node {
                flex_direction: FlexDirection::Row,
                column_gap: px(6),
                ..default()
            })
            .with_children(|s| {
                button_with(
                    s,
                    &f.body,
                    "Newer",
                    15.0,
                    PaperButton {
                        on: false,
                        disabled: m.scroll == 0,
                    },
                    Node::default(),
                    Act::Scroll(-1),
                );
                button_with(
                    s,
                    &f.body,
                    "Older",
                    15.0,
                    PaperButton {
                        on: false,
                        disabled: m.scroll + LOAD_ROWS >= m.saves.len(),
                    },
                    Node::default(),
                    Act::Scroll(1),
                );
            });
        }
    });
}

fn on_click(
    mut click: On<PointerClick>,
    acts: Query<(&Act, Option<&PaperButton>)>,
    mut model: ResMut<Model>,
    mut launch: ResMut<Launch>,
    mut next: ResMut<NextState<AppState>>,
    mut exit: MessageWriter<AppExit>,
    mut screen: ResMut<crate::hud::screens::Screen>,
    mut settings: ResMut<crate::hud::settings::SettingsOpen>,
) {
    let Ok((&act, state)) = acts.get(click.entity) else {
        return;
    };
    click.propagate(false);
    if state.is_some_and(|s| s.disabled) {
        return;
    }
    let m = &mut *model;
    match act {
        Act::Page(p) => {
            m.page = p;
            if p == Page::Load {
                m.saves = saves::list();
                m.scroll = 0;
            }
        }
        Act::Continue => {
            if let Some(s) = m.saves.iter().find(|s| s.refusal.is_none()) {
                start_load(&mut launch, s);
                next.set(AppState::Loading);
            }
        }
        Act::Load(i) => {
            // A save from another version is listed, with why, but not loaded.
            if let Some(s) = m.saves.get(i).filter(|s| s.refusal.is_none()) {
                start_load(&mut launch, s);
                next.set(AppState::Loading);
            }
        }
        Act::Scroll(d) => {
            m.scroll = (m.scroll as i64 + d as i64 * LOAD_ROWS as i64)
                .clamp(0, m.saves.len().saturating_sub(1) as i64) as usize
        }
        Act::Handbook => *screen = crate::hud::screens::Screen::Handbook,
        Act::Settings => settings.0 = true,
        Act::Quit => {
            exit.write(AppExit::Success);
        }
        Act::SeedStep(d) => m.seed = (m.seed as i64 + d).max(1) as u64,
        Act::SeedRandom => m.seed = random_seed(),
        Act::Size(i) => m.size = i,
        Act::Path(i) => m.path = i,
        Act::Enemy(i) => m.enemy = i,
        Act::Divisions(d) => m.divisions = d,
        Act::Corps(c) => m.corps = c,
        Act::Sky(i) => m.sky = i,
        Act::Battle(i) => m.battle = i,
        Act::Drill(i) => m.drill = i,
        Act::Auto(a) => m.auto = a,
        Act::Preset(i) => m.settings = GenSettings::preset_or_parse(PRESETS[i].0).unwrap_or_default(),
        Act::Slide(i, d) => {
            let sl = &SLIDERS[i];
            let at = (m.settings.stop(i) as i32 + d).clamp(0, 4) as usize;
            m.settings.set(sl.key, sl.stops[at].0);
        }
        Act::Begin => {
            configure(m, &mut launch);
            next.set(AppState::Loading);
        }
    }
}

fn start_load(launch: &mut Launch, save: &saves::SaveInfo) {
    launch.load = Some(save.path.to_string_lossy().into_owned());
    if save.campaign {
        launch.cam_dist = 1800.0;
    }
}

/// Write the player's choices into the launch settings.
fn configure(m: &Model, launch: &mut Launch) {
    launch.world = WorldParams {
        seed: m.seed,
        size_m: if matches!(m.page, Page::Campaign | Page::Island) {
            SIZES[m.size].1
        } else {
            12_288
        },
        spacing_m: 16,
    };
    launch.settings = m.settings;
    launch.weather = SKIES[m.sky].1.map(str::to_string);
    launch.load = None;
    match m.page {
        Page::Campaign | Page::Island => {
            launch.scenario = "campaign".into();
            launch.play = true;
            launch.divisions = m.divisions;
            launch.corps = m.corps;
            let enemy = if m.enemy < 3 {
                m.enemy
            } else {
                (m.seed % 3) as usize
            };
            launch.paths = [
                Path::ALL[m.path].name().into(),
                Path::ALL[enemy].name().into(),
            ];
            // Campaigns watch the whole island: start from higher up.
            launch.cam_dist = 1800.0;
        }
        _ => {
            launch.scenario = if m.battle == 1 {
                "march".into()
            } else if m.battle == 2 {
                launch.drill = rl_sim::training::Drill::ALL[m.drill].name().into();
                launch.focus_bn = 0;
                (launch.cam_dist, launch.cam_pitch, launch.cam_yaw) = (420.0, 0.6, -0.35);
                "training".into()
            } else {
                "battle".into()
            };
            launch.men = 0;
            launch.auto = m.auto && m.battle == 0;
            // The hour is the scenario's own, so a save rebuilds the same game.
            launch.start_hour = None;
        }
    }
}

/// Survey the island being chosen, off the main thread, and show it.
fn survey(
    model: Res<Model>,
    mut survey: ResMut<Survey>,
    mut images: ResMut<Assets<Image>>,
    mut note: Query<&mut Text, With<SurveyNote>>,
) {
    let size = if matches!(model.page, Page::Campaign | Page::Island) {
        SIZES[model.size].1
    } else {
        12_288
    };
    let want = (model.seed, size, model.settings);
    let survey = &mut *survey;
    if let Some((key, task)) = &mut survey.task
        && let Some(px) = check_ready(task)
    {
        let key = *key;
        survey.task = None;
        let (px, story) = px;
        if let Some(mut img) = images.get_mut(&survey.image) {
            img.data = Some(px);
        }
        survey.story = story;
        survey.shown = Some(key);
    }
    let busy = survey.task.is_some();
    if !busy && survey.shown != Some(want) {
        let (seed, size_m, settings) = want;
        let task = AsyncComputeTaskPool::get().spawn(async move {
            let world = World::generate_with(
                WorldParams {
                    seed,
                    size_m,
                    spacing_m: 16,
                },
                settings,
            );
            let px = papermap::draw(
                &world,
                Style {
                    n: PREVIEW,
                    frame: true,
                },
            );
            // history: the island's story under the survey.
            let mut story = format!("{}\n{}\n", world.history.summary(), world.climate.describe());
            for l in world.history.chronicle(5) {
                story += &format!("\n{l}");
            }
            (px, story)
        });
        survey.task = Some((want, task));
    }
    if let Ok(mut t) = note.single_mut() {
        let s = if model.page == Page::Title {
            String::new()
        } else if survey.shown == Some(want) {
            format!("The island No. {}, {} km a side. {}", want.0, want.1 / 1024, survey.story)
        } else {
            "Surveying the island...".into()
        };
        if t.0 != s {
            t.0 = s;
        }
    }
}

/// history: the island's generation settings, Factorio-style: a preset, then
/// each slider stepped through five stops; the survey on the right redraws.
fn island(p: &mut ChildSpawnerCommands, f: &HudFonts, m: &Model) {
    p.spawn(label(&f.title, "Shape the Island", 32.0, INK));
    p.spawn(label(
        &f.body,
        "Its land, climate and past. Every island is generated with its history, peoples, towns and roads.",
        14.0,
        INK_SOFT,
    ));
    heading(p, &f.title, "Presets", 17.0);
    let names: Vec<&str> = PRESETS.iter().map(|x| x.0).collect();
    let chosen = m.settings.preset().unwrap_or(usize::MAX);
    choices(p, &f.body, &names, chosen, 14.0, Act::Preset);
    if let Some(i) = m.settings.preset() {
        p.spawn((label(&f.body, PRESETS[i].1, 13.0, INK_SOFT), Node { margin: UiRect::top(px(3)), ..default() }));
    }
    heading(p, &f.title, "The land and its past", 17.0);
    for (i, sl) in SLIDERS.iter().enumerate() {
        let at = m.settings.stop(i);
        p.spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(6),
            margin: UiRect::top(px(3)),
            ..default()
        })
        .with_children(|r| {
            r.spawn((label(&f.body, sl.label, 15.0, INK), Node { width: px(96), ..default() }));
            button(r, &f.body, "‹", 14.0, Act::Slide(i, -1));
            r.spawn((
                label(&f.title, sl.stops[at].1, 15.0, INK),
                Node { width: px(104), justify_content: JustifyContent::Center, ..default() },
            ));
            button(r, &f.body, "›", 14.0, Act::Slide(i, 1));
            // Five pips: where the slider stands.
            let pips: String = (0..5).map(|k| if k == at { '●' } else { '·' }).collect();
            r.spawn(label(&f.body, pips, 13.0, INK_SOFT));
        });
        p.spawn((label(&f.body, sl.hint, 12.0, INK_FAINT), Node { margin: UiRect::left(px(102)), ..default() }));
    }
    p.spawn(Node { flex_grow: 1.0, min_height: px(10), ..default() });
    p.spawn(Node { flex_direction: FlexDirection::Row, justify_content: JustifyContent::SpaceBetween, ..default() }).with_children(|r| {
        button(r, &f.title, "Back", 20.0, Act::Page(Page::Campaign));
        button(r, &f.title, "Begin the Campaign", 22.0, Act::Begin);
    });
}
