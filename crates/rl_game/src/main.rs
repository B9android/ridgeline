//! Ridgeline, Bevy client.
//!
//! The sim (`rl_sim`) is the truth. This app is a set of plugins that read it,
//! interpolate between ticks, draw it, and send commands back as messages.
//! See docs/ARCHITECTURE.md for the frame schedule and the rules.
//!
//! Controls: WASD/arrows pan | Q/E rotate | R/F tilt | wheel zoom |
//! left-click select (Shift adds, Tab all) | right-click march the selection
//! (or all foot) | 1/2/3 line/column/square | V fire at will, by volley, by rank |
//! B cycle blueprints, left-click place (nearest French battalion digs it) |
//! J attack and L hold-and-dig (the general's intent, at the cursor) |
//! K cavalry charge | G guns forward | H halt | Z the general rides to the cursor, X back to his men | Shift: orders at once (easier command modes) |
//! Space pause | +/- time compression | T tilt-shift on/off.
//! Art styles (optional shaders, low poly by default): Esc, Art style.
//! Training ground (`--scenario training --drill range`): one drill on its
//! own (parade, formations, range, pond, river, passing, volley).
//! Campaign (`--scenario campaign [--french P] [--allied P] [--play]`):
//! Y school of war (doctrine trees) | U/I/O raise foot/horse/guns near the cursor | P building
//! menu of the town nearest the cursor | F5 save (`--load file` resumes).
//!
//! `--version` prints the build's version and git commit (also shown in the
//! bottom-left corner of the window and in its title).
//! `--screenshot out.png [--frames N]` renders N battle frames, saves, exits.
//! `--weather rain` (clear, cloudy, overcast, rain, storm, snow, fog, or
//! changing) sets the sky; `--look x,y` centres the view on a world point.
//! `--command general|staff|all` plays in that command mode (what the player
//! sees of the enemy, and whether Shift sends orders at once).

// Bevy systems take their dependencies as parameters; long lists are normal.
#![allow(clippy::too_many_arguments, clippy::type_complexity)]

mod art_style;
mod bands;
mod camera;
mod capture;
mod clouds;
mod command;
mod command_ui;
mod effects;
mod fire;
mod hud;
mod fog;
mod general;
mod input;
mod landmarks;
mod life;
mod lore;
mod menu;
mod meshes;
mod night;
mod overlay;
mod playtest;
mod replay;
mod sound;
mod saves;
mod sim_bridge;
mod sky;
mod terrain;
mod ui_motion;
mod towns;
mod traffic;
mod townsfolk;
mod training;
mod units;
mod version;
mod water;
mod weather;
mod weather_fx;
mod works;

use bevy::prelude::*;
use rl_world::WorldParams;

/// Top-level app flow. Loading generates the world off the main thread.
#[derive(States, Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    /// ui: the main menu (when the game starts with no arguments).
    Menu,
    #[default]
    Loading,
    Battle,
}

/// Per-frame order inside `Update` while in a battle. Chained, so every frame
/// is: read input -> step the sim -> sync visuals to sim state -> present
/// (sun, camera, HUD, capture).
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GameSet {
    Input,
    Sim,
    Sync,
    Present,
}

/// Everything decided on the command line, read once at startup.
#[derive(Resource, Clone, Debug)]
pub struct Launch {
    pub world: WorldParams,
    /// history: `--world <preset or key=value,...>`: how the island is generated.
    pub settings: rl_world::GenSettings,
    pub start_hour: Option<f32>,
    pub advance_s: u64,
    pub cam_dist: f32,
    pub cam_pitch: f32,
    pub cam_yaw: f32,
    /// Battalion the camera starts on.
    pub focus_bn: usize,
    /// The French general attacks at once instead of waiting for orders.
    pub auto: bool,
    pub screenshot: Option<String>,
    pub frames: u32,
    /// Add reserves until this many men are on the field (scale tests).
    pub men: u32,
    /// `battle` (default) or `march`: two corps meet on the road; or
    /// `training`: one drill on the training ground (`--drill`).
    pub scenario: String,
    /// The training ground's drill (`--drill range`; see `rl_sim::training`).
    pub drill: String,
    /// Time this many frames after warm-up, print the numbers, exit.
    pub bench_frames: u32,
    /// Campaign: each side's doctrine path (fire, shock, guns).
    pub paths: [String; 2],
    /// Campaign: the player commands the French (else both sides are AI).
    pub play: bool,
    /// Start from this save file.
    pub load: Option<String>,
    /// terrain: `--weather <clear|cloudy|overcast|rain|storm|snow|fog|changing>`.
    pub weather: Option<String>,
    /// terrain: `--look x,y`: centre the view on this world point (metres).
    pub look: Option<Vec2>,
    /// ui: start at the main menu (no arguments, or `--menu`).
    pub menu: bool,
    /// ui: campaign: divisions in each corps (`--divisions N`, default 2).
    pub divisions: u32,
    /// M9: campaign: corps a side (`--corps N`, default 1).
    pub corps: u32,
    /// M10: open a sheet at the start (`--sheet army|map|doctrine[:id]`), for screenshots.
    pub sheet: Option<String>,
    /// M14: open the first letter waiting (`--letter`), for screenshots.
    pub letter: bool,
    /// `--letter-patron`: the first letter from a townsperson instead.
    pub letter_patron: bool,
    /// M7: fight the order of battle in this file (`--oob file`).
    pub oob: Option<String>,
    /// M7: watch this save as a replay (`--replay file`).
    pub replay: Option<String>,
    /// polish: play the game from a script of inputs (`--script file`).
    pub script: Option<String>,
    /// art: `--style <polished|diorama|watercolour|engraving|pixel|ligne>`.
    pub style: Option<String>,
    /// art: `--no-hud` hides the panels (style comparisons).
    pub no_hud: bool,
    /// Lay a staff map over the field from the start (`--overlay supply|ground|sight|fire|hold|command`), for screenshots.
    pub overlay: Option<String>,
    /// Show this first-time hint (`--hint start|march|courier|enemy|general|fire|campaign`), for screenshots.
    pub hint: Option<String>,
    /// slice 1: play in this command mode (`--command general|staff|all`);
    /// screenshots otherwise show the whole field.
    pub command: Option<hud::settings::CommandMode>,
}

impl Launch {
    fn from_args() -> Launch {
        let args: Vec<String> = std::env::args().collect();
        let get = |k: &str| args.windows(2).find(|w| w[0] == k).map(|w| w[1].clone());
        let num = |k: &str, d: f32| get(k).and_then(|s| s.parse::<f32>().ok()).unwrap_or(d);
        Launch {
            world: WorldParams {
                seed: get("--seed").and_then(|s| s.parse().ok()).unwrap_or(1809),
                size_m: get("--size").and_then(|s| s.parse().ok()).unwrap_or(12_288),
                spacing_m: 16,
            },
            settings: get("--world")
                .map(|w| rl_world::GenSettings::preset_or_parse(&w).expect("--world: a preset (Temperate, Highlands, Fenland, ...) or key=value pairs"))
                .unwrap_or_default(),
            start_hour: get("--time").and_then(|s| s.parse().ok()),
            advance_s: get("--advance").and_then(|s| s.parse().ok()).unwrap_or(0),
            // polish: a campaign opens over the army, not beside one gun.
            cam_dist: num(
                "--cam-dist",
                match get("--scenario").as_deref() {
                    Some("campaign") => 1800.0,
                    // The training ground: the unit and its marker in one view.
                    Some("training") => 420.0,
                    _ => 140.0,
                },
            ),
            cam_pitch: num("--cam-pitch", if get("--scenario").as_deref() == Some("training") { 0.6 } else { 0.36 }),
            // The training ground looks over the unit's shoulder, not from its flank.
            cam_yaw: num("--cam-yaw", if get("--scenario").as_deref() == Some("training") { -0.35 } else { -0.9 }),
            // The training ground's own unit is the first.
            focus_bn: get("--focus").and_then(|s| s.parse().ok()).unwrap_or(if get("--scenario").as_deref() == Some("training") { 0 } else { 5 }),
            auto: args.iter().any(|a| a == "--auto"),
            screenshot: get("--screenshot"),
            frames: get("--frames").and_then(|s| s.parse().ok()).unwrap_or(90),
            men: get("--men").and_then(|s| s.parse().ok()).unwrap_or(0),
            scenario: get("--scenario").unwrap_or_else(|| "battle".into()),
            drill: get("--drill").unwrap_or_else(|| "range".into()),
            bench_frames: get("--bench").and_then(|s| s.parse().ok()).unwrap_or(0),
            paths: [get("--french").unwrap_or_else(|| "shock".into()), get("--allied").unwrap_or_else(|| "guns".into())],
            play: args.iter().any(|a| a == "--play"),
            load: get("--load"),
            weather: get("--weather"),
            look: get("--look").and_then(|s| {
                let (x, y) = s.split_once(',')?;
                Some(Vec2::new(x.parse().ok()?, y.parse().ok()?))
            }),
            menu: args.len() <= 1 || args.iter().any(|a| a == "--menu"),
            divisions: get("--divisions").and_then(|s| s.parse().ok()).unwrap_or(2),
            corps: get("--corps").and_then(|s| s.parse().ok()).unwrap_or(1),
            sheet: get("--sheet"),
            letter: args.iter().any(|a| a == "--letter" || a == "--letter-patron"),
            letter_patron: args.iter().any(|a| a == "--letter-patron"),
            oob: get("--oob"),
            replay: get("--replay"),
            script: get("--script"),
            style: get("--style"),
            no_hud: args.iter().any(|a| a == "--no-hud"),
            overlay: get("--overlay"),
            hint: get("--hint"),
            command: get("--command").map(|c| {
                let i = hud::settings::COMMANDS.iter().position(|m| m.1 == c).expect("--command: general, staff or all");
                hud::settings::CommandMode::ALL[i]
            }),
        }
    }
}

/// Render-space origin in world metres. Render space is centred on the battle
/// so f32 precision is best where the figures are.
#[derive(Resource, Clone, Copy)]
pub struct Origin {
    pub x: f32,
    pub y: f32,
}

/// World (x east, y north, h up) in metres -> Bevy (x, y up, -z north).
pub fn to3(o: &Origin, x: f32, y: f32, h: f32) -> Vec3 {
    Vec3::new(x - o.x, h, -(y - o.y))
}

pub fn from3(o: &Origin, p: Vec3) -> (f32, f32) {
    (p.x + o.x, -p.z + o.y)
}

/// The whole game as one plugin, so tools and tests can build the same app.
pub struct RidgelinePlugin;

impl Plugin for RidgelinePlugin {
    fn build(&self, app: &mut App) {
        // ui: the main menu comes first when the game is started bare.
        let start = if app.world().get_resource::<Launch>().is_some_and(|l| l.menu) { AppState::Menu } else { AppState::Loading };
        app.insert_state(start)
            .configure_sets(
                Update,
                (GameSet::Input, GameSet::Sim, GameSet::Sync, GameSet::Present)
                    .chain()
                    .run_if(in_state(AppState::Battle)),
            )
            .add_plugins((
                sim_bridge::SimBridgePlugin,
                terrain::TerrainPlugin,
                units::UnitsPlugin,
                works::WorksPlugin,
                sky::SkyPlugin,
                camera::CameraPlugin,
                input::InputPlugin,
                hud::HudPlugin,
                capture::CapturePlugin,
                effects::EffectsPlugin,
                fire::FirePlugin,
                bands::BandsPlugin,
                towns::TownsPlugin,
                command_ui::CommandUiPlugin,
            ))
            .add_plugins((weather::WeatherPlugin, water::WaterPlugin, command::CommandPlugin, clouds::CloudsPlugin, townsfolk::TownsfolkPlugin))
            .add_plugins((weather_fx::WeatherFxPlugin, night::NightPlugin, life::LifePlugin, traffic::TrafficPlugin, ui_motion::plugin))
            .add_plugins(menu::MenuPlugin)
            .add_plugins(replay::ReplayPlugin)
            .add_plugins(sound::SoundPlugin)
            .add_plugins(playtest::PlaytestPlugin)
            .add_plugins(art_style::ArtStylePlugin)
            .add_plugins(overlay::OverlayPlugin)
            .add_plugins(version::VersionPlugin)
            .add_plugins(training::TrainingPlugin)
            .add_plugins((fog::FogPlugin, general::GeneralPlugin));
    }
}

fn main() {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("Ridgeline {}", version::version_string());
        return;
    }
    let launch = Launch::from_args();
    // ui: the window as the player last set it (screenshots and benches keep
    // the fixed 1600 x 900 they are compared at).
    let settings = if launch.screenshot.is_some() || launch.bench_frames > 0 { hud::settings::Settings::default() } else { hud::settings::load() };
    let (mode, size) = settings.window();
    App::new()
        .insert_resource(launch)
        .insert_resource(settings)
        .insert_resource(ClearColor(Color::BLACK))
        .insert_resource(GlobalAmbientLight::NONE)
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window { title: "Ridgeline".into(), resolution: size.into(), mode, ..default() }),
            ..default()
        }))
        .add_plugins(RidgelinePlugin)
        .run();
}
