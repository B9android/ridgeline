//! Settings: the window (a size, or the full screen), the size of the
//! interface and how much the player sees (the command mode), kept
//! between runs in `settings.txt` beside the saves folder.
//!
//! The interface scales with the window: it is laid out for 1600 by 900,
//! and [`UiScale`] grows or shrinks it to fit whatever the window is
//! (0.8 at 1280 by 720, 1.6 at 2560 by 1440), times the player's own
//! choice of size. So panels keep their places and never collide, and stay
//! readable on a large screen.
//!
//! The sheet opens from the main menu and from the book of orders, over
//! whatever is on screen.

use super::{
    HudFonts,
    theme::*,
    widgets::{PaperButton, button_with, choices, heading},
};
use bevy::{
    picking::events::PointerClick,
    prelude::*,
    window::{MonitorSelection, PrimaryWindow, WindowMode},
};
use std::path::PathBuf;

/// The layout the interface is drawn for.
pub const DESIGN: Vec2 = Vec2::new(1600.0, 900.0);

/// Window choices: (label, size; None = the full screen).
pub const WINDOWS: [(&str, Option<(u32, u32)>); 5] = [
    ("1280 × 720", Some((1280, 720))),
    ("1600 × 900", Some((1600, 900))),
    ("1920 × 1080", Some((1920, 1080))),
    ("2560 × 1440", Some((2560, 1440))),
    ("Full screen", None),
];
/// Interface sizes, as a share of what fits the window.
pub const SIZES: [(&str, f32); 4] = [("Smaller", 0.85), ("Fitted", 1.0), ("Larger", 1.15), ("Largest", 1.3)];

/// How much the player sees and how fast orders go: (label, word kept in
/// the settings file, what it means). The first is the game as meant.
pub const COMMANDS: [(&str, &str, &str); 3] = [
    (
        "As the general",
        "general",
        "You see the enemy your general can see, and those close to your own men; the rest only as your officers last reported them. Orders ride.",
    ),
    ("With the staff", "staff", "You see every enemy your army can see now. Hold Shift for the general's eye: orders arrive at once."),
    ("All-seeing", "all", "You see the whole field, and Shift gives the general's eye. For learning the ground and watching."),
];

/// What the player sees and how orders go; see [`COMMANDS`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CommandMode {
    #[default]
    General,
    Staff,
    AllSeeing,
}

impl CommandMode {
    pub const ALL: [CommandMode; 3] = [CommandMode::General, CommandMode::Staff, CommandMode::AllSeeing];
    pub fn index(self) -> usize {
        self as usize
    }
    /// The general's eye (Shift: orders at once) is allowed.
    pub fn instant_orders(self) -> bool {
        self != CommandMode::General
    }
}

#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Index into [`WINDOWS`].
    pub window: usize,
    /// Index into [`SIZES`].
    pub size: usize,
    pub command: CommandMode,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { window: 1, size: 1, command: CommandMode::General }
    }
}

impl Settings {
    pub fn to_text(&self) -> String {
        let w = match WINDOWS[self.window].1 {
            Some((x, y)) => format!("{x}x{y}"),
            None => "fullscreen".into(),
        };
        format!("window {w}\ninterface {}\ncommand {}\n", (SIZES[self.size].1 * 100.0).round() as u32, COMMANDS[self.command.index()].1)
    }

    /// Read settings; anything unknown keeps its default.
    pub fn from_text(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let mut w = line.split_whitespace();
            match (w.next(), w.next()) {
                (Some("window"), Some("fullscreen")) => s.window = WINDOWS.len() - 1,
                (Some("window"), Some(v)) => {
                    if let Some(i) = WINDOWS.iter().position(|(_, d)| d.is_some_and(|(x, y)| format!("{x}x{y}") == v)) {
                        s.window = i;
                    }
                }
                (Some("interface"), Some(v)) => {
                    if let Some(i) = SIZES.iter().position(|(_, f)| ((f * 100.0).round() as u32).to_string() == v) {
                        s.size = i;
                    }
                }
                (Some("command"), Some(v)) => {
                    if let Some(i) = COMMANDS.iter().position(|c| c.1 == v) {
                        s.command = CommandMode::ALL[i];
                    }
                }
                _ => {}
            }
        }
        s
    }

    /// The window as Bevy takes it.
    pub fn window(&self) -> (WindowMode, (u32, u32)) {
        match WINDOWS[self.window].1 {
            Some(size) => (WindowMode::Windowed, size),
            None => (WindowMode::BorderlessFullscreen(MonitorSelection::Current), (1600, 900)),
        }
    }
}

fn path() -> PathBuf {
    let saves = crate::saves::dir();
    saves.parent().map(|p| p.join("settings.txt")).unwrap_or_else(|| PathBuf::from("ridgeline-settings.txt"))
}

/// The settings saved last time (defaults if none).
pub fn load() -> Settings {
    std::fs::read_to_string(path()).map(|t| Settings::from_text(&t)).unwrap_or_default()
}

fn store(s: &Settings) {
    let p = path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, s.to_text());
}

/// The settings sheet is open.
#[derive(Resource, Default)]
pub struct SettingsOpen(pub bool);

pub fn plugin(app: &mut App) {
    if !app.world().contains_resource::<Settings>() {
        app.insert_resource(load());
    }
    app.init_resource::<SettingsOpen>().add_systems(Update, (apply_window, scale, sheet).chain()).add_observer(on_click);
}

/// The interface scale for a window of this logical size.
pub fn fit(window: Vec2, size: f32) -> f32 {
    ((window.x / DESIGN.x).min(window.y / DESIGN.y) * size).clamp(0.5, 3.0)
}

fn scale(settings: Res<Settings>, windows: Query<&Window, With<PrimaryWindow>>, mut ui: ResMut<UiScale>) {
    let Ok(w) = windows.single() else { return };
    let want = fit(Vec2::new(w.width(), w.height()), SIZES[settings.size].1);
    if (ui.0 - want).abs() > 0.001 {
        ui.0 = want;
    }
}

fn apply_window(settings: Res<Settings>, mut windows: Query<&mut Window, With<PrimaryWindow>>, mut first: Local<bool>) {
    if !settings.is_changed() {
        return;
    }
    // The window was opened at these settings; save only real changes.
    if *first {
        store(&settings);
    }
    *first = true;
    let Ok(mut w) = windows.single_mut() else { return };
    let (mode, (x, y)) = settings.window();
    if w.mode != mode {
        w.mode = mode;
    }
    if mode == WindowMode::Windowed && (w.resolution.physical_width() != x || w.resolution.physical_height() != y) {
        w.resolution.set_physical_resolution(x, y);
    }
}

#[derive(Component)]
struct Root;

#[derive(Component, Clone, Copy, Debug)]
enum Act {
    Window(usize),
    Size(usize),
    Command(usize),
    TiltShift(bool),
    Close,
}

/// Draw the sheet when it opens or a setting changes.
fn sheet(
    mut commands: Commands,
    open: Res<SettingsOpen>,
    settings: Res<Settings>,
    roots: Query<Entity, With<Root>>,
    fonts: Option<Res<HudFonts>>,
    rig: Option<Res<crate::camera::CamRig>>,
    ui: Res<UiScale>,
    mut drawn: Local<Option<(Settings, bool, f32)>>,
) {
    let Some(fonts) = fonts else { return };
    let dof = rig.as_ref().map(|r| r.dof);
    let key = (*settings, dof.unwrap_or(false), ui.0);
    if !open.0 {
        for e in &roots {
            commands.entity(e).despawn();
        }
        *drawn = None;
        return;
    }
    if *drawn == Some(key) && !roots.is_empty() {
        return;
    }
    *drawn = Some(key);
    for e in &roots {
        commands.entity(e).despawn();
    }
    let f = &*fonts;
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
            GlobalZIndex(95),
            Root,
            Name::new("settings"),
        ))
        .with_children(|bg| {
            bg.spawn(paper(Node { width: px(520), flex_direction: FlexDirection::Column, padding: UiRect::all(px(20)), row_gap: px(4), ..default() }))
                .with_children(|p| {
                    p.spawn(Node { flex_direction: FlexDirection::Row, justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, ..default() })
                        .with_children(|h| {
                            h.spawn(label(&f.title, "Settings", 28.0, INK));
                            button_with(h, &f.body, "Done", 16.0, PaperButton::default(), Node::default(), Act::Close);
                        });
                    heading(p, &f.title, "Window", 17.0);
                    choices(p, &f.body, &WINDOWS.map(|w| w.0), settings.window, 15.0, Act::Window);
                    heading(p, &f.title, "Size of the papers", 17.0);
                    choices(p, &f.body, &SIZES.map(|s| s.0), settings.size, 15.0, Act::Size);
                    p.spawn((
                        label(
                            &f.body,
                            format!(
                                "The papers are laid out for 1600 × 900 and grow or shrink with the window; they are drawn at {:.0}% now.",
                                ui.0 * 100.0
                            ),
                            14.0,
                            INK_SOFT,
                        ),
                        Node { margin: UiRect::top(px(4)), ..default() },
                    ));
                    heading(p, &f.title, "Command", 17.0);
                    choices(p, &f.body, &COMMANDS.map(|c| c.0), settings.command.index(), 15.0, Act::Command);
                    p.spawn((label(&f.body, COMMANDS[settings.command.index()].2, 14.0, INK_SOFT), Node { margin: UiRect::top(px(4)), ..default() }));
                    if let Some(dof) = dof {
                        heading(p, &f.title, "The miniature", 17.0);
                        choices(p, &f.body, &["Tilt-shift focus", "All in focus"], if dof { 0 } else { 1 }, 15.0, |i| Act::TiltShift(i == 0));
                    }
                });
        });
}

fn on_click(
    mut click: On<PointerClick>,
    acts: Query<&Act>,
    mut settings: ResMut<Settings>,
    mut open: ResMut<SettingsOpen>,
    rig: Option<ResMut<crate::camera::CamRig>>,
) {
    let Ok(&act) = acts.get(click.entity) else { return };
    click.propagate(false);
    match act {
        Act::Window(i) => settings.window = i,
        Act::Size(i) => settings.size = i,
        Act::Command(i) => settings.command = CommandMode::ALL[i],
        Act::TiltShift(on) => {
            if let Some(mut r) = rig {
                r.dof = on;
            }
        }
        Act::Close => open.0 = false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_papers_fit_every_window() {
        assert!((fit(Vec2::new(1280.0, 720.0), 1.0) - 0.8).abs() < 1e-6);
        assert!((fit(Vec2::new(1600.0, 900.0), 1.0) - 1.0).abs() < 1e-6);
        assert!((fit(Vec2::new(2560.0, 1440.0), 1.0) - 1.6).abs() < 1e-6);
        // A narrow window is fitted by its width, so the panels still fit across.
        assert!((fit(Vec2::new(1280.0, 1024.0), 1.0) - 0.8).abs() < 1e-6);
        assert!((fit(Vec2::new(3840.0, 2160.0), 1.15) - 2.76).abs() < 1e-4);
    }

    #[test]
    fn settings_survive_a_round_trip() {
        for window in 0..WINDOWS.len() {
            for size in 0..SIZES.len() {
                for command in CommandMode::ALL {
                    let s = Settings { window, size, command };
                    assert_eq!(Settings::from_text(&s.to_text()), s);
                }
            }
        }
        assert_eq!(Settings::from_text("nonsense\nwindow 1x1"), Settings::default());
        // Settings files from before the command choice play as the general.
        assert_eq!(Settings::from_text("window 1600x900\ninterface 100\n").command, CommandMode::General);
    }
}
